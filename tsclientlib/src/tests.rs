use once_cell::sync::Lazy;
use ts_bookkeeping::data::{Channel, Connection as Book};
use ts_bookkeeping::messages::s2c::InMessage;
use ts_bookkeeping::ChannelId;
use tsproto_packets::packets::{Direction, Flags, OutPacket, PacketType};

use crate::{
	untaken_message, unread_entry_refusal, unread_message, unread_refusals, Connection,
	ConnectionState, Error, Outage, StreamItem, TsError,
};

static TRACING: Lazy<()> = Lazy::new(|| tracing_subscriber::fmt().with_test_writer().init());

pub(crate) fn create_logger() { Lazy::force(&TRACING); }

fn parse_msg(msg: &str) -> InMessage {
	let header = OutPacket::new_with_dir(Direction::S2C, Flags::empty(), PacketType::Command);

	InMessage::new(&header.header(), msg.as_bytes()).unwrap()
}

fn init_server(icon: &str) -> InMessage {
	parse_msg(&format!(
		r#"initserver virtualserver_name=TeamSpeak\s]I[\sServer virtualserver_welcomemessage=Welcome\sto\sTeamSpeak,\scheck\s[URL]www.teamspeak.com[\/URL]\sfor\slatest\sinformation virtualserver_platform=Linux virtualserver_version=3.11.0\s[Build:\s1578903157] virtualserver_maxclients=32 virtualserver_created=1571572631 virtualserver_codec_encryption_mode=2 virtualserver_hostmessage virtualserver_hostmessage_mode=0 virtualserver_default_server_group=8 virtualserver_default_channel_group=8 virtualserver_hostbanner_url virtualserver_hostbanner_gfx_url virtualserver_hostbanner_gfx_interval=0 virtualserver_priority_speaker_dimm_modificator=-18.0000 virtualserver_id=1 virtualserver_hostbutton_tooltip virtualserver_hostbutton_url virtualserver_hostbutton_gfx_url virtualserver_name_phonetic virtualserver_ip=0.0.0.0,\s:: virtualserver_ask_for_privilegekey=0 virtualserver_hostbanner_mode=0 virtualserver_channel_temp_delete_delay_default=0 virtualserver_nickname client_nickname=TeamSpeakUser client_version=3.?.?\s[Build:\s5680278000] client_platform=Windows client_input_muted=0 client_output_muted=0 client_outputonly_muted=0 client_input_hardware=1 client_output_hardware=1 client_default_channel client_default_channel_password client_server_password client_meta_data client_version_sign=DX5NIYLvfJEUjuIbCidnoeozxIDRRkpq3I9vVMBmE9L2qnekOoBzSenkzsg2lC9CMv8K5hkEzhr2TYUYSwUXCg== client_security_hash client_key_offset=354 client_away=0 client_away_message client_nickname_phonetic client_default_token client_badges client_myteamspeak_id client_integrations client_active_integrations_info client_myteamspeak_avatar client_signed_badges acn=TeamSpeakUser aclid=2 pv=7 client_talk_power=75 client_needed_serverquery_view_power=75 virtualserver_icon_id={}"#,
		icon
	))
}

fn test_iconid(input: &str, expected: u32) {
	create_logger();

	let msg = init_server(input);
	if let InMessage::InitServer(list) = msg {
		let cmd = list.iter().next().unwrap();
		assert_eq!(cmd.icon, ts_bookkeeping::IconId(expected));
	} else {
		panic!("Failed to parse as initserver");
	}
}

#[test]
fn normal_iconid() { test_iconid("96136942", 96136942); }

#[test]
fn negative_iconid() { test_iconid("-96136942", 4198830354); }

#[test]
fn big_iconid() { test_iconid("18446744073225738240", 3811153920); }

