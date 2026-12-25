//! What all commands share.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::thread::JoinHandle;
use std::{fs, io};

use soulkit::command::Sender;
use soulkit::files::Problem;
use soulkit::message::{Message, Text};
use soulkit_api::Fault;
use soulkit_api::tools::{Answer, By, json};
use soulkit_server::sdk::{Player, info, warn};
use soulkit_server::texts::Texts;
use soulmcp_core::Core;
use soulmcp_core::core::random;
use soulmcp_core::gate::{Call, Gate, Runner, now};
use soulmcp_core::jobs::Job;
use soulmcp_core::key::{Hash, hash, hex, whole};
use soulmcp_core::keys::write_private;
use soulmcp_core::register::{LeftOut, Source, Why};
use soulmcp_core::told::{Done, Stop};

use crate::commands::question::{self, CONFIRM};
use crate::connection::{Connection, beside};
use crate::foreign::Foreign;
use crate::functions;

/// Where the console finds a new key: what it is told also stands in the log.
const NEW_KEY: &str = "new-key.txt";

/// What all commands share.
#[derive(Debug)]
pub struct State {
    /// What decides.
    pub core: Core,
    /// What the console was told of the functions of other plugins.
    told: Mutex<BTreeSet<String>>,
    /// What every request goes through.
    pub gate: Gate,
    /// The port.
    pub connection: Connection,
    foreign: OnceLock<Foreign>,
    texts: OnceLock<Arc<Texts>>,
    /// This state itself, for the threads of jobs.
    own: OnceLock<Weak<Self>>,
    /// The threads of jobs.
    jobs: Mutex<Vec<JoinHandle<()>>>,
}

impl Runner for State {
    fn run(&self, call: Call<'_>) -> Result<Done, Stop> {
        let Some(plugin) = &call.function.plugin else {
            return functions::run(&call);
        };
        let foreign = self.foreign.get();
        let foreign = foreign.ok_or_else(|| Stop::refused("The plugin is gone."))?;
        let by = By {
            agent: Some(call.view.key.name.clone()),
            confirmed: call.is_confirmed,
            preview: call.is_preview,
        };
        let answer = foreign.call(plugin, &call.function.tool.name, call.input, by);
        match answer {
            Ok(Answer::Done(data)) => Ok(json::from_data(data).into()),
            Ok(Answer::Ask(text)) => Err(Stop::Ask(text)),
            Err(fault) if fault.is_unclear() => Err(Stop::Unclear(fault.to_string())),
            Err(fault @ (Fault::Refused(_) | Fault::Missing(_))) => {
                Err(Stop::Refused(fault.to_string()))
            }
            Err(fault) => Err(Stop::Failed(fault.to_string())),
        }
    }

    fn check(&self, call: Call<'_>) -> Result<Option<String>, Stop> {
        match call.function.plugin {
            Some(_) => Ok(None),
            None => functions::check(&call),
        }
    }

    fn beside(&self, job: &Job) -> io::Result<()> {
        let own = self.own.get().and_then(Weak::upgrade);
        let own = own.ok_or_else(|| io::Error::other("SoulMCP is stopping"))?;
        let job = job.clone();
        beside(&own, move |state| {
            state.gate.work(&state.core, state.as_ref(), &job, None);
        })
    }

    fn asked(&self, job: &Job) {
        self.tell_people(&question::asked(job));
    }

    fn log(&self, line: &str) {
        info!("{line}");
    }
}

/// The program of an agent, as far as it wants its key in a form of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    /// Claude Code.
    Claude,
    /// Codex.
    Codex,
    /// Any other.
    Other,
}

impl State {
    /// Reads everything from the plugin's folder. Touches files.
    pub fn open(folder: &Path) -> (Self, Vec<Problem>) {
        let (core, mut problems) = Core::open(folder);
        let told = Mutex::default();
        let state = Self {
            gate: Gate::new(core.folder(), env!("CARGO_PKG_VERSION")),
            core,
            told,
            connection: Connection::default(),
            foreign: OnceLock::new(),
            texts: OnceLock::new(),
            own: OnceLock::new(),
            jobs: Mutex::default(),
        };
        problems.extend(state.gate.undos.problems());
        // A key that could not be deleted when its time was over.
        let _ = state.forget_new_key();
        state.offer(Vec::new());
        (state, problems)
    }

    /// Takes what only a server has: the functions of other plugins, and the texts for people.
    pub fn connect(self: &Arc<Self>, foreign: Foreign, texts: Arc<Texts>) {
        let _ = self.own.set(Arc::downgrade(self));
        let _ = self.foreign.set(foreign);
        let _ = self.texts.set(texts);
        self.use_look();
    }

