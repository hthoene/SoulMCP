//! Pictures of a world for agents, made of plain numbers: this crate knows no server.

#![forbid(unsafe_code)]

mod digits;
mod map;
mod paper;
mod view;

pub use map::{Column, Map, Mark};
pub use view::{Eye, HEIGHT, Look, Scene, Shape, Side, WIDTH};