/// What a line which cannot be read as a message still tells, one line a item.
fn told_of_unread(line: &str) -> Vec<String> {
	let header = OutPacket::new_with_dir(Direction::S2C, Flags::empty(), PacketType::Command);
	let read = InMessage::new(&header.header(), line.as_bytes());
	assert!(read.is_err(), "{line} is read as a message");
	unread_refusals(line.as_bytes())
		.into_iter()
		.map(|item| match item {
			StreamItem::UnknownError { handle, code, message } => {
				format!("unknown {:?} {code} {message:?}", handle.map(|h| h.0))
			}
			StreamItem::MessageResult(handle, Ok(())) => format!("{} taken", handle.0),
			StreamItem::MessageResult(handle, Err(e)) => format!(
				"{} refused {:?} {:?}",
				handle.0,
				e.error,
				e.missing_permission.map(|p| p.0)
			),
			StreamItem::FiletransferFailed(handle, Error::CommandError(e)) => format!(
				"transfer {} refused {:?} {:?}",
				handle.0,
				e.error,
				e.missing_permission.map(|p| p.0)
			),
			other => panic!("{other:?}"),
		})
		.collect()
}

/// A code this library does not know ends its command, and its number and words are told.
#[test]
fn an_unknown_error_ends_its_command_and_is_told() {
	assert_eq!(told_of_unread(r"error id=65535 msg=something\snew return_code=12"), [
		r#"unknown Some(12) 65535 "something new""#,
		"12 refused Undefined None"
	]);
	assert_eq!(
		told_of_unread("error id=65535 msg=new failed_permid=7 return_code=3|id=65534 msg=odd return_code=4"),
		[
			r#"unknown Some(3) 65535 "new""#,
			"3 refused Undefined Some(7)",
			r#"unknown Some(4) 65534 "odd""#,
			"4 refused Undefined None"
		]
	);
	// Without the number of a command it is nobody's, and told all the same.
	let nobodys = [r#"unknown None 65535 "new""#];
	assert_eq!(told_of_unread("error id=65535 msg=new"), nobodys);
	assert_eq!(told_of_unread("error id=65535 msg=new return_code=mine"), nobodys);
	assert_eq!(told_of_unread("notifychannelmoved return_code=6"), Vec::<String>::new());
}

/// A line which cannot be read for something else keeps the error it names.
#[test]
fn a_known_error_in_a_line_not_read_keeps_its_name() {
	// Taken, with something else in the line which cannot be read.
	assert_eq!(told_of_unread("error id=0 msg=ok failed_permid=many return_code=5"), ["5 taken"]);
	assert_eq!(told_of_unread("error id=524 msg=flood failed_permid=many return_code=5"), [
		"5 refused ClientIsFlooding None"
	]);
}

/// Only code 0 says that a command was taken: a part with no code, or with one which is not a
/// number, refuses it, and there is no number to tell.
#[test]
fn an_error_without_a_code_refuses_its_command() {
	assert_eq!(told_of_unread("error msg=ok return_code=5"), ["5 refused Undefined None"]);
	assert_eq!(told_of_unread("error id=many return_code=5"), ["5 refused Undefined None"]);
	assert_eq!(told_of_unread("error return_code=5|id=0 msg=ok return_code=6"), [
		"5 refused Undefined None",
		"6 taken"
	]);
}

/// The server's words are cut, and hold no control character and no turn of the text.
#[test]
fn the_words_of_an_unknown_error_are_made_fit_for_a_log() {
	let line = format!(r"error id=65535 msg=a\nb\tc\s{} extra_msg=more", "\u{202e}x".repeat(300));
	let told = told_of_unread(&line);
	let words = format!("abc {}", "x".repeat(196));
	assert_eq!(told, [format!("unknown None 65535 {words:?}")]);
}

/// A file transfer refused with a code not known ends, or whoever asked for it waits for ever.
#[test]
fn a_transfer_refused_with_an_unknown_code_ends() {
	assert_eq!(
		told_of_unread(r"notifystatusfiletransfer clientftfid=21 status=65535 msg=no\sroom size=0"),
		[r#"unknown None 65535 "no room""#, "transfer 21 refused Undefined None"]
	);
}

/// A connection refused with a code not known is refused, not left to run out of time.
#[test]
fn an_unknown_error_at_the_entry_refuses_the_connection() {
	let entry = |line: &str| unread_entry_refusal(line.as_bytes());
	match entry(r"error id=65535 msg=not\stoday") {
		Some(Error::ConnectUnknown { code: 65535, message }) => assert_eq!(message, "not today"),
		other => panic!("{other:?}"),
	}
	assert!(matches!(
		entry("error id=524 msg=flood failed_permid=many"),
		Some(Error::ConnectTs(TsError::ClientIsFlooding))
	));
	assert!(entry("error id=0 msg=ok failed_permid=many").is_none());
	assert!(entry("notifychannelmoved id=65535").is_none());
}

/// What a message reads as, or the reason it does not.
fn read(line: &str) -> String {
	let header = OutPacket::new_with_dir(Direction::S2C, Flags::empty(), PacketType::Command);
	match InMessage::new(&header.header(), line.as_bytes()) {
		Ok(message) => format!("{:?}", message),
		Err(error) => format!("not read: {}", error),
	}
}

/// How often `part` stands in what `line` reads as.
fn count(line: &str, part: &str) -> usize {
	let read = read(line);
	assert!(!read.starts_with("not read"), "{}: {}", line, read);
	read.matches(part).count()
}

/// The arguments of a ban after its address and name, as a TeamSpeak 6 server sends them.
const BAN_REST: &str = "uid mytsid lastnickname created=1798000000 duration=600 invokercldbid=4 \
	invokername=someone invokeruid=AAAA reason=why enforcements=0";

/// A ban by name or by identity has no address. It is sent empty, and the whole list of bans was
/// thrown away for it.
#[test]
fn a_ban_without_an_address_is_listed() {
	let line = format!(
		r"notifybanlist banid=1 ip=192.0.2.7 name {rest}|banid=2 ip= name=kept-out.* {rest}|banid=3 name=other.* {rest}",
		rest = BAN_REST
	);
	assert_eq!(count(&line, "InBanListPart"), 3);
	assert_eq!(count(&line, r#"ip: Some("192.0.2.7")"#), 1);
	// Neither the empty address nor the absent one takes the one of the first row.
	assert_eq!(count(&line, "ip: None"), 2);
}

/// An address rule is a regular expression, which no address parser reads.
#[test]
fn a_ban_of_a_pattern_of_addresses_is_listed() {
	let line = format!(r"notifybanlist banid=1 ip=192\\.0\\.2\\..* name {}", BAN_REST);
	assert_eq!(count(&line, r#"ip: Some("192\\.0\\.2\\..*")"#), 1);
}

/// The date a list of files tells for one written at `datetime`, in seconds since 1970.
fn listed_at(datetime: &str) -> Option<i64> {
	let line = format!(r"notifyfilelist cid=1 path=\/ name=a size=1 datetime={} type=1", datetime);
	let header = OutPacket::new_with_dir(Direction::S2C, Flags::empty(), PacketType::Command);
	match InMessage::new(&header.header(), line.as_bytes()).unwrap() {
		InMessage::FileList(list) => {
			list.iter().next().unwrap().date_time.map(|d| d.unix_timestamp())
		}
		other => panic!("{:?}", other),
	}
}

/// TeamSpeak 6 counts milliseconds, which were read as seconds: the list was thrown away.
#[test]
fn a_file_list_in_milliseconds_is_read() {
	let line = r"notifyfilelist cid=1 path=\/ return_code=2 name=folder size=0 datetime=1798168973265 type=0|name=a.txt size=10 datetime=1798168974577 type=1";
	assert_eq!(count(line, "InFileListPart"), 2);
	assert_eq!(listed_at("1798168973265"), Some(1798168973));
}

/// TeamSpeak 6 counts nanoseconds for one file, and sends no path beside the name.
#[test]
fn a_file_told_in_nanoseconds_without_a_path_is_read() {
	let line = r"notifyfileinfo cid=1 name=\/a.txt size=10 datetime=1798168974577924194";
	assert_eq!(count(line, "InFileInfoPart"), 1);
	assert_eq!(count(line, "path: None"), 1);
}

#[test]
fn the_size_of_a_file_date_says_its_unit() {
	// Seconds, as TeamSpeak 3 counts, up to the last number taken for seconds.
	assert_eq!(listed_at("1"), Some(1));
	assert_eq!(listed_at("1798168973"), Some(1798168973));
	assert_eq!(listed_at("99999999999"), Some(99999999999));
	assert_eq!(listed_at("100000000000"), Some(100000000));
	assert_eq!(listed_at("99999999999999"), Some(99999999999));
	assert_eq!(listed_at("100000000000000000"), Some(100000000));
	assert_eq!(listed_at("9223372036854775807"), Some(9223372036));
}

/// What makes no sense leaves the file in the list without a date.
#[test]
fn a_file_with_no_sense_for_a_date_is_listed_without_one() {
	for datetime in [
		"",
		"0",
		"-1",
		"-9223372036854775808",
		"100000000000000",
		"99999999999999999",
		"9223372036854775808",
		"99999999999999999999999999999999",
		"tomorrow",
		"1.5",
	] {
		assert_eq!(listed_at(datetime), None, "{}", datetime);
	}
	// A row without one does not take the date of the first.
	let line = r"notifyfilelist cid=1 path=\/ name=a size=1 datetime=1798168973 type=1|name=b size=1 type=1";
	assert_eq!(count(line, "date_time: None"), 1);
}

/// TeamSpeak 6 answers `clientdbfind` with the database ids alone, and the answer was thrown away.
#[test]
fn a_search_answered_with_database_ids_alone_is_read() {
	let line = "notifyclientdbfind cldbid=203|cldbid=4";
	assert_eq!(count(line, "InClientDbFindPart"), 2);
	assert_eq!(count(line, "ClientDbId(203)"), 1);
	assert_eq!(count(line, "uid: None"), 2);
}

/// What a server tells of one is not given to the next.
#[test]
fn what_is_told_of_one_found_stays_with_it() {
	let line = "notifyclientdbfind cldbid=203 client_unique_identifier=AAAA client_nickname=someone|cldbid=4";
	assert_eq!(count(line, r#"Some("someone")"#), 1);
	assert_eq!(count(line, "uid: None"), 1);
}

/// Without the id there is nothing to tell apart: still not an answer.
#[test]
fn a_search_answer_without_an_id_is_not_read() {
	assert!(read("notifyclientdbfind client_nickname=someone").starts_with("not read"));
}

/// TeamSpeak 6 tells some edits of the server without `reasonid`, and they were thrown away.
#[test]
fn an_edit_of_the_server_without_a_reason_is_read() {
	let line = "notifyserveredited invokerid=1 invokername=someone virtualserver_name=renamed";
	assert_eq!(count(line, r#"Some("renamed")"#), 1);
	assert_eq!(count(line, "reason: None"), 1);
}

/// The name and field told of a line which cannot be read.
fn told_of(line: &[u8]) -> (String, Option<&'static str>) {
	let header = OutPacket::new_with_dir(Direction::S2C, Flags::empty(), PacketType::Command);
	let error = InMessage::new(&header.header(), line).unwrap_err();
	match unread_message(line, &error) {
		StreamItem::UnreadMessage { name, field } => (name, field),
		other => panic!("{:?}", other),
	}
}

/// A message thrown away is told of, by name and field and nothing of what it holds.
#[test]
fn a_message_not_read_is_told_without_its_content() {
	let line = b"notifybanlist banid=secret ip=192.0.2.7 name=someone";
	let told = told_of(line);
	assert_eq!(told, ("notifybanlist".into(), Some("BanId")));
	let text = format!("{:?}", told);
	assert!(!text.contains("secret") && !text.contains("192.0.2.7") && !text.contains("someone"));
	assert_eq!(
		told_of(b"notifyclientdbfind x=1"),
		("notifyclientdbfind".into(), Some("ClientDbId"))
	);
}

/// A server can send anything: what is told of it stays small and nothing falls over.
#[test]
fn any_line_is_read_or_told_without_falling_over() {
	let long = [b"notifybanlist banid=".as_slice(), &[b'9'; 100_000]].concat();
	assert_eq!(told_of(&long), ("notifybanlist".into(), Some("BanId")));
	assert_eq!(told_of(b"notifybanlist \xff\xfe=\xff").0, "notifybanlist");
	let header = OutPacket::new_with_dir(Direction::S2C, Flags::empty(), PacketType::Command);
	let lines: &[&[u8]] = &[
		b"notifybanlist banid=1 ip= name uid mytsid lastnickname created=1 duration=1 invokercldbid=1 invokername reason enforcements=0|banid=2 ip=x|||",
		br"notifyfilelist cid=1 path=\/ name=a size=1 datetime=1798168973265 type=1|name=b\",
		br"notifyfileinfo cid=1 name=\/a size=1 datetime=1798168974577924194|cid=2",
		b"notifyclientdbfind cldbid=1|cldbid= client_nickname|x",
		b"notifyserveredited invokerid=1 invokername=a reasonid= virtualserver_name",
	];
	// Every beginning of each line, as a packet cut short or made up would be.
	for line in lines {
		for end in 0..=line.len() {
			if let Err(error) = InMessage::new(&header.header(), &line[..end]) {
				unread_message(&line[..end], &error);
			}
		}
	}
}

/// `clientdbinfo` is answered by a line with no command name. It names no command and carries no
/// number, so it is handed up as it came, to whoever knows what it asked.
#[test]
fn a_line_without_a_command_name_is_handed_up() {
	let header = OutPacket::new_with_dir(Direction::S2C, Flags::empty(), PacketType::Command);
	let line = b"client_unique_identifier=AAAA client_nickname=someone client_database_id=203";
	match InMessage::new(&header.header(), line) {
		Err(ts_bookkeeping::messages::ParseError::UnknownCommand(name)) => assert_eq!(name, ""),
		other => panic!("{:?}", other),
	}
}

/// A transfer refused for lack of a permission names it (lines of TeamSpeak 6.0.0-beta15.1), and one
/// which failed for another reason names none.
#[test]
fn a_refused_transfer_names_its_permission() {
	let missing = |line: &str| {
		let InMessage::FiletransferStatus(message) = parse_msg(line) else {
			panic!("{line} is no status of a transfer");
		};
		let part = message.iter().next().unwrap();
		(part.status, part.missing_permission_id.map(|p| p.0))
	};
	assert_eq!(
		missing(
			r"notifystatusfiletransfer clientftfid=21 status=2568 failed_permid=241 msg=insufficient\sclient\spermissions\s(failed\son\si_ft_needed_file_upload_power) size=0"
		),
		(TsError::PermissionsClientInsufficient, Some(241))
	);
	assert_eq!(
		missing(
			r"notifystatusfiletransfer clientftfid=12 status=2050 msg=file\salready\sexists size=10"
		),
		(TsError::FileAlreadyExists, None)
	);
}

/// What a server told of itself, and then `lines`.
fn book_after(lines: &[String]) -> Book {
	let InMessage::InitServer(init) = init_server("0") else { unreachable!() };
	let key = tsproto_types::crypto::EccKeyPrivP256::create().to_pub();
	let mut book = Book::new(key, &init, None);
	for line in lines {
		book.handle_command(&parse_msg(line)).unwrap_or_else(|e| panic!("{line}: {e}"));
	}
	book
}

/// The address and mode of the banner of a channel, and its storage quota.
fn banner_and_quota(channel: &Channel) -> (Option<&str>, Option<&str>, Option<u32>) {
	(channel.banner_gfx_url.as_deref(), channel.banner_mode.as_deref(), channel.storage_quota)
}

/// The three as a server writes them.
const SHOWN: &str =
	r"channel_banner_gfx_url=https:\/\/example.com\/a.png channel_banner_mode=2 channel_storage_quota=7";

const LISTED: &str = "channel_topic channel_codec=4 channel_codec_quality=6 channel_maxclients=-1 channel_maxfamilyclients=-1 channel_order=0 channel_flag_permanent=1 channel_flag_semi_permanent=0 channel_flag_default=0 channel_flag_password=0 channel_codec_latency_factor=1 channel_codec_is_unencrypted=1 channel_delete_delay=0 channel_flag_maxclients_unlimited=1 channel_flag_maxfamilyclients_unlimited=0 channel_flag_maxfamilyclients_inherited=1 channel_needed_talk_power=0 channel_forced_silence=0 channel_name_phonetic channel_icon_id=0";

const CREATED: &str = "notifychannelcreated cid=2 cpid=0 invokerid=0 invokername=Server channel_order=0 channel_name=made channel_flag_permanent=1";

/// The banner of a channel and its storage quota are told when it is listed, made or shown, and
/// follow every edit. They were kept from the list alone, or not at all.
#[test]
fn the_banner_and_the_quota_of_a_channel_are_kept_and_follow_an_edit() {
	let told = (Some("https://example.com/a.png"), Some("2"), Some(7));
	for first in [
		format!("channellist cid=2 cpid=0 channel_name=listed {LISTED} {SHOWN}"),
		format!("{CREATED} {SHOWN}"),
		format!("notifychannelshow cid=2 cpid=0 channel_name=shown {SHOWN}"),
	] {
		let mut book = book_after(&[first]);
		assert_eq!(banner_and_quota(&book.channels[&ChannelId(2)]), told);
		// What an edit does not name stays, and an address taken away is told as an empty one.
		for (edit, after) in [
			("channel_name=renamed", told),
			("channel_banner_gfx_url", (Some(""), Some("2"), Some(7))),
			("channel_banner_mode=0", (Some(""), Some("0"), Some(7))),
			("channel_storage_quota=4294967295", (Some(""), Some("0"), Some(u32::MAX))),
		] {
			let edit = format!("notifychanneledited cid=2 reasonid=10 {edit}");
			book.handle_command(&parse_msg(&edit)).unwrap();
			assert_eq!(banner_and_quota(&book.channels[&ChannelId(2)]), after, "{edit}");
		}
	}
}

/// A server which tells none of the three leaves them not told, and no other value stands for it.
#[test]
fn a_channel_of_a_server_which_tells_no_banner_and_no_quota_has_none() {
	let mut book = book_after(&[CREATED.into()]);
	assert_eq!(banner_and_quota(&book.channels[&ChannelId(2)]), (None, None, None));
	book.handle_command(&parse_msg("notifychanneledited cid=2 reasonid=10 channel_name=b")).unwrap();
	assert_eq!(banner_and_quota(&book.channels[&ChannelId(2)]), (None, None, None));
}

/// A quota which makes no sense is left out, and the rest of the message is read.
#[test]
fn a_quota_with_no_sense_does_not_throw_away_the_edit() {
	for quota in ["", "=", "=-1", "=many", "=18446744073709551615"] {
		let edit = format!(
			"notifychanneledited cid=2 reasonid=10 channel_name=renamed channel_storage_quota{quota}"
		);
		let book = book_after(&[format!("{CREATED} {SHOWN}"), edit]);
		let channel = &book.channels[&ChannelId(2)];
		assert_eq!((channel.name.as_str(), channel.storage_quota), ("renamed", Some(7)), "{quota}");
	}
}

/// What is logged while `run` does its work.
fn logged(run: impl FnOnce()) -> String {
	use std::sync::{Arc, Mutex};
	#[derive(Clone, Default)]
	struct Kept(Arc<Mutex<Vec<u8>>>);
	impl std::io::Write for Kept {
		fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
			self.0.lock().unwrap().extend_from_slice(data);
			Ok(data.len())
		}
		fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
	}
	let kept = Kept::default();
	let writer = kept.clone();
	let log = tracing_subscriber::fmt().with_ansi(false).with_writer(move || writer.clone());
	tracing::subscriber::with_default(log.finish(), run);
	let kept = kept.0.lock().unwrap();
	String::from_utf8_lossy(&kept).into_owned()
}

/// An argument which is not declared is warned of by its name, and a piece of a text which stands
/// where a name does is not repeated.
#[test]
fn a_warning_of_an_argument_holds_no_content() {
	let log = logged(|| {
		parse_msg("notifychanneledited cid=2 reasonid=10 channel_new_field=hidden");
		parse_msg("notifychanneledited cid=2 reasonid=10 channel_topic=meet Someone at 192.0.2.7");
		parse_msg("notifychanneledited cid=2 reasonid=10 channel_storage_quota=hidden");
	});
	assert!(log.contains("channel_new_field"), "{log}");
	assert!(log.contains("not a name"), "{log}");
	assert!(log.contains("Left out an argument"), "{log}");
	for held in ["hidden", "Someone", "192.0.2.7"] {
		assert!(!log.contains(held), "{held}: {log}");
	}
}

/// The name of a command a server made up is cut, and cleared as its other words are.
#[test]
fn the_name_of_a_command_is_made_fit_for_a_log() {
	assert_eq!(crate::command_name(b"notifyx"), "notifyx");
	assert_eq!(crate::command_name("a\n\u{202e}b".as_bytes()), "ab");
	assert_eq!(crate::command_name(&[b'a'; 5000]).len(), 200);
}

/// A message about a client or a channel the book does not have was dropped with a warning alone.
#[test]
fn a_message_the_book_does_not_take_is_told_by_name() {
	let mut book = book_after(&[CREATED.into()]);
	for (line, name, missing) in [
		("notifyclientmoved ctid=2 reasonid=0 clid=9", "notifyclientmoved", Some("Client")),
		("notifychanneledited cid=77 reasonid=10 channel_name=secret", "notifychanneledited", Some("Channel")),
		("notifytextmessage targetmode=1 msg=secret invokerid=3 invokername=someone", "notifytextmessage", None),
	] {
		let msg = parse_msg(line);
		let error = book.handle_command(&msg).expect_err(line);
		match untaken_message(&msg, &error) {
			StreamItem::UnreadMessage { name: told, field } => {
				assert_eq!((told.as_str(), field), (name, missing))
			}
			other => panic!("{other:?}"),
		}
	}
}

/// A connection whose try under way ends with this error. No address of it can be reached.
fn failing(error: Error, again: bool) -> Connection {
	let nowhere: std::net::SocketAddr = "127.0.0.1:1".parse().unwrap();
	let mut con = Connection::build(nowhere).identity(crate::Identity::create()).connect().unwrap();
	con.outage = Some(Outage::lost(None, tokio::time::Instant::now(), nowhere));
	con.state = ConnectionState::Connecting(Box::pin(async { Err(error) }), again);
	con
}

async fn told_within(con: &mut Connection, secs: u64) -> Option<String> {
	let mut events = con.events();
	let next = futures::StreamExt::next(&mut events);
	let next = tokio::time::timeout(std::time::Duration::from_secs(secs), next).await;
	next.ok().map(|item| match item {
		Some(Err(error)) => error.to_string(),
		other => panic!("{other:?}"),
	})
}

#[tokio::test(start_paused = true)]
async fn a_lost_connection_is_looked_for_until_the_server_answers() {
	let unresolved = || {
		let error = crate::resolver::Error::TsdnsAddressNotFound;
		Error::ResolveAddress(Box::new(error))
	};
	// Tried for an hour, and nobody is told of it.
	let mut lost = failing(unresolved(), true);
	assert_eq!(told_within(&mut lost, 3600).await, None);
	// What the server answers ends it, and so does a first connection that finds nobody.
	let refused = Error::ConnectTs(TsError::ClientInvalidPassword);
	assert!(told_within(&mut failing(refused, true), 3600).await.is_some());
	assert!(told_within(&mut failing(unresolved(), false), 3600).await.is_some());
}
