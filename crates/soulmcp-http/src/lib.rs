//! The connection of SoulMCP: bytes to requests, and answers back. It knows nothing of agents,
//! keys and functions; [`Service`] does.
//!
//! Only what MCP needs of HTTP/1.1: a request is a head and a body, one for each connection, and
//! its answer is one piece or a stream of events. Whoever may come in is decided after the head and
//! before the body, so that strangers make the server read 16 kB at most.
//!
//! | Module | For |
//! |---|---|
//! | [`head`] | what a request says before its body, and what makes it refused |
//! | [`Server`] | the port, a thread for each connection, and the end of all of them |
//! | [`Line`] | the way back to the agent |
//! | [`Tls`] | the certificate and key of the operator, if the port is encrypted |

#![forbid(unsafe_code)]

mod body;
pub mod head;
mod line;
mod places;
mod server;
mod tls;
mod wire;

pub use head::Head;
pub use line::{Answer, Line};
pub use server::{Options, Server, Service};
pub use tls::{Files, Tls, TlsError};
