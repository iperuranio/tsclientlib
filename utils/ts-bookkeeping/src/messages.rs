use std::net::IpAddr;

use thiserror::Error;
use time::{Duration, OffsetDateTime};
use tsproto_packets::commands::CommandParser;
use tsproto_packets::packets::{Direction, InHeader, OutCommand, PacketType};
use tsproto_types::errors::Error;

use crate::*;

type Result<T> = std::result::Result<T, ParseError>;

#[derive(Error, Debug)]
#[non_exhaustive]
pub enum ParseError {
	#[error(transparent)]
	Base64(#[from] base64::DecodeError),

	#[error("Parameter {arg} not found in {name}")]
	ParameterNotFound { arg: &'static str, name: &'static str },
	#[error("Parameter {arg} not found in {name}")]
	ParameterNotFound2 { arg: String, name: String },
	#[error("Command {0} is unknown")]
	UnknownCommand(String),
	#[error(transparent)]
	StringParse(#[from] std::str::Utf8Error),
	#[error(transparent)]
	TsProto(#[from] tsproto_packets::Error),
	/// Gets thrown when parsing a specific command with the wrong input.
	#[error("Command {0} is wrong")]
	WrongCommand(String),
	#[error("Wrong newprotocol flag ({0})")]
	WrongNewprotocol(bool),
	#[error("Wrong packet type {0:?}")]
	WrongPacketType(PacketType),
	#[error("Wrong direction {0:?}")]
	WrongDirection(Direction),
	#[error("Cannot parse \"{value}\" as int for parameter {arg} ({source})")]
	ParseInt { arg: &'static str, value: String, source: std::num::ParseIntError },
	#[error("Cannot parse \"{value}\" as SocketAddr for parameter {arg} ({source})")]
	ParseAddr { arg: &'static str, value: String, source: std::net::AddrParseError },
	#[error("Cannot parse \"{value}\" as float for parameter {arg} ({source})")]
	ParseFloat { arg: &'static str, value: String, source: std::num::ParseFloatError },
	#[error("Cannot parse \"{value}\" as bool for parameter {arg}")]
	ParseBool { arg: &'static str, value: String },
	#[error("Cannot parse \"{value}\" as SocketAddr for parameter {arg} ({source})")]
	ParseUid { arg: &'static str, value: String, source: base64::DecodeError },
	#[error("Cannot parse \"{value}\" as DateTimeOffset for parameter {arg} ({source})")]
	ParseDate { arg: &'static str, value: String, source: time::error::ComponentRange },
	#[error("Invalid value \"{value}\" for parameter {arg}")]
	InvalidValue { arg: &'static str, value: String },
}

/// When a file was written, from what a server says. TeamSpeak 3 counts seconds, TeamSpeak 6
/// milliseconds in `notifyfilelist` and nanoseconds in `notifyfileinfo`. Nothing says which it is
/// but the size of the number:
///
/// - 1 to 10^11 - 1: seconds (as milliseconds these would be before March 1973)
/// - 10^11 to 10^14 - 1: milliseconds (as seconds these would be after the year 5000)
/// - 10^17 and up: nanoseconds, which reach the year 2262 in 64 bits
///
/// Anything else (nothing, zero or less, between 10^14 and 10^17, not a number, past the year 9999)
/// is no date: the file is kept, without one.
fn file_date(value: &str) -> Option<OffsetDateTime> {
	let value: i64 = value.parse().ok()?;
	let nanoseconds_each: i128 = match value {
		1..=99_999_999_999 => 1_000_000_000,
		100_000_000_000..=99_999_999_999_999 => 1_000_000,
		100_000_000_000_000_000.. => 1,
		_ => return None,
	};
	OffsetDateTime::from_unix_timestamp_nanos(i128::from(value) * nanoseconds_each).ok()
}

/// The name of an argument as a warning may hold it. In a line which is not escaped as it should
/// be, a piece of a value stands where a name does: what does not look like a name is not repeated.
fn argument_name(name: &[u8]) -> &str {
	let fit = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_';
	match std::str::from_utf8(name) {
		Ok(name) if name.len() <= 64 && name.contains('_') && name.bytes().all(|c| fit(&c)) => name,
		Ok(name) if name.is_empty() => "without a name",
		_ => "not a name",
	}
}

impl ParseError {
	/// The field which could not be read, when the error is about one. Never its value.
	pub fn field(&self) -> Option<&'static str> {
		match self {
			Self::ParameterNotFound { arg, .. }
			| Self::ParseInt { arg, .. }
			| Self::ParseAddr { arg, .. }
			| Self::ParseFloat { arg, .. }
			| Self::ParseBool { arg, .. }
			| Self::ParseUid { arg, .. }
			| Self::ParseDate { arg, .. }
			| Self::InvalidValue { arg, .. } => Some(arg),
			_ => None,
		}
	}
}

pub trait InMessageTrait {
	fn new(header: &InHeader, args: CommandParser) -> Result<Self>
	where Self: Sized;
}

pub trait OutMessageTrait {
	fn to_packet(self) -> OutCommand;
}

pub trait OutMessageWithReturnTrait {
	fn to_packet(self, return_code: Option<&str>) -> OutCommand;
}

impl OutMessageTrait for OutCommand {
	fn to_packet(self) -> OutCommand { self }
}

pub mod s2c {
	#![allow(mismatched_lifetime_syntaxes)]
	use super::*;
	include!(concat!(env!("OUT_DIR"), "/s2c_messages.rs"));
}
pub mod c2s {
	#![allow(mismatched_lifetime_syntaxes)]
	use super::*;
	include!(concat!(env!("OUT_DIR"), "/c2s_messages.rs"));
}
