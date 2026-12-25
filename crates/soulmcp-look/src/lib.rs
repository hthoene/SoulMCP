//! Pictures of a world for agents, made of plain numbers: this crate knows no server.

#![forbid(unsafe_code)]

mod digits;
mod map;

pub use map::{Column, Map, Mark};
