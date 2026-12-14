//! Android device discovery and transport for Hematite.
//!
//! Hematite talks to phones through Android's own device bridge rather than a
//! vendor-specific driver stack. That is what makes it work across
//! manufacturers: the phone side is the same everywhere, and the same protocol
//! also runs over the network.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

pub mod adb;
pub mod contacts;
pub mod content;
pub mod messages;
pub mod photos;

pub use adb::{AdbClient, AdbError, DEFAULT_ADB_PORT, Device, DeviceState, FileStat, ShellOutput};
pub use contacts::{Contact, from_rows as contacts_from_rows};
pub use content::{Row, parse_rows};
pub use messages::{Direction, Message, from_rows as messages_from_rows};
pub use photos::{MediaItem, from_rows as media_from_rows, human_size};
