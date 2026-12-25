//! The port, and a thread for each connection.

use std::collections::BTreeMap;
use std::fmt::{self, Debug, Formatter};
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::body::{End, Incoming};
use crate::head::Head;
use crate::line::{Answer, Line};
use crate::places::{Places, Stranger};
use crate::tls::Tls;
use crate::wire::Wire;

/// How long whoever is let in may take to read why their request ended early.
const PATIENCE: Duration = Duration::from_secs(1);
/// The same for a stranger. Only what they still send has to arrive before the answer is lost.
const LITTLE_PATIENCE: Duration = Duration::from_millis(100);
/// The same for whoever has sent all of it. Nothing of it can be lost any more, apart from what some
/// send behind it without need.
const A_MOMENT: Duration = Duration::from_millis(10);
const STACK: usize = 256 * 1024;

/// What the server is told once.
#[derive(Clone, Debug)]
pub struct Options {
    /// Where it listens.
    pub address: SocketAddr,
    /// Connections at the same time.
    pub connections: usize,
    /// Connections from one address, or one /64 of IPv6, whose sender has not shown who they are. One
    /// more cuts the oldest. For a /56 it is twice as many.
    pub strangers: usize,
    /// New connections a second from one stranger's address that are encrypted; 0 for any number.
    pub handshakes_a_second: u32,
    /// Proxies that are believed when they say whom they speak for.
    pub proxies: Vec<IpAddr>,
    /// What it encrypts with, if it does.
    pub tls: Option<Arc<Tls>>,
    /// Time for the head, and for the handshake before it.
    pub head_time: Duration,
    /// Time for the body.
    pub body_time: Duration,
    /// Bytes the body has at most.
    pub most_body: usize,
}

impl Options {
    /// The usual times and sizes, and nothing encrypted.
    pub const fn new(address: SocketAddr, connections: usize, proxies: Vec<IpAddr>) -> Self {
        Self {
            address,
            connections,
            strangers: 8,
            handshakes_a_second: 20,
            proxies,
            tls: None,
            head_time: Duration::from_secs(10),
            body_time: Duration::from_secs(30),
            most_body: 1024 * 1024,
        }
    }
}

/// What stands behind the port. Every call is on the thread of its connection.
pub trait Service: Send + Sync + 'static {
    /// What is known of whoever may come in. It is dropped when their connection has ended, so it
    /// can count them.
    type Pass;

    /// Whether a request may come in, by its head alone and before anything more of it is read.
    fn admit(&self, head: &Head, from: IpAddr) -> Result<Self::Pass, Answer>;

    /// Answers a request; `None` if the answer has gone through the line, or goes there later since
    /// somebody has kept it. It has to come to an
    /// end soon after [`Server::stop`] is called, which waits for it.
    fn answer(
        &self,
        pass: &Self::Pass,
        head: &Head,
        body: &[u8],
        line: &mut Line,
    ) -> Option<Answer>;
}

struct Connection {
    /// Shared with whoever still answers on it.
    stream: Arc<TcpStream>,
    thread: Option<JoinHandle<()>>,
    /// Whether it has lost its place, and only its thread is still there for a moment.
    is_cut: bool,
}

struct Shared<S> {
    options: Options,
    service: Arc<S>,
    is_over: AtomicBool,
    connections: Mutex<BTreeMap<u64, Connection>>,
    places: Arc<Places>,
}

/// A port that is open until [`Server::stop`].
pub struct Server<S: Service> {
    shared: Arc<Shared<S>>,
    listener: Option<JoinHandle<()>>,
    address: SocketAddr,
}

impl<S: Service> Debug for Server<S> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("Server")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

