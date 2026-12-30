//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod agents;
pub mod alarms;
pub mod backup;
pub mod calc;
pub mod codes;
pub mod config;
pub mod date;
pub mod devices;
pub mod edit;
pub mod emoji;
pub mod feeds;
pub mod find;
pub mod i18n;
pub mod event_reminders;
pub mod ics;
pub mod layout;
pub mod newapps;
pub mod notes;
pub mod qr;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod search;
pub mod secrets;
pub mod session;
pub mod sets;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod toast;
pub mod tray_menu;
pub mod undo;
pub mod usage;

pub use smooth_shapes::{color, design, geom, rect, Rect};

/// The one place the product name lives.
pub const APP: &str = "Smooth";
/// What this version of it is called on the screen. Folders, keys and windows keep the name above.
pub const NAME: &str = "Smooth Plus";
