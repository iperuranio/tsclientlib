use std::collections::HashMap;
use std::io::Cursor;
use std::task::Context;

use num_traits::ToPrimitive;
use omnom::WriteExt;
use tracing::warn;
use tsproto_packets::packets::*;

use crate::algorithms as algs;
use crate::connection::{Connection, Event, StreamItem};
use crate::resend::{PartialPacketId, Resender};
use crate::{Error, Result, MAX_DECOMPRESSED_SIZE, MAX_FRAGMENTS_LENGTH, MAX_QUEUE_LEN};

/// The longest command name which is told of a command that was thrown away.
const MAX_NAME_LEN: usize = 40;

/// A received command, whole or as far as its fragments arrived.
#[derive(Clone, Debug)]
pub enum ReceivedCommand {
	/// The header of the first packet, followed by the content of all packets.
	Data(Vec<u8>),
	/// The command is too long: what arrived of it is thrown away, and so is
	/// everything up to its last fragment.
	TooLong { name: String },
}

/// Encodes outgoing packets.
///
/// This part does the compression, encryption and fragmentation.
#[derive(Clone, Debug, Default)]
pub struct PacketCodec {
	/// The next packet id that should be sent.
	///
	/// This list is indexed by the `PacketType`, `PacketType::Init` is an
	/// invalid index.
	pub outgoing_p_ids: [PartialPacketId; 8],
	/// Used for incoming out-of-order packets.
	///
	/// Only used for `Command` and `CommandLow` packets. By packet id, so a
	/// packet which arrives twice is stored once.
	pub receive_queue: [HashMap<u16, Vec<u8>>; 2],
	/// Used for incoming fragmented packets.
	///
	/// Contains the accumulated data from fragmented packets.
	/// Only used for `Command` and `CommandLow` packets.
	pub fragmented_queue: [Option<ReceivedCommand>; 2],
	/// The next packet id that is expected.
	///
	/// Works like the `outgoing_p_ids`.
	pub incoming_p_ids: [PartialPacketId; 8],
}

impl ReceivedCommand {
	/// Add the content of the next fragment.
	fn push(&mut self, dir: Direction, content: &[u8]) {
		if let Self::Data(data) = self {
			if data.len() + content.len() <= MAX_FRAGMENTS_LENGTH {
				data.extend_from_slice(content);
			} else {
				*self = Self::TooLong { name: Self::name(dir, data) };
			}
		}
	}

	/// Decompress a command of which all fragments arrived.
	fn decompress(self, dir: Direction) -> Result<Self> {
		let mut data = match self {
			Self::Data(data) => data,
			Self::TooLong { .. } => return Ok(self),
		};
		let packet = InPacket::new(dir, &data);
		if packet.header().flags().contains(Flags::COMPRESSED) {
			let content = &mut Cursor::new(packet.content());
			let decompressed = match quicklz::decompress(content, MAX_DECOMPRESSED_SIZE) {
				Ok(r) => r,
				Err(quicklz::Error::SizeLimitExceeded { .. }) => {
					return Ok(Self::TooLong { name: Self::name(dir, &data) });
				}
				Err(e) => return Err(Error::DecompressPacket(e)),
			};
			let start = packet.header().data().len();
			data.truncate(start);
			data.extend_from_slice(&decompressed);
		}
		Ok(Self::Data(data))
	}

	/// The name of a command from its first bytes, or nothing if it is not there.
	fn name(dir: Direction, data: &[u8]) -> String {
		let packet = InPacket::new(dir, data);
		let mut content = packet.content();
		let mut plain = content.len();
		if packet.header().flags().contains(Flags::COMPRESSED) {
			// 9 bytes of QuickLZ header and a control word: as long as its bits
			// are 0, the bytes behind it are the ones of the command.
			let control = match content.get(9..13) {
				Some(c) => u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
				None => return String::new(),
			};
			plain = control.trailing_zeros() as usize;
			content = &content[13..];
		}
		let is_name = |b: &&u8| b.is_ascii_alphanumeric() || **b == b'_';
		let len = content.iter().take(plain).take_while(is_name).count();
		if len <= MAX_NAME_LEN && len < plain && content.get(len) == Some(&b' ') {
			String::from_utf8_lossy(&content[..len]).into_owned()
		} else {
			String::new()
		}
	}
}

