use heck::*;
use once_cell::sync::Lazy;
use serde::Deserialize;

use crate::*;

pub const DATA_STR: &str =
	include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/declarations/Messages.toml"));

pub static DATA: Lazy<MessageDeclarations> = Lazy::new(|| {
	let mut data: MessageDeclarations = toml::from_str(DATA_STR).unwrap();
	data.correct();
	data
});

/// Where servers send something else than the declarations say. The declarations are a repository
/// of their own, so the differences are written here, over them.
///
/// Fields which the declarations do not have: `(map, name on the wire, name in Rust, type)`.
const ADDED_FIELDS: &[(&str, &str, &str, &str)] = &[
	// The address of a ban is a rule: a regular expression, or nothing for a ban by name or by
	// identity. It is not an address which can be parsed.
	("ip@ban", "ip", "Ip", "str"),
	// When a file was written: TeamSpeak 3 counts seconds, TeamSpeak 6 milliseconds in a list and
	// nanoseconds for one file.
	("datetime@file", "datetime", "DateTime", "FileDateTime"),
];

/// Attributes which are not as declared: `(message, declared, read as)`. Each one is read from its
/// own row alone: a row without it, or with an empty value, has none. It never takes the value of
/// the first row, as the other attributes do.
const PER_ROW: &[(&str, &str, &str)] = &[
	("BanList", "ip", "ip@ban?"),
	("FileList", "datetime", "datetime@file?"),
	("FileInfo", "datetime", "datetime@file?"),
	// TeamSpeak 6 answers `clientdbfind` with the database ids alone.
	("ClientDbFind", "client_unique_identifier", "client_unique_identifier?"),
	("ClientDbFind", "client_nickname", "client_nickname?"),
	("ClientDbFind", "client_lastconnected", "client_lastconnected?"),
	("ClientDbFind", "client_totalconnections", "client_totalconnections?"),
];

/// Fields which are read as another type than declared: `(map, declared, read as)`.
const RETYPED: &[(&str, &str, &str)] = &[
	// It stands beside the name of the room and all the rest of it: a number which makes no sense
	// is left out, and the room or the edit is read without it.
	("channel_storage_quota", "u32", "LenientU32"),
];

/// Attributes which a message has and the declarations do not say: `(message, attribute)`.
const ADDED: &[(&str, &str)] = &[
	// The banner of a room, and the MiB of files it may hold (TeamSpeak 6). A list of channels
	// tells them, and so does what a server says of a channel made or changed later.
	("ChannelCreated", "channel_banner_gfx_url?"),
	("ChannelCreated", "channel_banner_mode?"),
	("ChannelShow", "channel_banner_gfx_url?"),
	("ChannelShow", "channel_banner_mode?"),
	("ChannelEdited", "channel_banner_gfx_url?"),
	("ChannelEdited", "channel_banner_mode?"),
	("ChannelEdited", "channel_storage_quota?"),
	// A file transfer refused for lack of a permission names it, as a refused command does.
	("FiletransferStatus", "failed_permid?"),
];

/// Attributes which a server may leave out, though they are declared as always there.
const OPTIONAL: &[(&str, &str)] = &[
	// TeamSpeak 6 answers `ftgetfileinfo` with the whole path as the name and no path beside it.
	("FileInfo", "path"),
	// TeamSpeak 6 tells some edits of the server without a reason.
	("ServerEdited", "reasonid"),
];

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct MessageDeclarations {
	pub fields: Vec<Field>,
	pub msg_group: Vec<MessageGroup>,
}

