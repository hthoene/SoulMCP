//! What decides in SoulMCP, without a server: which functions there are, which key may do what,
//! and what an agent sees of it.
//!
//! | Module | For |
//! |---|---|
//! | [`register`] | the functions there are, ours and those of other plugins |
//! | [`node`], [`rights`], [`level`] | rights and what decides about each |
//! | [`commands`] | which commands of the server a key may run, and what they may do then |
//! | [`key`], [`keys`] | the keys of agents and their file |
//! | [`view`] | what one key sees and may call |
//! | [`core`](mod@core) | all of it together, and what a change reaches |
//! | [`gate`] | what every request goes through |
//! | [`protocol`] | the messages of MCP |
//! | [`doors`] | how an agent sees its functions, and finds others |
//! | [`usage`], [`guard`], [`net`] | limits, wrong keys, addresses |
//! | [`area`], [`trust`] | where a key may build, and for which players |
//! | [`jobs`], [`journal`], [`told`] | questions to people, the log, what an agent is told |
//! | [`events`] | what has happened lately, for agents that wait |
//! | [`undo`] | what can be taken back |
//! | [`chat`], [`players`] | the chat as agents may read it, bans and statistics |
//! | [`worlds`], [`backups`] | the folders of worlds on the disk, and their backups |
//! | [`files`] | files of the server: where a path leads, what is hidden, how they are changed |
//! | [`pages`] | what plugins offer for a panel: what a key sees of it, and how it is changed |
//! | [`settings`] | the settings of the plugin |

#![forbid(unsafe_code)]

pub mod area;
pub mod backups;
pub mod chat;
pub mod commands;
pub mod core;
pub mod doors;
pub mod events;
pub mod files;
pub mod gate;
pub mod guard;
pub mod hide;
pub mod jobs;
pub mod journal;
pub mod key;
pub mod keys;
pub mod level;
pub mod lock;
pub mod net;
pub mod node;
pub mod packs;
pub mod pages;
pub mod players;
pub mod protocol;
pub mod register;
pub mod restart;
pub mod rights;
pub mod search;
pub mod server_log;
pub mod settings;
mod share;
pub mod time;
pub mod told;
pub mod trust;
pub mod undo;
pub mod usage;
pub mod view;
pub mod worlds;

pub use toml;

pub use crate::core::Core;