impl PacketCodec {
	/// Handle a packet for a specific connection.
	///
	/// This part does the defragmentation, decryption and decompression.
	pub fn handle_udp_packet(
		con: &mut Connection, cx: &mut Context, mut packet_data: Vec<u8>,
	) -> Result<()> {
		let mut ack = false;

		let dir = if con.is_client { Direction::S2C } else { Direction::C2S };
		let packet = InPacket::new(dir, &packet_data);
		let p_type = packet.header().packet_type();
		let type_i = p_type.to_usize().unwrap();
		let id = packet.header().packet_id();
		let (in_recv_win, gen_id, cur_next, limit) = con.in_receive_window(p_type, id);

		con.resender.handle_loss_incoming(&packet, in_recv_win, cur_next);

		if let Some(params) = &con.params {
			if p_type == PacketType::Init {
				con.stream_items.push_back(StreamItem::Error(Error::UnexpectedInitPacket));
				return Ok(());
			}
			if !con.is_client {
				let c_id = packet.header().client_id().unwrap();
				// Accept any client id for the first few acks
				let is_first_ack = gen_id == 0 && id <= 3 && p_type == PacketType::Ack;
				if c_id != params.c_id && !is_first_ack {
					con.stream_items.push_back(StreamItem::Error(Error::WrongClientId(c_id)));
					return Ok(());
				}
			}
		}

		// Ignore range for acks and audio packets
		if [PacketType::Ack, PacketType::AckLow, PacketType::Voice, PacketType::VoiceWhisper]
			.contains(&p_type)
			|| in_recv_win
		{
			if !packet.header().flags().contains(Flags::UNENCRYPTED) {
				if p_type == PacketType::Ack && id == 1 && con.is_client {
					// This is the ack packet for the clientinit, we take the
					// initserver as ack instead.
					return Ok(());
				}

				// If it is the first ack packet of a client, try to fake
				// decrypt it.
				let new_content = if (p_type == PacketType::Ack && id <= 1 && con.is_client)
					|| con.params.is_none()
				{
					match algs::decrypt_fake(&packet).or_else(|_| {
						if let Some(params) = &mut con.params {
							// Decrypt the packet
							algs::decrypt(
								&packet,
								gen_id,
								&params.shared_iv[..params.shared_iv_len],
								&mut params.key_cache,
							)
						} else {
							// Failed to fake decrypt the packet
							Err(Error::WrongMac { p_type, generation_id: gen_id, packet_id: id })
						}
					}) {
						Ok(r) => r,
						Err(e) => {
							con.stream_items.push_back(StreamItem::Error(e));
							return Ok(());
						}
					}
				} else if let Some(params) = &mut con.params {
					// Decrypt the packet
					match algs::decrypt(
						&packet,
						gen_id,
						&params.shared_iv[..params.shared_iv_len],
						&mut params.key_cache,
					) {
						Ok(r) => r,
						Err(e) => {
							con.stream_items.push_back(StreamItem::Error(e));
							return Ok(());
						}
					}
				} else {
					// Failed to fake decrypt the packet
					con.stream_items.push_back(StreamItem::Error(Error::WrongMac {
						p_type,
						generation_id: gen_id,
						packet_id: id,
					}));
					return Ok(());
				};

				let start = packet.header().data().len();
				packet_data[start..].copy_from_slice(&new_content);
			} else if algs::must_encrypt(p_type) {
				// Check if it is ok for the packet to be unencrypted
				con.stream_items.push_back(StreamItem::Error(Error::UnallowedUnencryptedPacket));
				return Ok(());
			}

			let packet = InPacket::new(dir, &packet_data);
			match p_type {
				PacketType::Command | PacketType::CommandLow => {
					let commands = match Self::handle_command_packet(con, packet_data)? {
						Some(r) => r,
						// Without an ack it is sent again
						None => return Ok(()),
					};
					ack = true;

					// Be careful with command packets, they are guaranteed to
					// be in the right order now.
					for c in commands {
						let c = match c {
							ReceivedCommand::Data(c) => c,
							ReceivedCommand::TooLong { name } => {
								let error = Error::CommandTooLong { name };
								con.stream_items.push_back(StreamItem::Error(error));
								continue;
							}
						};
						// Send again
						let packet = InPacket::new(dir, &c);
						let event = Event::ReceivePacket(&packet);
						con.send_event(&event);

						let item = match InCommandBuf::try_new(dir, c) {
							Ok(c) => {
								// initivexpand / initivexpand2 ack the last init packet
								if con.is_client
									&& (c.data().packet().content().starts_with(b"initivexpand2 ")
										|| c.data().packet().content().starts_with(b"initivexpand "))
								{
									Resender::ack_packet(con, cx, PacketType::Init, 4);
								} else if con.is_client
									&& c.data().packet().content().starts_with(b"initserver ")
								{
									// initserver acks clientinit
									Resender::ack_packet(con, cx, PacketType::Command, 2);
								} else if !con.is_client
									&& c.data().packet().content().starts_with(b"clientek ")
								{
									// clientek acks initivexpand2
									Resender::ack_packet(con, cx, PacketType::Command, 0);
								}
								StreamItem::Command(c)
							}
							Err(e) => return Err(Error::PacketParse("command", e)),
						};
						con.stream_items.push_back(item);
					}
				}
				_ => {
					if p_type == PacketType::Ping {
						ack = true;
					}
					// Update packet ids
					let in_ids = &mut con.codec.incoming_p_ids;
					if p_type != PacketType::Init {
						let (id, next_gen) = id.overflowing_add(1);
						let generation_id = if next_gen { gen_id + 1 } else { gen_id };
						in_ids[type_i] = PartialPacketId { generation_id, packet_id: id };
					}

					match packet.ack_packet() {
						Ok(Some(ack_id)) => {
							// Remove command packet from send queue if the fitting ack is received.
							let p_type = if p_type == PacketType::Ack {
								PacketType::Command
							} else if p_type == PacketType::AckLow {
								PacketType::CommandLow
							} else if p_type == PacketType::Pong {
								PacketType::Ping
							} else {
								p_type
							};
							Resender::ack_packet(con, cx, p_type, ack_id);
						}
						Ok(None) => {}
						Err(e) => {
							con.stream_items.push_back(StreamItem::Error(Error::CreateAck(e)));
							return Ok(());
						}
					}

					// Send event after handling acks
					let event = Event::ReceivePacket(&packet);
					con.send_event(&event);

					if p_type.is_voice() {
						con.stream_items.push_back(match InAudioBuf::try_new(dir, packet_data) {
							Ok(r) => StreamItem::Audio(r),
							Err(e) => StreamItem::Error(Error::PacketParse("audio", e)),
						});
					} else if p_type == PacketType::Init {
						con.stream_items.push_back(if con.is_client {
							match InS2CInitBuf::try_new(dir, packet_data) {
								Ok(r) => StreamItem::S2CInit(r),
								Err(e) => StreamItem::Error(Error::PacketParse("s2cinit", e)),
							}
						} else {
							match InC2SInitBuf::try_new(dir, packet_data) {
								Ok(r) => StreamItem::C2SInit(r),
								Err(e) => StreamItem::Error(Error::PacketParse("c2sinit", e)),
							}
						});
					}
				}
			}
		} else {
			// Send an ack for the case when it was lost
			if p_type == PacketType::Command || p_type == PacketType::CommandLow {
				ack = true;
				con.resender.handle_loss_resend_ack();
			}
			con.stream_items.push_back(StreamItem::Error(Error::NotInReceiveWindow {
				id,
				next: cur_next,
				limit,
				p_type,
			}));
		}

		// Send ack
		if ack {
			con.send_ack_packet(cx, OutAck::new(dir.reverse(), p_type, id))?;
		}

		Ok(())
	}

