//! Files of the server, for agents.
//!
//! | Module | For |
//! |---|---|
//! | [`dir`], [`place`] | where a path leads, without a way out by `..` or links |
//! | [`rules`] | what a key may see, read and change |
//! | [`mask`] | hides secrets in a file, and puts them back when it is written |
//! | [`read`], [`search`] | parts of a file, and what is where |
//! | [`edit`] | the new content of a file, and what is different in it |
//! | [`put`] | changes something in one step and keeps what was there |
//! | [`package`] | what a plugin says of itself |
//! | [`options`] | the settings of the server with their explanation |

pub mod dir;
pub mod edit;
pub mod mask;
pub mod options;
pub mod package;
pub mod place;
pub mod put;
pub mod read;
pub mod rules;
pub mod search;

pub use dir::{About, Dir, Kind};
pub use place::{Place, Spot, Wrong};
pub use rules::Rules;

#[cfg(test)]
mod tests;
