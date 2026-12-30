//! A connection that was lost is made again: when each try goes, where, and which failure is the last.

use std::net::SocketAddr;
use std::time::Duration;

use tokio::time::Instant;
use tsproto::client;

use crate::{ChannelId, ConnectOptions, Error, TsError};

/// A connection which was up for this long ends the outage before it.
const HELD: Duration = Duration::from_secs(15);
/// Who lost a connection is still on the server for a while, which may let nobody in twice: it takes
/// a silent client off after 20 to 22.5 s (TeamSpeak 6.0 beta 15) or 19 to 29.3 s (TeamSpeak 3.13). Past the
/// second it is somebody else with the same identity.
const STILL_THERE: [Duration; 2] = [Duration::from_secs(23), Duration::from_secs(30)];
/// An outage which goes on for longer is not hurried any more.
const YOUNG: Duration = Duration::from_secs(5 * 60);

/// The time since the connection was lost, and what was tried in it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Outage {
	began: Instant,
	/// When the connection was lost last.
	lost: Instant,
	/// The tries which failed since the last loss.
	tries: u32,
	/// How many times in this outage the server let us in, or was about to, and the connection was
	/// lost before it held.
	dropped: u32,
	/// Where the server was.
	server: SocketAddr,
	/// The room the user was in, where the connection made again takes them.
	room: Option<ChannelId>,
}

/// One try to connect again.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Try {
	pub(crate) after: Duration,
	/// Where the server was, for a try that does not ask its name anew.
	pub(crate) server: Option<SocketAddr>,
}

impl Outage {
	/// The connection to `server`, up since `up`, is lost. `before`: the outage it had ended, if any.
	pub(crate) fn lost(before: Option<Outage>, up: Instant, server: SocketAddr) -> Outage {
		let now = Instant::now();
		match before {
			Some(before) if now - up < HELD => {
				Outage { lost: now, tries: 0, dropped: before.dropped + 1, server, ..before }
			}
			_ => Outage { began: now, lost: now, tries: 0, dropped: 0, server, room: None },
		}
	}

	/// The user was in this room as the line went. None, when the server's state did not name them
	/// yet: what the outage already knew stays.
	pub(crate) fn from(self, room: Option<ChannelId>) -> Outage {
		Outage { room: room.or(self.room), ..self }
	}

	pub(crate) fn room(&self) -> Option<ChannelId> { self.room }

	/// The next try. Every other one goes straight to where the server was: while a network comes
	/// back its names often do not resolve yet, or only after many seconds.
	pub(crate) fn next(&mut self) -> Try {
		let after = pause(self.tries, self.dropped, self.began.elapsed());
		let server = (self.tries % 2 == 0).then_some(self.server);
		self.tries += 1;
		Try { after, server }
	}

	/// The try that follows one which failed like this; none when it is the last.
	pub(crate) fn after(&mut self, error: &Error) -> Option<Try> {
		if let Error::ConnectTs(TsError::ClientTooManyClonesConnected) = error {
			let since = self.lost.elapsed();
			let gone = STILL_THERE.iter().find(|gone| **gone > since)?;
			return Some(Try { after: *gone - since, server: Some(self.server) });
		}
		if let Error::ConnectTs(refusal) = error {
			// The room may be what the server refuses (a password, gone, full): once more the way
			// the session was first asked for. What it refuses then is its last word.
			if *refusal != TsError::ConnectFailedBanned && self.room.take().is_some() {
				return Some(self.next());
			}
		}
		if nearly_in(error) {
			(self.dropped, self.tries) = (self.dropped + 1, 0);
		}
		goes_on(error).then(|| self.next())
	}
}

/// Asks to enter the room the user was in. The one the session was first asked for keeps its
/// password; no other has one here, and a server that wants one lets the user in elsewhere.
pub(crate) fn back_into(options: &mut ConnectOptions, room: Option<ChannelId>) {
	let Some(room) = room else { return };
	let path = format!("/{}", room.0);
	if options.channel.as_deref() != Some(path.as_str()) {
		options.channel = Some(path.into());
		options.channel_password = None;
	}
}

/// The wait before a try to connect again, when `tries` failed since the loss, in an outage that
/// began `out` ago.
///
/// A network that is back is found within seconds, and one that stays away is not asked for ever at
/// that pace. A server which lets us in and loses us at once (`dropped`) is not hurried at all: it
/// counts how often an address connects, and shuts out the address which does it too often
/// (TeamSpeak 3.13 as it is installed: 65 for a connection, 5 forgotten each second, out at 250).
fn pause(tries: u32, dropped: u32, out: Duration) -> Duration {
	Duration::from_secs(match (tries, dropped) {
		(0, 0) => 0,
		(0, 1) => 15,
		(0, _) => 30,
		_ if out >= YOUNG => 10,
		(1, _) => 1,
		_ => 2,
	})
}