	/// Handle `Command` and `CommandLow` packets.
	///
	/// They have to be handled in the right order.
	///
	/// Returns `None` if the packet is too far ahead to be stored.
	fn handle_command_packet(
		con: &mut Connection, mut packet_data: Vec<u8>,
	) -> Result<Option<Vec<ReceivedCommand>>> {
		let dir = if con.is_client { Direction::S2C } else { Direction::C2S };
		let mut packet = InPacket::new(dir, &packet_data);
		let header = packet.header();
		let p_type = header.packet_type();
		let mut id = header.packet_id();
		let type_i = p_type.to_usize().unwrap();
		let cmd_i = if p_type == PacketType::Command { 0 } else { 1 };
		let r_queue = &mut con.codec.receive_queue[cmd_i];
		let frag_queue = &mut con.codec.fragmented_queue[cmd_i];
		let in_ids = &mut con.codec.incoming_p_ids[type_i];
		let cur_next = in_ids.packet_id;
		if cur_next == id {
			// In order
			let mut commands = Vec::new();
			loop {
				// Update next packet id
				*in_ids = *in_ids + 1;

				let fragmented = packet.header().flags().contains(Flags::FRAGMENTED);
				let command = if let Some(mut fragments) = frag_queue.take() {
					fragments.push(dir, packet.content());
					// The last fragment has the flag again
					if fragmented {
						Some(fragments)
					} else {
						*frag_queue = Some(fragments);
						None
					}
				} else if fragmented {
					*frag_queue = Some(ReceivedCommand::Data(packet_data));
					None
				} else {
					Some(ReceivedCommand::Data(packet_data))
				};
				if let Some(command) = command {
					commands.push(command.decompress(dir)?);
				}

				// Check if there are following packets in the receive queue.
				id = id.wrapping_add(1);
				if let Some(next) = r_queue.remove(&id) {
					packet_data = next;
					packet = InPacket::new(dir, &packet_data);
				} else {
					break;
				}
			}

			Ok(Some(commands))
		} else {
			// Out of order
			warn!(got = id, expected = cur_next, "Out of order command packet");
			// The packet is in the receive window, so it is ahead of the next one
			if id.wrapping_sub(cur_next) < MAX_QUEUE_LEN {
				r_queue.insert(id, packet_data);
				Ok(Some(Vec::new()))
			} else {
				Ok(None)
			}
		}
	}

