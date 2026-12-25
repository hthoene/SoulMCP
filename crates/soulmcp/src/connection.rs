//! The port agents come through: open while a key counts and nobody has pulled the emergency stop.

use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use soulkit::message::{Message, Text};
use soulkit_server::sdk::server::resources;
use soulkit_server::sdk::{error, info, scheduler, warn};
use soulmcp_core::gate::{Visitor, Way, now};
use soulmcp_core::protocol::{Wrong, code};
use soulmcp_core::settings::Listen;
use soulmcp_core::usage::Connected;
use soulmcp_http::{Answer, Files, Head, Line, Options, Server, Service, Tls, TlsError};

use crate::functions;
use crate::state::State;

/// The emergency stop as a file, for when nobody can type commands. It outlives a restart.
const STOP: &str = "STOP";
const SECOND: Duration = Duration::from_secs(1);

/// The port, and what there is to say about it.
#[derive(Debug, Default)]
pub struct Connection {
    open: Mutex<Option<Open>>,
    problem: Mutex<Option<Text>>,
    /// Why the certificate in the files is not the one in use.
    old_pair: Mutex<Option<Text>>,
}

/// What the port was opened with; other settings need it to be opened anew.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    address: SocketAddr,
    connections: usize,
    strangers: usize,
    handshakes_a_second: u32,
    proxies: Vec<IpAddr>,
    tls: Option<Files>,
}

struct Open {
    place: Place,
    tls: Option<Arc<Tls>>,
    server: Arc<Server<Desk>>,
    watcher: Option<JoinHandle<()>>,
    is_over: Arc<AtomicBool>,
}

impl fmt::Debug for Open {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Open").field(&self.place).finish()
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn problem(key: &'static str, args: Vec<String>) -> Text {
    Text { key, args }
}

/// The files of the certificate and the key; what is no full path begins at our folder.
fn files(listen: &Listen, folder: &Path) -> Result<Option<Files>, Text> {
    let tls = &listen.tls;
    if !tls.is_wanted() {
        return Ok(None);
    }
    if tls.certificate.is_empty() || tls.key.is_empty() {
        return Err(problem("tls.half", Vec::new()));
    }
    Ok(Some(Files {
        certificate: folder.join(&tls.certificate),
        key: folder.join(&tls.key),
    }))
}

/// What is wrong with a certificate and its key.
fn broken(error: &TlsError) -> Text {
    let path = |path: &PathBuf| path.display().to_string();
    match error {
        TlsError::Unreadable(file, why) => {
            problem("tls.unreadable", vec![path(file), why.to_string()])
        }
        TlsError::NoCertificate(file) => problem("tls.no-certificate", vec![path(file)]),
        TlsError::BadCertificate(file) => problem("tls.bad-certificate", vec![path(file)]),
        TlsError::NoKey(file) => problem("tls.no-key", vec![path(file)]),
        TlsError::EncryptedKey(file) => problem("tls.encrypted-key", vec![path(file)]),
        TlsError::BadKey(file) => problem("tls.bad-key", vec![path(file)]),
        TlsError::Mismatch(key, certificate) => {
            problem("tls.mismatch", vec![path(key), path(certificate)])
        }
    }
}

/// Where to listen by the settings, or what is wrong with them. `folder` is ours.
fn place(listen: &Listen, folder: &Path) -> Result<Place, Text> {
    let wrong = |text: &String| problem("listen.no-address", vec![text.clone()]);
    let address = listen.address.trim_matches(['[', ']']).parse::<IpAddr>();
    let address = address.map_err(|_| wrong(&listen.address))?;
    let tls = files(listen, folder)?;
    if !address.to_canonical().is_loopback() && tls.is_none() && !listen.allow_plain {
        return Err(problem("listen.not-encrypted", vec![address.to_string()]));
    }
    let proxy = |text: &String| text.parse::<IpAddr>().map_err(|_| wrong(text));
    let proxies = listen.trusted_proxies.iter().map(proxy);
    Ok(Place {
        address: SocketAddr::new(address, listen.port),
        connections: listen.connections,
        strangers: listen.strangers,
        handshakes_a_second: listen.tls.handshakes_a_second,
        proxies: proxies.collect::<Result<_, _>>()?,
        tls,
    })
}

/// What agents have to connect to. With a certificate it is a name they trust, and as far as the
/// certificate does not say it, something that a person sees they have to fill in.
fn url(address: SocketAddr, tls: Option<&Tls>, is_encrypted: bool) -> String {
    const UNKNOWN: &str = "YOUR-SERVER";
    let port = address.port();
    if !is_encrypted {
        return format!("http://{address}/mcp");
    }
    let host = tls.and_then(|tls| tls.host(address.ip()));
    let host = host.map_or_else(|| UNKNOWN.to_owned(), |host| host.replacen('*', UNKNOWN, 1));
    if host.contains(':') {
        return format!("https://[{host}]:{port}/mcp");
    }
    format!("https://{host}:{port}/mcp")
}

impl Connection {
    /// What agents connect to; `None` while nothing listens.
    pub fn url(&self) -> Option<String> {
        locked(&self.open).as_ref().map(Open::url)
    }