/// Whether the server had answered a try which failed like this: it counts it as one that came in.
fn nearly_in(error: &Error) -> bool {
	let Error::ConnectFailed { errors, .. } = error else { return false };
	let asked = |e: &Error| {
		matches!(
			e,
			Error::InitserverTimeout | Error::InitserverWait(_) | Error::SendClientinit(_)
		)
	};
	errors.iter().any(asked)
}

/// Whether a try to connect again which failed like this is followed by another: the server was not
/// heard. What it answered is its last word.
fn goes_on(error: &Error) -> bool {
	match error {
		// A name that leads nowhere now led to the server before.
		Error::ConnectFailed { errors, .. } => errors.is_empty() || errors.iter().any(goes_on),
		Error::ResolveAddress(_) | Error::Io(_) | Error::InitserverTimeout => true,
		Error::Connect(e) | Error::SendClientinit(e) | Error::InitserverWait(e) => {
			lost(e).is_some()
		}
		_ => false,
	}
}

/// Why a line is lost, when this error says so: nothing is heard any more, or the system has no way
/// to the server (a cable out, a Wi-Fi off, a computer that wakes).
pub(crate) fn lost(error: &client::Error) -> Option<&'static str> {
	match error {
		client::Error::TsProto(tsproto::Error::Timeout(reason)) => Some(*reason),
		client::Error::TsProto(tsproto::Error::Network(_)) => Some("The network failed"),
		_ => None,
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::resolver;

	const SERVER: SocketAddr =
		SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 9987);

	async fn pass(secs: u64) { tokio::time::advance(Duration::from_secs(secs)).await }

	/// The waits of the tries of an outage in which each try takes `each` seconds to fail.
	async fn waits(outage: &mut Outage, tries: usize, each: u64) -> Vec<u64> {
		let mut waits = Vec::new();
		for _ in 0..tries {
			let after = outage.next().after.as_secs();
			waits.push(after);
			pass(after + each).await;
		}
		waits
	}

	#[tokio::test(start_paused = true)]
	async fn the_first_try_goes_at_once_and_a_long_outage_is_not_hurried() {
		let mut outage = Outage::lost(None, Instant::now(), SERVER);
		let all = waits(&mut outage, 60, 5).await;
		assert_eq!(all[..5], [0, 1, 2, 2, 2]);
		// Five minutes: 0+5, 1+5, then seven seconds each.
		assert_eq!(all.iter().position(|w| *w == 10), Some(44));
		assert!(all[44..].iter().all(|w| *w == 10));
	}

	#[tokio::test(start_paused = true)]
	async fn a_connection_that_held_ends_the_outage() {
		let mut outage = Outage::lost(None, Instant::now(), SERVER);
		waits(&mut outage, 40, 5).await;
		let up = Instant::now();
		pass(15).await;
		let mut next = Outage::lost(Some(outage), up, SERVER);
		assert_eq!(waits(&mut next, 3, 5).await, [0, 1, 2]);
	}

	/// Two of us behind one address, let in and dropped after two seconds again and again, are never
	/// shut out by a server that counts 65 for a connection, forgets 5 a second and stops at 250.
	#[tokio::test(start_paused = true)]
	async fn a_line_that_comes_and_goes_does_not_get_its_address_shut_out() {
		let mut outage = Outage::lost(None, Instant::now(), SERVER);
		let (mut points, mut all) = (0.0_f64, Vec::new());
		for _ in 0..10 {
			let after = outage.next().after.as_secs();
			all.push(after);
			points = (points - 5.0 * (after + 2) as f64).max(0.0) + 2.0 * 65.0;
			assert!(points < 250.0, "{points} after {all:?}");
			pass(after).await;
			let up = Instant::now();
			pass(2).await;
			outage = Outage::lost(Some(outage), up, SERVER);
		}
		assert_eq!(all[..4], [0, 15, 30, 30]);
		// Unheard after that it is looked for as any other, in an outage of over five minutes by now.
		assert_eq!(waits(&mut outage, 3, 5).await, [30, 10, 10]);
	}

	#[tokio::test(start_paused = true)]
	async fn a_server_that_answers_and_goes_silent_is_not_hurried() {
		let mut outage = Outage::lost(None, Instant::now(), SERVER);
		let failed = |error| Error::ConnectFailed { address: "a.name".into(), errors: vec![error] };
		let silent = || {
			let nothing = tsproto::Error::Timeout("nothing");
			failed(Error::Connect(client::Error::TsProto(nothing)))
		};
		let mut wait = |error| outage.after(&error).unwrap().after.as_secs();
		let first = [wait(silent()), wait(silent()), wait(failed(Error::InitserverTimeout))];
		assert_eq!(first, [0, 1, 15]);
		assert_eq!([wait(silent()), wait(failed(Error::InitserverTimeout))], [1, 30]);
	}

	#[tokio::test(start_paused = true)]
	async fn every_other_try_does_not_ask_the_name() {
		let mut outage = Outage::lost(None, Instant::now(), SERVER);
		let to: Vec<_> = (0..4).map(|_| outage.next().server).collect();
		assert_eq!(to, [Some(SERVER), None, Some(SERVER), None]);
	}

	/// The user's own lost connection keeps them out only for as long as a server holds it.
	#[tokio::test(start_paused = true)]
	async fn who_is_still_on_the_server_waits_until_it_lets_go() {
		let twice = || Error::ConnectTs(TsError::ClientTooManyClonesConnected);
		let mut outage = Outage::lost(None, Instant::now(), SERVER);
		pass(3).await;
		assert_eq!(outage.after(&twice()).unwrap().after.as_secs(), 20);
		pass(21).await;
		assert_eq!(outage.after(&twice()).unwrap().after.as_secs(), 6);
		pass(6).await;
		assert_eq!(outage.after(&twice()), None);
	}

	#[tokio::test(start_paused = true)]
	async fn the_room_the_user_was_in_is_asked_for_and_given_up_if_refused() {
		let lost = || Outage::lost(None, Instant::now(), SERVER);
		let asked = |outage: &Outage| {
			let first = crate::Connection::build("a.name").channel_id(ChannelId(1));
			let mut options = first.channel_password("key");
			back_into(&mut options, outage.room());
			let channel = options.channel.map(|c| c.into_owned()).unwrap();
			(channel, options.channel_password.map(|p| p.into_owned()))
		};
		let entry = ("/1".into(), Some("key".into()));
		assert_eq!(asked(&lost()), entry);
		assert_eq!(asked(&lost().from(Some(ChannelId(1)))), entry);
		let mut moved = lost().from(Some(ChannelId(7))).from(None);
		assert_eq!(asked(&moved), ("/7".into(), None));
		// The room survives an outage that goes on, not one that ended.
		let again = Outage::lost(Some(moved), Instant::now(), SERVER);
		assert_eq!(asked(&again), ("/7".into(), None));
		let up = Instant::now();
		pass(15).await;
		assert_eq!(asked(&Outage::lost(Some(moved), up, SERVER)), entry);

		let refused = || Error::ConnectTs(TsError::ChannelInvalidPassword);
		assert!(moved.after(&refused()).is_some());
		assert_eq!(asked(&moved), entry);
		assert_eq!(moved.after(&refused()), None);
		let banned = Error::ConnectTs(TsError::ConnectFailedBanned);
		assert_eq!(lost().from(Some(ChannelId(7))).after(&banned), None);
	}

	#[test]
	fn only_what_the_server_says_is_the_last_word() {
		let failed = |errors| Error::ConnectFailed { address: "a.name".into(), errors };
		let network = || std::io::Error::from(std::io::ErrorKind::NetworkUnreachable);
		let proto = |e| Error::Connect(client::Error::TsProto(e));
		for error in [
			failed(vec![]),
			failed(vec![proto(tsproto::Error::Timeout("nothing"))]),
			failed(vec![proto(tsproto::Error::Network(network()))]),
			failed(vec![Error::Io(network())]),
			failed(vec![Error::InitserverTimeout]),
			Error::ResolveAddress(Box::new(resolver::Error::BlockedTarget(SERVER.ip()))),
		] {
			assert!(goes_on(&error), "{error:?}");
		}
		for error in [
			Error::ConnectTs(TsError::ServerInvalidPassword),
			failed(vec![Error::ServerUidMismatch(crate::UidBuf(Vec::new()))]),
			failed(vec![proto(tsproto::Error::WrongMac {
				p_type: tsproto_packets::packets::PacketType::Command,
				generation_id: 0,
				packet_id: 0,
			})]),
		] {
			assert!(!goes_on(&error), "{error:?}");
		}
	}
}