	pub fn encode_packet(con: &mut Connection, mut packet: OutPacket) -> Result<Vec<OutUdpPacket>> {
		let p_type = packet.header().packet_type();
		let type_i = p_type.to_usize().unwrap();

		// TODO Needed, commands should set their own flag?
		if (p_type == PacketType::Command || p_type == PacketType::CommandLow) && con.is_client {
			// Set newprotocol flag
			packet.flags(packet.header().flags() | Flags::NEWPROTOCOL);
		}

		let p_id = if p_type == PacketType::Init {
			PartialPacketId { generation_id: 0, packet_id: 0 }
		} else {
			con.codec.outgoing_p_ids[type_i]
		};
		// We fake encrypt the first command packet of the server (id 0) and the
		// first command packet of the client (id 1, clientek).
		let mut fake_encrypt = p_type == PacketType::Command
			&& p_id.generation_id == 0
			&& ((!con.is_client && p_id.packet_id == 0)
				|| (con.is_client && p_id.packet_id == 1 && {
					// Test if it is a clientek packet
					packet.content().starts_with(b"clientek")
				}));
		// Also fake encrypt the first ack of the client, which is the response
		// for the initivexpand2 packet.
		fake_encrypt |= con.is_client
			&& p_type == PacketType::Ack
			&& p_id.generation_id == 0
			&& p_id.packet_id == 0;

		// Get values from parameters
		let should_encrypt;
		let c_id;
		if let Some(params) = con.params.as_mut() {
			should_encrypt = algs::should_encrypt(p_type, params.voice_encryption);
			c_id = params.c_id;
		} else {
			should_encrypt = algs::should_encrypt(p_type, false);
			if should_encrypt {
				fake_encrypt = true;
			}
			c_id = 0;
		}

		// Client id for clients
		if con.is_client {
			packet.client_id(c_id);
		}

		if !should_encrypt && !fake_encrypt {
			packet.flags(packet.header().flags() | Flags::UNENCRYPTED);
			if let Some(params) = con.params.as_mut() {
				packet.mac().copy_from_slice(&params.shared_mac);
			}
		}

		// Compress and split packet
		let packets = if p_type == PacketType::Command || p_type == PacketType::CommandLow {
			algs::compress_and_split(con.is_client, packet)
		} else {
			// Set the inner packet id for voice packets
			if con.is_client && (p_type == PacketType::Voice || p_type == PacketType::VoiceWhisper)
			{
				(&mut packet.content_mut()[..2])
					.write_be(con.codec.outgoing_p_ids[type_i].packet_id)
					.unwrap();
			}

			vec![packet]
		};

		let packets = packets
			.into_iter()
			.map(|mut packet| -> Result<_> {
				// Get packet id
				let p_id = if p_type == PacketType::Init {
					PartialPacketId { generation_id: 0, packet_id: 0 }
				} else {
					packet.packet_id(con.codec.outgoing_p_ids[type_i].packet_id);
					con.codec.outgoing_p_ids[type_i]
				};

				// Encrypt if necessary
				if fake_encrypt {
					algs::encrypt_fake(&mut packet)?;
				} else if should_encrypt {
					// The params are set
					let params = con.params.as_mut().unwrap();
					algs::encrypt(
						&mut packet,
						p_id.generation_id,
						&params.shared_iv[..params.shared_iv_len],
						&mut params.key_cache,
					)?;
				}

				// Increment outgoing_p_ids
				let p_id = p_id + 1;
				if p_type != PacketType::Init {
					con.codec.outgoing_p_ids[type_i] = p_id;
				}
				Ok(OutUdpPacket::new(p_id.generation_id, packet))
			})
			.collect::<Result<Vec<_>>>()?;
		Ok(packets)
	}
}