    /// What an agent on this machine, or wherever the certificate is for, connects to by the
    /// settings, also while nothing listens.
    pub fn url_for(&self, listen: &Listen) -> String {
        let address = listen.address.trim_matches(['[', ']']);
        let address = address.parse().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
        if listen.tls.is_wanted() {
            let open = locked(&self.open);
            let tls = open.as_ref().and_then(|open| open.tls.as_deref());
            return url(SocketAddr::new(address, listen.port), tls, true);
        }
        let address = if address.is_unspecified() {
            Ipv4Addr::LOCALHOST.into()
        } else {
            address
        };
        url(SocketAddr::new(address, listen.port), None, false)
    }

    /// Why the certificate in the files is not the one in use.
    pub fn old_pair(&self) -> Option<Text> {
        locked(&self.old_pair).clone()
    }

    /// Takes note of a certificate that was changed while the port is open.
    fn renewed(&self, state: &State, looked: Result<(), TlsError>) {
        let refused = looked.err().map(|error| broken(&error));
        match &refused {
            None => info!("the new certificate is in use"),
            Some(why) => {
                let line = Message::new("tls.old-in-use").arg(why.clone());
                warn!("{}", state.plain(&line));
            }
        }
        *locked(&self.old_pair) = refused;
    }

    /// Why it does not listen although it should.
    pub fn problem(&self) -> Option<Text> {
        locked(&self.problem).clone()
    }

    /// Opens or closes the port, whatever fits now. Takes a moment, so beside the ticks, and never
    /// on a thread of the port.
    pub fn update(&self, state: &Arc<State>) {
        if !state.is_on_server() {
            return;
        }
        functions::chat::follow(&state.core, state.gate.is_over());
        let mut open = locked(&self.open);
        *locked(&self.problem) = None;
        let is_wanted = !state.gate.is_over() && state.core.has_active_key(now());
        let settings = state.core.settings.get();
        let place = is_wanted.then(|| place(&settings.listen, state.core.folder()));
        let place = match place {
            Some(Ok(place)) => Some(place),
            Some(Err(what)) => {
                self.complain(state, what);
                None
            }
            None => None,
        };
        if open.as_ref().map(|open| &open.place) == place.as_ref() {
            return;
        }
        let was_open = open.is_some();
        let mut tls = None;
        if let Some(old) = open.take() {
            tls.clone_from(&old.tls);
            old.close(state);
        }
        let Some(place) = place else {
            *locked(&self.old_pair) = None;
            if was_open {
                info!("agents can no longer connect: the port is closed");
            }
            return;
        };
        let address = place.address;
        // The pair in use may be better than what is in its files by now.
        let mut tls = tls.filter(|tls| Some(tls.files()) == place.tls.as_ref());
        if tls.is_none() {
            *locked(&self.old_pair) = None;
            let opened = place.tls.clone().map(Tls::open).transpose();
            match opened {
                Ok(opened) => tls = opened.map(Arc::new),
                Err(error) => return self.complain(state, broken(&error)),
            }
        }
        state.gate.catch_up(&state.core, state.as_ref());
        match Open::start(place, tls, state) {
            Ok(new) => {
                // The server measures its memory and processor from the first question on, so that
                // no agent has to wait for the figures. What it says now does not matter.
                let _ = resources();
                info!("agents with a key can connect at {}", new.url());
                *open = Some(new);
            }
            Err(error) => {
                let args = vec![address.to_string(), error.to_string()];
                self.complain(state, problem("listen.failed", args));
            }
        }
    }

    fn complain(&self, state: &State, what: Text) {
        warn!("{}", state.plain(&what.clone().into()));
        *locked(&self.problem) = Some(what);
    }

    /// Closes the port and waits until nothing of it is left.
    pub fn close(&self, state: &State) {
        if let Some(open) = locked(&self.open).take() {
            open.close(state);
        }
    }
}

impl Open {
    fn start(place: Place, tls: Option<Arc<Tls>>, state: &Arc<State>) -> io::Result<Self> {
        let desk = Desk {
            state: Arc::clone(state),
            tls: tls.clone(),
        };
        let mut options = Options::new(place.address, place.connections, place.proxies.clone());
        options.strangers = place.strangers;
        options.handshakes_a_second = place.handshakes_a_second;
        options.tls.clone_from(&tls);
        let server = Arc::new(Server::start(options, Arc::new(desk))?);
        let is_over = Arc::new(AtomicBool::new(false));
        let (own, over, watched) = (Arc::clone(state), Arc::clone(&is_over), Arc::clone(&server));
        let watcher = thread::Builder::new()
            .name("soulmcp-watch".to_owned())
            .stack_size(256 * 1024);
        let pair = tls.clone();
        let watcher = watcher.spawn(move || watch(&own, &watched, pair.as_deref(), &over))?;
        Ok(Self {
            place,
            tls,
            server,
            watcher: Some(watcher),
            is_over,
        })
    }