impl MessageDeclarations {
	fn correct(&mut self) {
		for &(map, ts, pretty, type_s) in ADDED_FIELDS {
			self.fields.push(Field {
				map: map.into(),
				ts: ts.into(),
				pretty: pretty.into(),
				type_s: type_s.into(),
				modifier: None,
			});
		}
		// A correction which finds nothing to correct is a mistake, not something to pass over.
		for &(map, declared, read_as) in RETYPED {
			let field = self
				.fields
				.iter_mut()
				.find(|f| f.map == map && f.type_s == declared)
				.unwrap_or_else(|| panic!("Cannot find field {} of type {}", map, declared));
			field.type_s = read_as.into();
		}
		for &(message, declared, read_as) in PER_ROW {
			let msg = self.message_mut(message);
			let attribute = msg
				.attributes
				.iter_mut()
				.find(|a| *a == declared)
				.unwrap_or_else(|| panic!("{} has no attribute {}", message, declared));
			*attribute = read_as.into();
			msg.per_row.push(read_as.into());
		}
		for &(message, attribute) in ADDED {
			let msg = self.message_mut(message);
			let bare = attribute.trim_end_matches('?');
			assert!(
				!msg.attributes.iter().any(|a| a.trim_end_matches('?') == bare),
				"{} has an attribute {} already",
				message,
				bare
			);
			msg.attributes.push(attribute.into());
		}
		for &(message, declared) in OPTIONAL {
			let attribute = self
				.message_mut(message)
				.attributes
				.iter_mut()
				.find(|a| *a == declared)
				.unwrap_or_else(|| panic!("{} has no attribute {}", message, declared));
			attribute.push('?');
		}
	}

	fn message_mut(&mut self, name: &str) -> &mut Message {
		self.msg_group
			.iter_mut()
			.flat_map(|g| g.msg.iter_mut())
			.find(|m| m.name == name)
			.unwrap_or_else(|| panic!("Cannot find message {}", name))
	}

	pub fn get_message_opt(&self, name: &str) -> Option<&Message> {
		self.msg_group.iter().flat_map(|g| g.msg.iter()).find(|m| m.name == name)
	}

	pub fn get_message(&self, name: &str) -> &Message {
		self.get_message_opt(name).unwrap_or_else(|| panic!("Cannot find message {}", name))
	}

	pub fn get_message_group(&self, msg: &Message) -> &MessageGroup {
		for g in &self.msg_group {
			for m in &g.msg {
				if std::ptr::eq(m, msg) {
					return g;
				}
			}
		}
		panic!("Cannot find message group for message");
	}

	pub fn get_field(&self, mut map: &str) -> &Field {
		if map.ends_with('?') {
			map = &map[..map.len() - 1];
		}
		if let Some(f) = self.fields.iter().find(|f| f.map == map) {
			f
		} else {
			panic!("Cannot find field {}", map);
		}
	}

	pub fn uses_lifetime(&self, msg: &Message) -> bool {
		for a in &msg.attributes {
			let field = self.get_field(a);
			if field.get_type(a).unwrap().to_ref(true).uses_lifetime() {
				return true;
			}
		}
		false
	}
}

#[derive(Deserialize, Debug, Clone, Eq, Hash, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Field {
	/// Internal name of this declarations file to map fields to messages.
	pub map: String,
	/// The name as called by TeamSpeak in messages.
	pub ts: String,
	/// The pretty name in PascalCase. This will be used for the fields in rust.
	pub pretty: String,
	#[serde(rename = "type")]
	pub type_s: String,
	#[serde(rename = "mod")]
	pub modifier: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct MessageGroup {
	pub default: MessageGroupDefaults,
	pub msg: Vec<Message>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct MessageGroupDefaults {
	pub s2c: bool,
	pub c2s: bool,
	pub response: bool,
	pub low: bool,
	pub np: bool,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Message {
	/// How we call this message.
	pub name: String,
	/// How TeamSpeak calls this message.
	pub notify: Option<String>,
	pub attributes: Vec<String>,
	/// The attributes which are read from their own row alone, see `PER_ROW`.
	#[serde(skip)]
	pub per_row: Vec<String>,
}

impl Field {
	pub fn get_rust_name(&self) -> String { self.pretty.to_snake_case() }

	/// Takes the attribute to look if it is optional
	pub fn get_type(&self, a: &str) -> Result<RustType> {
		RustType::with(&self.type_s, a.ends_with('?'), None, false, self.is_array())
	}

	/// Returns if this field is optional in the message.
	pub fn is_opt(&self, msg: &Message) -> bool { !msg.attributes.iter().any(|a| *a == self.map) }

	pub fn is_array(&self) -> bool { self.modifier.as_ref().map(|s| s == "array").unwrap_or(false) }
}