#[cfg(test)]
mod tests {
	use std::io;
	use std::net::SocketAddr;
	use std::sync::atomic::{AtomicUsize, Ordering};
	use std::sync::Arc;
	use std::task::Poll;

	use tokio::io::ReadBuf;

	use super::*;
	use crate::connection::Socket;

	/// A network which only counts what is sent.
	struct Counter(Arc<AtomicUsize>);

	impl Socket for Counter {
		fn poll_recv_from(&self, _: &mut Context, _: &mut ReadBuf) -> Poll<io::Result<SocketAddr>> {
			Poll::Pending
		}
		fn poll_send_to(
			&self, _: &mut Context, buf: &[u8], _: SocketAddr,
		) -> Poll<io::Result<usize>> {
			self.0.fetch_add(1, Ordering::Relaxed);
			Poll::Ready(Ok(buf.len()))
		}
		fn local_addr(&self) -> io::Result<SocketAddr> { Ok(([127, 0, 0, 1], 1).into()) }
	}

	/// A server, and the client which gets its packets by hand.
	struct Bench {
		server: Connection,
		client: Connection,
		/// How many packets the client acknowledged.
		acks: Arc<AtomicUsize>,
	}

	/// The content of a command, or the name of one which was thrown away.
	type Received = std::result::Result<Vec<u8>, String>;

	impl Bench {
		fn new() -> Self {
			let acks = Arc::new(AtomicUsize::new(0));
			let address: SocketAddr = ([127, 0, 0, 1], 2).into();
			let connection =
				|is_client, sent| Connection::new(is_client, address, Box::new(Counter(sent)));
			let server = connection(false, Default::default());
			Self { server, client: connection(true, acks.clone()), acks }
		}

		/// The packets in which the server sends a command.
		fn send(&mut self, content: &[u8]) -> Vec<Vec<u8>> {
			let mut command =
				OutPacket::new_with_dir(Direction::S2C, Flags::empty(), PacketType::Command);
			command.data_mut().extend_from_slice(content);
			let packets = PacketCodec::encode_packet(&mut self.server, command).unwrap();
			packets.into_iter().map(|p| p.data().data().to_vec()).collect()
		}

		/// What the client reads when packets arrive.
		fn receive(&mut self, packets: impl IntoIterator<Item = Vec<u8>>) -> Vec<Received> {
			let cx = &mut Context::from_waker(futures::task::noop_waker_ref());
			for p in packets {
				PacketCodec::handle_udp_packet(&mut self.client, cx, p).unwrap();
				if let Some(ReceivedCommand::Data(data)) = &self.client.codec.fragmented_queue[0] {
					assert!(data.len() <= MAX_FRAGMENTS_LENGTH);
				}
			}
			let items = self.client.stream_items.drain(..);
			items
				.map(|item| match item {
					StreamItem::Command(c) => Ok(c.data().packet().content().to_vec()),
					StreamItem::Error(Error::CommandTooLong { name }) => Err(name),
					item => panic!("{:?}", item),
				})
				.collect()
		}
	}

