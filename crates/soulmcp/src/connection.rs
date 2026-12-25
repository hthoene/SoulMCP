//! The port agents come through: open while a key counts and nobody has pulled the emergency stop.

use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use soulkit::message::Text;
use soulkit_server::sdk::server::resources;
use soulkit_server::sdk::{error, info, scheduler, warn};
use soulmcp_core::gate::{Visitor, Way, now};
use soulmcp_core::protocol::{Wrong, code};
use soulmcp_core::settings::Listen;
use soulmcp_http::{Answer, Head, Line, Options, Server, Service};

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
}

/// What the port was opened with; other settings need it to be opened anew.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    address: SocketAddr,
    connections: usize,
    proxies: Vec<IpAddr>,
}

struct Open {
    place: Place,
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

/// Where to listen by the settings, or what is wrong with them.
fn place(listen: &Listen) -> Result<Place, Text> {
    let wrong = |text: &String| problem("listen.no-address", vec![text.clone()]);
    let address = listen.address.trim_matches(['[', ']']).parse::<IpAddr>();
    let address = address.map_err(|_| wrong(&listen.address))?;
    if !address.to_canonical().is_loopback() && !listen.allow_plain {
        return Err(problem("listen.not-encrypted", vec![address.to_string()]));
    }
    let proxy = |text: &String| text.parse::<IpAddr>().map_err(|_| wrong(text));
    let proxies = listen.trusted_proxies.iter().map(proxy);
    Ok(Place {
        address: SocketAddr::new(address, listen.port),
        connections: listen.connections,
        proxies: proxies.collect::<Result<_, _>>()?,
    })
}

impl Connection {
    /// Where it listens; `None` while it does not.
    pub fn address(&self) -> Option<SocketAddr> {
        locked(&self.open)
            .as_ref()
            .map(|open| open.server.address())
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
        let place = is_wanted.then(|| place(&settings.listen));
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
        if let Some(old) = open.take() {
            old.close();
        }
        let Some(place) = place else {
            if was_open {
                info!("agents can no longer connect: the port is closed");
            }
            return;
        };
        let address = place.address;
        state.gate.catch_up(&state.core, state.as_ref());
        match Open::start(place, state) {
            Ok(new) => {
                // The server measures its memory and processor from the first question on, so that
                // no agent has to wait for the figures. What it says now does not matter.
                let _ = resources();
                info!(
                    "agents with a key can connect at http://{}/mcp",
                    new.server.address()
                );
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
    pub fn close(&self) {
        if let Some(open) = locked(&self.open).take() {
            open.close();
        }
    }
}

impl Open {
    fn start(place: Place, state: &Arc<State>) -> io::Result<Self> {
        let desk = Desk(Arc::clone(state));
        let options = Options::new(place.address, place.connections, place.proxies.clone());
        let server = Arc::new(Server::start(options, Arc::new(desk))?);
        let is_over = Arc::new(AtomicBool::new(false));
        let (own, over, watched) = (Arc::clone(state), Arc::clone(&is_over), Arc::clone(&server));
        let watcher = thread::Builder::new()
            .name("soulmcp-watch".to_owned())
            .stack_size(128 * 1024);
        let watcher = watcher.spawn(move || watch(&own, &watched, &over))?;
        Ok(Self {
            place,
            server,
            watcher: Some(watcher),
            is_over,
        })
    }

    fn close(mut self) {
        self.is_over.store(true, Ordering::Release);
        if let Some(watcher) = self.watcher.take() {
            watcher.thread().unpark();
            let _ = watcher.join();
        }
        // The last one who holds it closes the port and waits for all threads.
        drop(self.server);
    }
}

/// Looks once a second after what comes by itself: the file for the emergency stop, keys whose time
/// is over, questions nobody answers.
fn watch(state: &Arc<State>, server: &Server<Desk>, is_over: &AtomicBool) {
    let mut is_told = false;
    while !is_over.load(Ordering::Acquire) {
        thread::park_timeout(SECOND);
        server.connections();
        state.gate.tidy(&state.core, state.as_ref());
        functions::chat::follow(&state.core, state.gate.is_over());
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
struct Desk(Arc<State>);

struct LineWay<'a, 'l>(&'a mut Line<'l>);

impl Way for LineWay<'_, '_> {
    fn send(&mut self, message: &serde_json::Value) -> io::Result<()> {
        self.0.event(message.to_string().as_bytes())
    }

    fn keep_alive(&mut self) -> io::Result<()> {
        self.0.keep_alive()
    }

    fn is_gone(&self) -> bool {
        self.0.is_gone()
    }
}

impl Service for Desk {
    type Pass = Visitor;

    fn admit(&self, head: &Head, from: IpAddr) -> Result<Visitor, Answer> {
        let State { core, gate, .. } = &*self.0;
        let admitted = gate.admit(core, |name| head.get(name), head.bearer(), from);
        let visitor = admitted.map_err(|closed| {
            let message = closed
                .why
                .map(|why| Wrong::new(closed.status, code::REQUEST, why));
            let body = message.map(|wrong| wrong.message().to_string().into_bytes());
            Answer {
                status: closed.status,
                body: body.unwrap_or_default(),
                again_after: closed.again_after,
            }
        })?;
        match (head.path.as_str(), head.method.as_str()) {
            ("/mcp", "POST") => Ok(visitor),
            ("/mcp", _) => Err(Answer::empty(405)),
            _ => Err(Answer::empty(404)),
        }
    }

    fn answer(
        &self,
        visitor: Visitor,
        head: &Head,
        body: &[u8],
        line: &mut Line<'_>,
    ) -> Option<Answer> {
        let state = &*self.0;
        let head = |name: &str| head.get(name);
        let way = &mut LineWay(line);
        let answer = state
            .gate
            .answer(&state.core, state, &visitor, head, body, way);
        let (status, message) = answer?;
        let body = message.map(|message| message.to_string().into_bytes());
        Some(Answer::json(status, body.unwrap_or_default()))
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