    fn url(&self) -> String {
        let tls = self.tls.as_deref();
        url(self.server.address(), tls, tls.is_some())
    }

    fn close(mut self, state: &State) {
        self.is_over.store(true, Ordering::Release);
        if let Some(watcher) = self.watcher.take() {
            watcher.thread().unpark();
            let _ = watcher.join();
        }
        // The last one who holds it closes the port and waits for all threads.
        drop(self.server);
        // Programs that show a question are cut off by now.
        state.gate.settle(&state.core);
    }
}

/// Looks once a second after what comes by itself: the file for the emergency stop, keys whose time
/// is over, questions nobody answers, a new certificate.
fn watch(state: &Arc<State>, server: &Server<Desk>, tls: Option<&Tls>, is_over: &AtomicBool) {
    let mut is_told = false;
    while !is_over.load(Ordering::Acquire) {
        thread::park_timeout(SECOND);
        server.connections();
        if let Some(looked) = tls.and_then(Tls::look) {
            state.connection.renewed(state, looked);
        }
        state.gate.tidy(&state.core, state.as_ref());
        functions::chat::follow(&state.core, state.gate.is_over());
        functions::happening::look(state);
        state.ask_news();
        let settings = state.core.settings.get();
        if state.gate.undos.is_due(now(), &settings.undo) {
            let own = Arc::clone(state);
            // The next second tries it again.
            let _ = scheduler::run_async(move || own.tidy_undos());
        }
        let is_stopped = stop_file(state).exists();
        if is_stopped {
            // Counts at once, whatever the server is doing.
            state.gate.set_over(&state.core, true);
        }
        if is_told || !is_stopped && state.core.has_active_key(now()) {
            continue;
        }
        // The port is closed by another thread, since it waits for this one.
        let own = Arc::clone(state);
        is_told = scheduler::run_async(move || own.connection.update(&own)).is_ok();
    }
    // The last key may be gone, and nobody looks after this from now on.
    state.gate.tidy_events(&state.core, state.as_ref());
}

fn stop_file(state: &State) -> PathBuf {
    state.core.folder().join(STOP)
}

/// Whether the emergency stop was pulled, before this start too.
pub fn is_stopped(state: &State) -> bool {
    stop_file(state).exists()
}

/// Keeps the emergency stop for the next start, or takes it back. Touches files.
pub fn keep_stop(state: &State, is_stopped: bool) -> io::Result<()> {
    let file = stop_file(state);
    if is_stopped {
        let why = "While this file is here, no agent can do anything. /soulmcp start deletes it.\n";
        return std::fs::write(file, why);
    }
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// What stands behind the port.
#[derive(Debug)]
struct Desk {
    state: Arc<State>,
    tls: Option<Arc<Tls>>,
}

/// The way back while the thread of the connection is there.
struct LineWay<'a>(&'a mut Line, &'a Arc<Connected>);

impl Way for LineWay<'_> {
    fn send(&mut self, message: &serde_json::Value) -> io::Result<()> {
        self.0.event(message.to_string().as_bytes())
    }

    fn keep_alive(&mut self) -> io::Result<()> {
        self.0.keep_alive()
    }

    fn is_gone(&self) -> bool {
        self.0.is_gone()
    }

    fn keep(&mut self) -> Option<Box<dyn Way + Send>> {
        Some(Box::new(KeptWay {
            line: self.0.keep(),
            _connected: Arc::clone(self.1),
        }))
    }

    fn end(&mut self) {
        self.0.end();
    }
}

/// The same without a thread. It still counts as a connection of its key.
struct KeptWay {
    line: Line,
    _connected: Arc<Connected>,
}

impl Way for KeptWay {
    fn send(&mut self, message: &serde_json::Value) -> io::Result<()> {
        self.line.event(message.to_string().as_bytes())
    }

    fn keep_alive(&mut self) -> io::Result<()> {
        self.line.keep_alive()
    }

    fn is_gone(&self) -> bool {
        self.line.is_gone()
    }

    fn keep(&mut self) -> Option<Box<dyn Way + Send>> {
        None
    }

    fn end(&mut self) {
        self.line.end();
    }
}

/// An answer that says why somebody is not let in.
fn refused(status: u16, why: impl Into<String>) -> Answer {
    let wrong = Wrong::new(status, code::REQUEST, why);
    Answer::json(status, wrong.message().to_string().into_bytes())
}

impl Service for Desk {
    type Pass = (Visitor, Arc<Connected>);