	/// A command which takes `len` bytes with its header and does not get
	/// smaller when it is compressed.
	fn noise(len: usize) -> Vec<u8> {
		let mut state = 1u32;
		let mut content = b"notifybanlist ".to_vec();
		content.resize_with(len - tsproto_packets::S2C_HEADER_LEN, || {
			state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
			b'!' + ((state >> 16) % 94) as u8
		});
		content
	}

	/// A command which compresses well.
	fn rows(count: usize) -> Vec<u8> {
		let rows: Vec<_> = (0..count).map(|i| format!("banid={} name=a\\sname", i)).collect();
		format!("notifybanlist {}", rows.join("|")).into_bytes()
	}

	fn is_compressed(packet: &[u8]) -> bool {
		InPacket::new(Direction::S2C, packet).header().flags().contains(Flags::COMPRESSED)
	}

	const AFTER: &[u8] = b"error id=0 msg=ok return_code=1";

	#[tokio::test]
	async fn a_long_command_is_read() {
		let mut bench = Bench::new();
		for content in [noise(100_000), noise(MAX_FRAGMENTS_LENGTH), rows(60_000)] {
			let packets = bench.send(&content);
			let length: usize = packets.iter().map(|p| p.len()).sum();
			assert!(length > 100_000, "{}", length);
			assert_eq!(is_compressed(&packets[0]), content == rows(60_000));
			assert!(bench.receive(packets) == [Received::Ok(content)]);
		}
	}

	/// The connection goes on, and nothing of the command stays behind.
	#[tokio::test]
	async fn a_command_which_is_too_long_is_thrown_away_and_told() {
		let mut bench = Bench::new();
		let mut nameless = noise(MAX_FRAGMENTS_LENGTH + 1);
		nameless[13] = b'a';
		let too_long = [
			(noise(MAX_FRAGMENTS_LENGTH + 1), "notifybanlist"),
			(noise(2 * MAX_FRAGMENTS_LENGTH), "notifybanlist"),
			(nameless, ""),
			// Short enough in its fragments, too long decompressed
			(rows(100_000), "notifybanlist"),
		];
		for (content, name) in too_long {
			let mut packets = bench.send(&content);
			assert_eq!(is_compressed(&packets[0]), content == rows(100_000));
			packets.extend(bench.send(AFTER));
			assert!(bench.receive(packets) == [Err(name.to_string()), Ok(AFTER.to_vec())]);
			let next = noise(100_000);
			let packets = bench.send(&next);
			assert!(bench.receive(packets) == [Received::Ok(next)]);
		}
	}

	#[tokio::test]
	async fn the_longest_command_waits_for_its_first_packet() {
		let mut bench = Bench::new();
		let longest = noise(MAX_FRAGMENTS_LENGTH);
		let mut packets = bench.send(&longest);
		packets.extend(bench.send(AFTER));
		let first = packets.remove(0);
		// Every packet twice, as when an ack is lost
		for _ in 0..2 {
			assert!(bench.receive(packets.clone()).is_empty());
		}
		assert_eq!(bench.acks.load(Ordering::Relaxed), 2 * packets.len());
		assert!(bench.receive(Some(first)) == [Received::Ok(longest), Ok(AFTER.to_vec())]);
		// A packet left there would be taken for another one when the ids start over
		assert!(bench.client.codec.receive_queue[0].is_empty());
	}

	/// It does not end the connection: the other side sends it again.
	#[tokio::test]
	async fn a_packet_too_far_ahead_is_not_acknowledged() {
		let mut bench = Bench::new();
		let commands: Vec<_> = (0..usize::from(MAX_QUEUE_LEN) + 10)
			.map(|i| format!("error id=0 msg=ok return_code={}", i).into_bytes())
			.collect();
		let mut packets: Vec<_> = commands.iter().flat_map(|c| bench.send(c)).collect();
		assert_eq!(packets.len(), commands.len());
		let first = packets.remove(0);
		assert!(bench.receive(packets.clone()).is_empty());
		let stored = usize::from(MAX_QUEUE_LEN) - 1;
		assert_eq!(bench.acks.load(Ordering::Relaxed), stored);
		assert_eq!(bench.client.codec.receive_queue[0].len(), stored);
		packets.drain(..stored);
		let received = bench.receive(Some(first).into_iter().chain(packets));
		assert!(received.into_iter().map(|c| c.unwrap()).eq(commands));
	}
}
