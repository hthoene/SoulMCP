//! A connection as the rest of the crate sees it, whether it is encrypted or not.

use std::cell::{Cell, RefCell};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;

use rustls::ServerConnection;

use crate::tls::Tls;

/// Bytes that may come without anything for us in them: a handshake is far smaller, and a record
/// has 16 kB.
const MOST_SILENT: usize = 64 * 1024;

/// A connection. Only one thread uses it.
#[derive(Debug)]
pub(crate) struct Wire {
    tcp: Arc<TcpStream>,
    tls: RefCell<Option<Box<ServerConnection>>>,
    /// Whether nothing has come yet.
    is_new: Cell<bool>,
    /// Bytes that have come since there was something for us.
    silent: Cell<usize>,
}

impl Wire {
    pub(crate) const fn plain(tcp: Arc<TcpStream>) -> Self {
        Self {
            tcp,
            tls: RefCell::new(None),
            is_new: Cell::new(true),
            silent: Cell::new(0),
        }
    }

    /// The handshake is part of reading, so its time is that of the head.
    pub(crate) fn encrypted(tcp: Arc<TcpStream>, tls: &Tls) -> Result<Self, rustls::Error> {
        let connection = Box::new(tls.connection()?);
        Ok(Self {
            tls: RefCell::new(Some(connection)),
            ..Self::plain(tcp)
        })
    }

    pub(crate) const fn tcp(&self) -> &Arc<TcpStream> {
        &self.tcp
    }

    /// Reads what comes next: 0 bytes at the end, `None` if it was nothing for us.
    /// [`ErrorKind::Unsupported`] means a request that is not encrypted although it has to be; the
    /// answer to it is not encrypted either.
    pub(crate) fn read(&self, piece: &mut [u8]) -> io::Result<Option<usize>> {
        let mut tls = self.tls.borrow_mut();
        let Some(own) = tls.as_mut() else {
            return (&*self.tcp).read(piece).map(Some);
        };
        if self.is_new.get() {
            let mut first = [0];
            // A handshake begins with 22, a request with the name of its method.
            if self.tcp.peek(&mut first)? == 1 && first[0].is_ascii_uppercase() {
                *tls = None;
                return Err(ErrorKind::Unsupported.into());
            }
            self.is_new.set(false);
        }
        if let Some(count) = decrypted(own, piece)? {
            return Ok(Some(count));
        }
        let count = own.read_tls(&mut &*self.tcp)?;
        if count == 0 {
            return Ok(Some(0));
        }
        if let Err(error) = own.process_new_packets() {
            // Tells the other side why, if it still listens.
            let _ = flush(own, &self.tcp);
            return Err(io::Error::new(ErrorKind::InvalidData, error));
        }
        flush(own, &self.tcp)?;
        let read = decrypted(own, piece)?;
        let silent = self.silent.get() + count;
        self.silent.set(if read.is_some() { 0 } else { silent });
        if self.silent.get() > MOST_SILENT {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(read)
    }

    /// Writes all of it.
    pub(crate) fn write(&self, mut bytes: &[u8]) -> io::Result<()> {
        let mut tls = self.tls.borrow_mut();
        let Some(tls) = tls.as_mut() else {
            return (&*self.tcp).write_all(bytes);
        };
        // Before the end of the handshake nobody could read it.
        if tls.is_handshaking() {
            return Err(ErrorKind::NotConnected.into());
        }
        while !bytes.is_empty() {
            let count = tls.writer().write(bytes)?;
            bytes = bytes.get(count..).unwrap_or_default();
            flush(tls, &self.tcp)?;
        }
        Ok(())
    }

    /// Whether the other side has hung up.
    pub(crate) fn is_gone(&self) -> bool {
        let look = || {
            self.tcp.set_nonblocking(true)?;
            let gone = self.has_ended();
            self.tcp.set_nonblocking(false)?;
            gone
        };
        match look() {
            Ok(is_gone) => is_gone,
            Err(error) => error.kind() != ErrorKind::WouldBlock,
        }
    }

    fn has_ended(&self) -> io::Result<bool> {
        let mut tls = self.tls.borrow_mut();
        let Some(tls) = tls.as_mut() else {
            return Ok(self.tcp.peek(&mut [0])? == 0);
        };
        // The end may stand behind something else. What is longer waits for the next look.
        for _ in 0..8 {
            if tls.read_tls(&mut &*self.tcp)? == 0 {
                return Ok(true);
            }
            let state = tls.process_new_packets().map_err(io::Error::other)?;
            if state.peer_has_closed() {
                return Ok(true);
            }
            // After its request an agent has nothing to say.
            while decrypted(tls, &mut [0; 1024])?.is_some_and(|count| count > 0) {}
        }
        Ok(false)
    }

    /// Says that nothing more comes.
    pub(crate) fn end(&self) {
        if let Some(tls) = self.tls.borrow_mut().as_mut() {
            tls.send_close_notify();
            // Whoever is gone does not need it.
            let _ = flush(tls, &self.tcp);
        }
        let _ = self.tcp.shutdown(Shutdown::Write);
    }
}

/// What is decrypted already: 0 bytes at the end, `None` if there is nothing yet.
fn decrypted(tls: &mut ServerConnection, piece: &mut [u8]) -> io::Result<Option<usize>> {
    match tls.reader().read(piece) {
        Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(None),
        read => read.map(Some),
    }
}

fn flush(tls: &mut ServerConnection, mut tcp: &TcpStream) -> io::Result<()> {
    while tls.wants_write() {
        match tls.write_tls(&mut tcp) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Err(error) if error.kind() != ErrorKind::Interrupted => return Err(error),
            _ => {}
        }
    }
    Ok(())
}