    fn admit(&self, head: &Head, from: IpAddr) -> Result<Self::Pass, Answer> {
        let State { core, gate, .. } = &*self.state;
        let is_certified = |name: &str| self.tls.as_ref().is_some_and(|tls| tls.is_for(name));
        let header = |name: &str| head.get(name);
        let admitted = gate.admit(core, header, head.bearer(), from, is_certified);
        let visitor = admitted.map_err(|closed| {
            let message = closed.why.map(|why| refused(closed.status, why));
            Answer {
                again_after: closed.again_after,
                ..message.unwrap_or_else(|| Answer::empty(closed.status))
            }
        })?;
        match (head.path.as_str(), head.method.as_str()) {
            ("/mcp", "POST") => {}
            ("/mcp", _) => return Err(Answer::empty(405)),
            _ => return Err(Answer::empty(404)),
        }
        let own = core.key(&visitor.id).map(|key| key.limits());
        let usage = gate.usage(&visitor.id);
        let connected = usage.connect(own.unwrap_or_default(), &core.settings.get());
        let connected = connected.map_err(|most| {
            let why = format!("This key has {most} connections already, and may not have more.");
            refused(429, why)
        })?;
        Ok((visitor, Arc::new(connected)))
    }

    fn answer(
        &self,
        (visitor, connected): &Self::Pass,
        head: &Head,
        body: &[u8],
        line: &mut Line,
    ) -> Option<Answer> {
        let state = &*self.state;
        let head = |name: &str| head.get(name);
        let way = &mut LineWay(line, connected);
        let answer = state
            .gate
            .answer(&state.core, state, visitor, head, body, way);
        let answer = answer?;
        let body = answer
            .message
            .map(|message| message.to_string().into_bytes());
        Some(Answer {
            session: answer.session,
            ..Answer::json(answer.status, body.unwrap_or_default())
        })
    }
}

/// A thread of our own for what takes long, or what a person has agreed to.
pub fn beside(
    state: &Arc<State>,
    run: impl FnOnce(&Arc<State>) + Send + 'static,
) -> io::Result<()> {
    let own = Arc::clone(state);
    let thread = thread::Builder::new().name("soulmcp-job".to_owned());
    let thread = thread.spawn(move || run(&own));
    state.jobs_run(thread.inspect_err(|error| error!("no thread for a job: {error}"))?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use soulmcp_core::settings::Encryption;

    use super::*;

    fn placed(address: &str, allow_plain: bool, tls: (&str, &str)) -> Result<Place, &'static str> {
        let listen = Listen {
            address: address.to_owned(),
            allow_plain,
            tls: Encryption {
                certificate: tls.0.to_owned(),
                key: tls.1.to_owned(),
                ..Encryption::default()
            },
            ..Listen::default()
        };
        place(&listen, Path::new("/ours")).map_err(|text| text.key)
    }

    #[test]
    fn what_other_machines_reach_is_encrypted_or_allowed_not_to_be() {
        let pair = ("cert.pem", "/keys/key.pem");
        for here in ["127.0.0.1", "::1", "[::1]"] {
            assert!(placed(here, false, ("", "")).is_ok(), "{here}");
        }
        for away in ["0.0.0.0", "::", "10.0.0.5", "::ffff:10.0.0.5"] {
            let refused = placed(away, false, ("", ""));
            assert_eq!(refused, Err("listen.not-encrypted"), "{away}");
            assert!(placed(away, true, ("", "")).is_ok(), "{away}");
            assert!(placed(away, false, pair).is_ok(), "{away}");
        }
        let files = placed("0.0.0.0", false, pair).unwrap().tls.unwrap();
        assert_eq!(files.certificate, Path::new("/ours/cert.pem"));
        assert_eq!(files.key, Path::new("/keys/key.pem"));
        // Whoever wanted it encrypted does not get it plain.
        for half in [("cert.pem", ""), ("", "key.pem")] {
            assert_eq!(placed("127.0.0.1", true, half), Err("tls.half"));
        }
    }

    #[test]
    fn agents_get_an_address_that_works() {
        let listen = |address: &str, certificate: &str| {
            let tls = Encryption {
                certificate: certificate.to_owned(),
                ..Encryption::default()
            };
            let listen = Listen {
                address: address.to_owned(),
                tls,
                ..Listen::default()
            };
            Connection::default().url_for(&listen)
        };
        assert_eq!(listen("0.0.0.0", ""), "http://127.0.0.1:25590/mcp");
        assert_eq!(listen("[::1]", ""), "http://[::1]:25590/mcp");
        assert_eq!(listen("0.0.0.0", "a"), "https://YOUR-SERVER:25590/mcp");
    }
}
