//! What decides in SoulMCP, without a server: which functions there are, which key may do what,
//! and what an agent sees of it.
//!
//! | Module | For |
//! |---|---|
//! | [`register`] | the functions there are, ours and those of other plugins |
//! | [`node`], [`rights`], [`level`] | rights and what decides about each |
//! | [`key`], [`keys`] | the keys of agents and their file |
//! | [`view`] | what one key sees and may call |
//! | [`core`](mod@core) | all of it together, and what a change reaches |
//! | [`settings`] | the settings of the plugin |

#![forbid(unsafe_code)]

pub mod core;
pub mod key;
pub mod keys;
pub mod level;
pub mod node;
pub mod register;
pub mod rights;
pub mod settings;
pub mod time;
pub mod view;

pub use crate::core::Core;