fn send(answer: Option<Answer>, wire: &Wire) {
    // Whoever is gone does not need it.
    let _ = answer.map(|answer| answer.send(wire));
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<S: Service> Server<S> {
    /// Opens the port.
    pub fn start(options: Options, service: Arc<S>) -> io::Result<Self> {
        let listener = TcpListener::bind(options.address)?;
        let address = listener.local_addr()?;
        let shared = Arc::new(Shared {
            places: Places::new(options.connections, options.strangers),
            options,
            service,
            is_over: AtomicBool::new(false),
            connections: Mutex::default(),
        });
        let own = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("soulmcp-listen".to_owned())
            .stack_size(STACK);
        let listener = thread.spawn(move || own.listen(&listener))?;
        Ok(Self {
            shared,
            listener: Some(listener),
            address,
        })
    }

    /// Where it listens, with the port the system has chosen if none was given.
    pub const fn address(&self) -> SocketAddr {
        self.address
    }

    /// The connections there are.
    pub fn connections(&self) -> usize {
        self.shared.tidy().0
    }

    /// Closes the port and cuts all connections. Afterwards no thread of it is left.
    pub fn stop(&mut self) {
        let Some(listener) = self.listener.take() else {
            return;
        };
        self.shared.is_over.store(true, Ordering::Release);
        // Nothing but a connection wakes a thread that waits for one.
        while !listener.is_finished() {
            let _ = TcpStream::connect_timeout(&self.reachable(), Duration::from_millis(200));
            thread::sleep(Duration::from_millis(1));
        }
        let _ = listener.join();
        let connections = std::mem::take(&mut *locked(&self.shared.connections));
        for connection in connections.values() {
            let _ = connection.stream.shutdown(Shutdown::Both);
        }
        for thread in connections.into_values().filter_map(|one| one.thread) {
            let _ = thread.join();
        }
    }

    /// The address under which this machine reaches the port.
    fn reachable(&self) -> SocketAddr {
        let ip = match self.address.ip() {
            IpAddr::V4(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
            IpAddr::V6(ip) if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
            ip => ip,
        };
        SocketAddr::new(ip, self.address.port())
    }
}

impl<S: Service> Drop for Server<S> {
    fn drop(&mut self) {
        self.stop();
    }
}

impl<S: Service> Shared<S> {
    fn is_over(&self) -> bool {
        self.is_over.load(Ordering::Acquire)
    }

    /// Forgets the connections that have ended, and counts those that go on and those that were cut.
    fn tidy(&self) -> (usize, usize) {
        let mut connections = locked(&self.connections);
        let is_there = |one: &Connection| {
            let has_ended = one.thread.as_ref().is_some_and(JoinHandle::is_finished);
            !has_ended || Arc::strong_count(&one.stream) > 1
        };
        connections.retain(|_, one| is_there(one));
        let cut = connections.values().filter(|one| one.is_cut).count();
        (connections.len() - cut, cut)
    }

    /// Ends a connection for another one that takes its place.
    fn cut(&self, number: u64) {
        if let Some(connection) = locked(&self.connections).get_mut(&number) {
            connection.is_cut = true;
            let _ = connection.stream.shutdown(Shutdown::Both);
        }
    }

    fn listen(self: &Arc<Self>, listener: &TcpListener) {
        let mut number = 0;
        while !self.is_over() {
            let Ok((stream, from)) = listener.accept() else {
                // No more files, for example: that passes or it does not, but not by hurrying.
                thread::sleep(Duration::from_millis(50));
                continue;
            };
            if self.is_over() {
                continue;
            }
            let from = from.ip().to_canonical();
            // A proxy stands for many, and so does this machine, where a tunnel ends.
            let is_many = from.is_loopback() || self.options.proxies.contains(&from);
            let options = &self.options;
            if options.tls.is_some() && !is_many {
                let most = options.handshakes_a_second;
                if !self.places.may_shake_hands(from, most, Instant::now()) {
                    continue;
                }
            }
            let (there, cut) = self.tidy();
            // Those that were cut need a moment to end, and are no way to have endless threads.
            if cut >= options.connections {
                continue;
            }
            number += 1;
            let Some((stranger, cut)) = self.places.enter(number, from, is_many, there) else {
                continue;
            };
            if let Some(cut) = cut {
                self.cut(cut);
            }
            // Without a place in the list nobody could cut it, so it ends here.
            let _ = self.serve(number, stream, from, stranger);
        }
    }

    fn serve(
        self: &Arc<Self>,
        number: u64,
        stream: TcpStream,
        from: IpAddr,
        stranger: Stranger,
    ) -> io::Result<()> {
        let own = Arc::clone(self);
        let thread = thread::Builder::new()
            .name("soulmcp-agent".to_owned())
            .stack_size(STACK);
        let stream = Arc::new(stream);
        let connection = Connection {
            stream: Arc::clone(&stream),
            thread: None,
            is_cut: false,
        };
        locked(&self.connections).insert(number, connection);
        let thread = thread.spawn(move || own.talk(stream, from, stranger));
        let mut connections = locked(&self.connections);
        match thread {
            Ok(thread) => {
                if let Some(connection) = connections.get_mut(&number) {
                    connection.thread = Some(thread);
                }
                Ok(())
            }
            Err(error) => {
                connections.remove(&number);
                Err(error)
            }
        }
    }

    /// `stranger` counts until the connection has ended, or until they have shown who they are.
    fn talk(&self, stream: Arc<TcpStream>, from: IpAddr, stranger: Stranger) {
        // Answers are written in one go.
        let _ = stream.set_nodelay(true);
        let _ = stream.set_write_timeout(Some(self.options.head_time));
        let wire = match &self.options.tls {
            None => Wire::plain(stream),
            Some(tls) => match Wire::encrypted(stream, tls) {
                Ok(wire) => wire,
                // It would be for a certificate that is refused when it is read.
                Err(_) => return,
            },
        };
        let mut incoming = Incoming::new(&wire, self.options.head_time);
        let (head, pass) = match self.admit(&mut incoming, from) {
            Ok(admitted) => admitted,
            Err(end) => {
                send(end, &wire);
                return self.finish(&wire, LITTLE_PATIENCE);
            }
        };
        if !stranger.comes_in() {
            return;
        }
        let body = incoming.body(&head, self.options.most_body, self.options.body_time);
        let patience = if body.is_ok() { A_MOMENT } else { PATIENCE };
        let (answer, wire) = match body {
            Ok(body) => {
                let mut line = Line::new(wire);
                let answer = self.service.answer(&pass, &head, &body, &mut line);
                // Whoever has kept the line answers on it.
                let Some(wire) = line.into_wire() else {
                    return;
                };
                (answer, wire)
            }
            Err(end) => (end, wire),
        };
        send(answer, &wire);
        self.finish(&wire, patience);
    }

    /// Ends the connection so that the answer arrives: whoever still sends would get an error
    /// before it.
    fn finish(&self, wire: &Wire, patience: Duration) {
        wire.end();
        // Nobody decrypts what nobody wants.
        let rest = Wire::plain(Arc::clone(wire.tcp()));
        let mut rest = Incoming::new(&rest, patience.min(self.options.head_time));
        rest.skip(256 * 1024);
        let _ = wire.tcp().shutdown(Shutdown::Both);
    }

    /// Who it is by the head, and whether they may come in.
    fn admit(&self, incoming: &mut Incoming<'_>, from: IpAddr) -> Result<(Head, S::Pass), End> {
        let head = incoming.head()?;
        let from = self.speaks_for(&head, from);
        let pass = self.service.admit(&head, from).map_err(Some)?;
        Ok((head, pass))
    }

    /// The address of the agent. What a proxy says counts only if we know the proxy, and from
    /// the end: what stands in front the agent may have written.
    fn speaks_for(&self, head: &Head, from: IpAddr) -> IpAddr {
        let is_known = |address: &IpAddr| self.options.proxies.contains(address);
        if !is_known(&from) {
            return from;
        }
        let named = head.all("x-forwarded-for").rev();
        let mut named = named.flat_map(|value| value.rsplit(','));
        let stranger = named.find_map(|name| {
            let address = name.trim().parse::<IpAddr>().ok();
            let address = address.map(|address| address.to_canonical());
            // A name we cannot read ends what can be believed.
            match address {
                Some(address) if is_known(&address) => None,
                other => Some(other),
            }
        });
        stranger.flatten().unwrap_or(from)
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tls_tests;
