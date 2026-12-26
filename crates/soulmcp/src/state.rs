//! What all commands share.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::thread::JoinHandle;
use std::{fs, io};

use serde_json::Value;
use soulkit::command::Sender;
use soulkit::files::Problem;
use soulkit::message::{Message, Text};
use soulkit_server::sdk::{Player, info, scheduler, warn};
use soulkit_server::texts::Texts;
use soulmcp_core::Core;
use soulmcp_core::core::random;
use soulmcp_core::gate::{Call, Gate, Runner, now};
use soulmcp_core::hide::plain;
use soulmcp_core::jobs::Job;
use soulmcp_core::key::{Hash, hash, hex, whole};
use soulmcp_core::keys::write_private;
use soulmcp_core::register::{Function, LeftOut, Source, Why};
use soulmcp_core::told::{Done, Question, Stop};

use crate::commands::question::{self, CONFIRM};
use crate::connection::{Connection, beside};
use crate::foreign::Foreign;
use crate::foreign::pages::Live;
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
    /// Whether the functions of other plugins have changed and are not taken yet.
    is_offer_due: AtomicBool,
    /// Held by whoever takes them.
    offers: Mutex<()>,
    /// The threads of jobs.
    jobs: Mutex<Vec<JoinHandle<()>>>,
}

impl Runner for State {
    fn run(&self, call: Call<'_>) -> Result<Done, Stop> {
        #[cfg(feature = "invented")]
        if let Some(answer) = functions::invented::run(&call) {
            return answer;
        }
        let Some(plugin) = &call.function.plugin else {
            return functions::run(&call);
        };
        let foreign = self.foreign.get();
        let foreign = foreign.ok_or_else(|| Stop::refused("The plugin is gone."))?;
        foreign.run(plugin, &call)
    }

    fn check(&self, call: Call<'_>) -> Result<Option<Question>, Stop> {
        match call.function.plugin {
            Some(_) => Ok(None),
            None => functions::check(&call),
        }
    }

    fn beside(&self, job: &Job, person: Option<&str>) -> io::Result<()> {
        let own = self.own.get().and_then(Weak::upgrade);
        let own = own.ok_or_else(|| io::Error::other("SoulMCP is stopping"))?;
        let (job, person) = (job.clone(), person.map(str::to_owned));
        beside(&own, move |state| {
            let person = person.as_deref();
            state.gate.work(&state.core, state.as_ref(), &job, person);
        })
    }

    fn asked(&self, job: &Job) {
        let mut lines = question::asked(job);
        let key = self.core.key(&job.asked.id);
        let shows = self.gate.usage(&job.asked.id).shows_questions();
        if key.is_some_and(|key| key.asks_program) && shows == Some(false) {
            lines.push(Message::new("question.not-in-program").arg(job.asked.key.as_str()));
        }
        self.tell_people(&lines);
    }

    fn settled(&self, job: &Job, agrees: bool) {
        let said = if agrees {
            "question.agreed-in-program"
        } else {
            "question.declined-in-program"
        };
        let line = Message::new(said).arg(job.number);
        self.tell_people(&[line.arg(job.asked.key.as_str())]);
    }

    fn follows(&self) {
        functions::happening::follow(self);
        self.ask_news();
    }

    fn shown(&self, function: &Function, input: &Value) -> Option<Value> {
        functions::pages::shown(function, input)
    }

    fn log(&self, line: &str) {
        info!("{}", plain(line));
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
            is_offer_due: AtomicBool::new(false),
            offers: Mutex::default(),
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
        functions::voice::use_texts(Some(Arc::clone(&texts)));
        functions::pages::use_owners(Some(Arc::<Live>::default()));
        let _ = self.texts.set(texts);
        self.use_look();
    }

    /// The name of a key, or its id once it is gone.
    pub fn key_name(&self, id: &str) -> String {
        let key = self.core.key(id);
        key.map_or_else(|| id.to_owned(), |key| key.name.clone())
    }

    /// Writes down that an agent builds on behalf of a player from now on, or does not any more, and
    /// who has seen to that. Touches files.
    pub fn note_trust(&self, key: &str, begins: bool, player: &str, by: &str) {
        let what = if begins {
            format!("builds on behalf of {player} now")
        } else {
            format!("does not build on behalf of {player} any more")
        };
        let gate = &self.gate;
        gate.key_changed(&self.core, self, key, ("trust", &what), by);
    }

    /// Lets jobs run in a test.
    #[cfg(test)]
    pub fn with_jobs(self: &Arc<Self>) {
        let _ = self.own.set(Arc::downgrade(self));
    }

    /// The name in front of messages, and their colours, as the settings have them.
    pub fn use_look(&self) {
        if let Some(texts) = self.texts.get() {
            let settings = self.core.settings.get();
            texts.use_name(&settings.messages.prefix);
            texts.use_default_language(&settings.messages.default_language);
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
            functions::pages::use_owners(None);
        }
        self.connection.close(self);
        self.gate.tidy_events(&self.core, self);
        let jobs = std::mem::take(&mut *self.jobs.lock().unwrap_or_else(PoisonError::into_inner));
        for job in jobs {
            let _ = job.join();
        }
        functions::chat::follow(&self.core, true);
        functions::voice::use_texts(None);
        let _ = self.forget_new_key();
    }

    /// Asks other plugins for the events somebody follows.
    pub fn ask_news(&self) {
        let own = self.own.get().and_then(Weak::upgrade);
        if let (Some(own), Some(foreign)) = (own, self.foreign.get()) {
            foreign.ask_news(&own);
        }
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

    /// Takes the functions of all other plugins soon, for whoever is on a tick: with thousands of
    /// them it takes some milliseconds. Of several changes at once one is enough.
    pub fn plugins_changed(self: &Arc<Self>) {
        if self.is_offer_due.swap(true, Ordering::AcqRel) {
            return;
        }
        let own = Arc::clone(self);
        if scheduler::run_async(move || own.take_offers()).is_err() {
            self.take_offers();
        }
    }

    /// Takes what the other plugins offer now.
    pub fn take_offers(&self) {
        // One after the other, so that the last one has looked last.
        let _turn = self.offers.lock().unwrap_or_else(PoisonError::into_inner);
        self.is_offer_due.store(false, Ordering::Release);
        if let Some(foreign) = self.foreign.get() {
            self.offer(foreign.sources());
        }
    }

    /// Takes the functions of all other plugins, and tells the console what does not count.
    pub fn offer(&self, others: Vec<Source>) {
        #[cfg(feature = "invented")]
        let others: Vec<_> = others
            .into_iter()
            .chain(functions::invented::sources())
            .collect();
        let ours = std::iter::once(functions::source(&others));
        let left_out = self.core.offer(ours.chain(others).collect());
        let waiting = self.core.waiting_plugins();
        let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
        let before = std::mem::take(&mut *told);
        for LeftOut { name, why } in left_out {
            let why = match why {
                Why::Name => "its name is too long for agents, or has letters they cannot use",
                Why::Twice => "something else is called the same",
            };
            let line = format!("{name} is left out for agents: {why}");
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
        let url = self.connection.url_for(&settings.listen);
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