    /// The name in front of messages, and their colours, as the settings have them.
    pub fn use_look(&self) {
        if let Some(texts) = self.texts.get() {
            let settings = self.core.settings.get();
            texts.use_name(&settings.messages.prefix);
            texts.use_palette(settings.colors.palette());
        }
    }

    /// Whether there is a server around, and not a test.
    pub fn is_on_server(&self) -> bool {
        self.texts.get().is_some()
    }

    /// Ends everything, and waits until no thread of ours is left.
    pub fn close(&self) {
        self.gate.set_over(&self.core, true);
        if let Some(foreign) = self.foreign.get() {
            foreign.close();
        }
        self.connection.close();
        let jobs = std::mem::take(&mut *self.jobs.lock().unwrap_or_else(PoisonError::into_inner));
        for job in jobs {
            let _ = job.join();
        }
        let _ = self.forget_new_key();
    }

    /// Keeps a thread of a job until it has ended.
    pub fn jobs_run(&self, thread: JoinHandle<()>) {
        let mut jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        jobs.retain(|job| !job.is_finished());
        jobs.push(thread);
    }

    /// A message as the console shows it.
    pub fn plain(&self, message: &Message) -> String {
        let texts = self.texts.get();
        texts.map_or_else(String::new, |texts| texts.plain(message))
    }

    /// Deletes for good what is kept for undo no longer. Can take seconds, so beside everything.
    pub fn tidy_undos(&self) {
        let settings = self.core.settings.get();
        self.gate.undos.tidy(now(), &settings.undo);
    }

    /// Tells somebody how something has ended that has taken longer.
    pub fn tell(&self, whom: Sender, lines: Vec<Message>) {
        if let Some(texts) = self.texts.get() {
            texts.send(whom, lines);
        }
    }

    /// Tells everybody who may answer questions, and the console.
    fn tell_people(&self, lines: &[Message]) {
        let Some(texts) = self.texts.get() else {
            return;
        };
        texts.send(Sender::Console, lines.to_vec());
        for player in Player::online().unwrap_or_default() {
            if player.has_permission(CONFIRM).unwrap_or(false) {
                let player = Sender::Player(player.uuid().to_u128());
                texts.send(player, lines.to_vec());
            }
        }
    }

    /// Takes the functions of all other plugins, and tells the console what does not count.
    pub fn offer(&self, others: Vec<Source>) {
        let ours = std::iter::once(functions::source(&others));
        let left_out = self.core.offer(ours.chain(others).collect());
        let waiting = self.core.waiting_plugins();
        let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
        let before = std::mem::take(&mut *told);
        for LeftOut { name, why } in left_out {
            let why = match why {
                Why::Name => "its name is too long for agents, or has letters they cannot use",
                Why::Twice => "another function is called the same",
            };
            let line = format!("the function {name} is left out: {why}");
            if !before.contains(&line) {
                warn!("{line}");
            }
            told.insert(line);
        }
        for plugin in waiting {
            let line = format!(
                "{plugin} offers functions for agents. They count after /soulmcp allow-plugin {plugin}"
            );
            if !before.contains(&line) {
                info!("{line}");
            }
            told.insert(line);
        }
    }

    fn new_key(&self) -> PathBuf {
        self.core.folder().join(NEW_KEY)
    }

    /// Puts what belongs to a new key where only the user of the server can read it.
    pub fn write_new_key(&self, text: &str) -> io::Result<()> {
        write_private(&self.new_key(), text.as_bytes())
    }

    /// Deletes that file.
    pub fn forget_new_key(&self) -> io::Result<()> {
        fs::remove_file(self.new_key())
    }

    /// What the program of an agent wants to have, with a whole key.
    pub fn line(&self, client: Client, whole: &str) -> String {
        let settings = self.core.settings.get();
        let listen = &settings.listen;
        let address = match listen.address.as_str() {
            "0.0.0.0" | "::" => "127.0.0.1",
            address => address,
        };
        let host = if address.contains(':') {
            format!("[{address}]")
        } else {
            address.to_owned()
        };
        let url = format!("http://{host}:{}/mcp", listen.port);
        match client {
            Client::Claude => format!(
                "claude mcp add --transport http soulmcp {url} --header \"Authorization: Bearer {whole}\""
            ),
            Client::Codex => format!(
                "[mcp_servers.soulmcp]\nurl = \"{url}\"\nhttp_headers = {{ \"Authorization\" = \"Bearer {whole}\" }}"
            ),
            Client::Other => format!("{url}\nAuthorization: Bearer {whole}"),
        }
    }
}

/// A new secret with its hash.
pub fn new_secret() -> Result<(String, Hash), Text> {
    let secret = hex(&random::<32>()?);
    let hash = hash(&secret);
    Ok((secret, hash))
}

/// The whole key for the agent.
pub fn whole_key(id: &str, secret: &str) -> String {
    whole(id, secret)
}
