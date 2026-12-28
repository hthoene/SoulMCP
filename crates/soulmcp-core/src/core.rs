//! Settings, keys and functions together, and what a change of them reaches.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use soulkit::config::Current;
use soulkit::files::Problem;
use soulkit::message::{Message, Text};

use crate::area::Area;
use crate::key::{self, Confirm, Held, Key, Listing, OwnLimits};
use crate::keys::{Keys, MOST_KEYS};
use crate::level::{FULL, Levels};
use crate::lock::Lock;
use crate::node::{Entry, FUNCTION, PAGE, PRIVATE, Rules};
use crate::register::{LeftOut, Register, Source};
use crate::rights::{Answer, Rights};
use crate::settings::{Functions, NewPlugins, Settings};
use crate::view::View;

/// Letters a name of a key may have.
const MOST_LETTERS: usize = 32;
/// Letters of an id. They only tell keys apart.
const ID_LETTERS: usize = 8;

/// Somebody who changes keys.
#[derive(Clone, Copy)]
pub enum By<'a> {
    /// Somebody who types on the console, which may give everything.
    Console,
    /// The console without anybody who types there, such as RCON or a scheduled task: as the console,
    /// but what only the console may do it may not.
    Remote,
    /// A player, who gives only what they may do themself.
    Player {
        /// Their UUID.
        id: &'a str,
        /// Whether they have a right.
        may: &'a dyn Fn(&str) -> bool,
    },
}

impl fmt::Debug for By<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Console => f.write_str("Console"),
            Self::Remote => f.write_str("Remote"),
            Self::Player { id, .. } => f.debug_tuple("Player").field(id).finish(),
        }
    }
}

/// A change of a key, or of what it may do.
#[derive(Clone, Debug)]
pub enum Change {
    /// Lets it rest.
    Pause,
    /// Lets it go on.
    Resume,
    /// Allows or denies something.
    Right(Entry),
    /// Forgets what is said about these rights beside the level.
    Reset(Entry),
    /// Another level.
    Level(String),
    /// What it asks a person for.
    Confirm(Confirm),
    /// Whether whoever sits at the program of the agent is asked, too. Only the console switches it
    /// on.
    AskProgram(bool),
    /// How the agent sees its functions.
    Listing(Listing),
    /// Other limits.
    Limits(OwnLimits),
    /// The only place it may build in, or none.
    Area(Option<Area>),
    /// Lifts locks. Only the console can.
    Lift(Vec<Lock>),
    /// Puts locks back in force, whatever has opened them.
    PutBack(Vec<Lock>),
    /// Another secret, with the hash; the one before counts until the time, if there is one.
    Secret(key::Hash, Option<u64>),
}

/// What follows from settings and plugins, for all keys.
#[derive(Debug, Default)]
struct Decided {
    levels: Levels,
    /// The functions no key has.
    off: Rules,
    register: Arc<Register>,
    /// Whether any command may be run with the right for it.
    is_free: bool,
    is_plain: bool,
}

/// All that decides.
#[derive(Debug)]
pub struct Core {
    folder: PathBuf,
    /// The settings.
    pub settings: Current<Settings>,
    keys: Mutex<Keys>,
    decided: RwLock<Arc<Decided>>,
    sources: Mutex<Vec<Source>>,
    /// Goes up with each change. A view of another number does not count any more.
    changes: AtomicU64,
    /// Rings with each of them.
    bell: (Mutex<()>, Condvar),
    views: Mutex<BTreeMap<String, (u64, Arc<View>)>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the functions of a plugin count; `None` if they wait for somebody to say so.
pub(crate) fn counts(functions: &Functions, plugin: &str) -> Option<bool> {
    let decided = functions.plugins.get(plugin).copied();
    decided.or_else(|| (functions.new == NewPlugins::Count).then_some(true))
}

/// Whether [`Functions::off`] closes all functions of a plugin, and with them the plugin.
pub(crate) fn is_off(functions: &Functions, plugin: &str) -> bool {
    let all = format!("{plugin}.");
    functions.off.iter().any(|off| {
        let off = off.strip_prefix(FUNCTION).unwrap_or(off);
        let start = off.strip_suffix('*');
        start.is_some_and(|start| all.starts_with(start))
    })
}

fn text(key: &'static str, arg: impl Into<String>) -> Text {
    let args = vec![arg.into()];
    Text { key, args }
}

impl Core {
    /// Reads settings and keys from the folder of the plugin. Touches files.
    pub fn open(folder: &Path) -> (Self, Vec<Problem>) {
        let (settings, mut problems) = Current::open(folder.join("config.toml"));
        let (keys, wrong) = Keys::read(folder);
        problems.extend(wrong);
        let core = Self {
            folder: folder.to_owned(),
            settings,
            keys: Mutex::new(keys),
            decided: RwLock::default(),
            sources: Mutex::default(),
            changes: AtomicU64::new(0),
            bell: Default::default(),
            views: Mutex::default(),
        };
        problems.extend(core.decide().0);
        (core, problems)
    }

    /// The folder of the plugin.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Reads settings and keys again. Wrong settings leave the old ones in force, and a key with
    /// a mistake does not count. Touches files.
    pub fn reload(&self) -> Vec<Problem> {
        let mut problems = self.settings.reload();
        let (keys, wrong) = Keys::read(&self.folder);
        *locked(&self.keys) = keys;
        problems.extend(wrong);
        problems.extend(self.decide().0);
        problems
    }

    /// Replaces the functions there are, ours first, and answers those that are left out.
    pub fn offer(&self, sources: Vec<Source>) -> Vec<LeftOut> {
        *locked(&self.sources) = sources;
        self.decide().1
    }

    /// The plugins that offer functions, whether they count or not.
    pub fn plugins(&self) -> Vec<String> {
        let sources = locked(&self.sources);
        sources
            .iter()
            .filter_map(|source| source.plugin.clone())
            .collect()
    }

    /// The plugins whose functions wait until somebody allows them.
    pub fn waiting_plugins(&self) -> Vec<String> {
        let settings = self.settings.get();
        let mut plugins = self.plugins();
        plugins.retain(|plugin| counts(&settings.functions, plugin).is_none());
        plugins
    }

    /// Lets the functions of a plugin count or not, in the settings and at once. Touches files.
    pub fn allow_plugin(&self, plugin: &str, is_allowed: bool) -> Vec<Problem> {
        let mut problems = self.settings.change(|settings| {
            let plugins = &mut settings.functions.plugins;
            plugins.insert(plugin.to_owned(), is_allowed);
        });
        problems.extend(self.decide().0);
        problems
    }

    /// Works out what follows from the settings and the functions.
    fn decide(&self) -> (Vec<Problem>, Vec<LeftOut>) {
        let settings = self.settings.get();
        let (levels, wrong) = Levels::new(&settings.levels);
        let mut problems: Vec<_> = wrong
            .into_iter()
            .map(|(name, what)| wrong_setting(format!("levels.{name}"), what))
            .collect();
        let mut off = Vec::new();
        for text in &settings.functions.off {
            match Entry::parse(text) {
                Ok(entry) if entry.allows() => off.push(entry),
                Ok(_) => problems.push(wrong_setting(
                    "functions.off".to_owned(),
                    self::text("right.wrong", text),
                )),
                Err(what) => problems.push(wrong_setting("functions.off".to_owned(), what)),
            }
        }
        // Held to the end, so that of two calls the later sources count.
        let sources = locked(&self.sources);
        let functions = &settings.functions;
        let counts = |source: &&Source| {
            let plugin = source.plugin.as_deref();
            plugin.is_none_or(|plugin| counts(functions, plugin) == Some(true))
        };
        let counting = sources.iter().filter(counts).cloned();
        let (register, left_out) = Register::build(counting, &functions.class);
        let decided = Arc::new(Decided {
            levels,
            off: Rules::new(off),
            register: Arc::new(register),
            is_free: settings.commands.free,
            is_plain: settings.functions.interfaces,
        });
        *self.decided.write().unwrap_or_else(PoisonError::into_inner) = decided;
        drop(sources);
        self.changed();
        (problems, left_out)
    }

    fn decided(&self) -> Arc<Decided> {
        Arc::clone(&self.decided.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// From now on no view made before counts, and whoever waits for a change looks again.
    pub(crate) fn changed(&self) {
        self.changes.fetch_add(1, Ordering::AcqRel);
        // Held for a moment, so that nobody is just between looking and waiting.
        drop(locked(&self.bell.0));
        self.bell.1.notify_all();
    }

    /// A number that goes up with each change of keys, settings or functions.
    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Acquire)
    }

    /// Waits until the number is another one than `seen`, but not longer than `time`.
    pub fn wait_change(&self, seen: u64, time: Duration) {
        let quiet = self.bell.0.lock().unwrap_or_else(PoisonError::into_inner);
        if self.changes() == seen {
            drop(self.bell.1.wait_timeout(quiet, time));
        }
    }

    /// A key.
    pub fn key(&self, id: &str) -> Option<Arc<Key>> {
        locked(&self.keys).get(id).cloned()
    }

    /// Whether there is a key that counts now.
    pub fn has_active_key(&self, now: u64) -> bool {
        let keys = locked(&self.keys);
        keys.iter()
            .any(|(_, key)| !key.is_paused && !key.has_ended(now))
    }

    /// What each key sees that counts now.
    pub fn active_views(&self, now: u64) -> Vec<Arc<View>> {
        let keys = locked(&self.keys);
        let active = keys
            .iter()
            .filter(|(_, key)| !key.is_paused && !key.has_ended(now));
        let ids: Vec<_> = active.map(|(id, _)| id.to_owned()).collect();
        drop(keys);
        ids.iter().filter_map(|id| self.view(id)).collect()
    }

    /// All functions.
    pub fn register(&self) -> Arc<Register> {
        Arc::clone(&self.decided().register)
    }

    /// The keys as they are now.
    pub fn keys(&self) -> Keys {
        locked(&self.keys).clone()
    }

    /// The names of all levels.
    pub fn levels(&self) -> Vec<String> {
        self.decided().levels.names().map(str::to_owned).collect()
    }

    /// What a key sees now; `None` if there is no such key.
    pub fn view(&self, id: &str) -> Option<Arc<View>> {
        // Read first: a change after this makes the view an old one.
        let changes = self.changes();
        let views = locked(&self.views);
        if let Some((made, view)) = views.get(id)
            && *made == changes
        {
            return Some(Arc::clone(view));
        }
        drop(views);
        let key = locked(&self.keys).get(id).cloned()?;
        let view = Arc::new(self.view_of(key));
        let mut views = locked(&self.views);
        // Those of keys that are gone or rest go along.
        views.retain(|_, (made, _)| *made == changes);
        views.insert(id.to_owned(), (changes, Arc::clone(&view)));
        Some(view)
    }

    /// What a person may do through our functions: everything, also what no key has.
    pub fn view_of_person(&self, name: &str) -> View {
        let key = Arc::new(Key {
            name: name.to_owned(),
            level: FULL.to_owned(),
            rights: Vec::new(),
            worlds: None,
            area: None,
            ceiling: None,
            by: None,
            held: BTreeSet::new(),
            lifted: BTreeSet::new(),
            hash: key::Hash::default(),
            before: None,
            is_paused: false,
            ends: None,
            addresses: Vec::new(),
            confirm: Confirm::Never,
            asks_program: false,
            listing: Listing::All,
            limits: OwnLimits::default(),
            made: 0,
        });
        let decided = self.decided();
        let rights = rights_of(&key, &decided);
        let nothing_is_off = Rules::default();
        View::new(key, rights, Arc::clone(&decided.register), &nothing_is_off)
    }

    fn view_of(&self, key: Arc<Key>) -> View {
        let decided = self.decided();
        let rights = rights_of(&key, &decided);
        View::new(key, rights, Arc::clone(&decided.register), &decided.off)
    }

    /// Who decides about a function for a key, for people. `None` if one of them does not exist.
    pub fn explain(&self, id: &str, function: &str) -> Option<Answer> {
        let (view, decided) = (self.view(id)?, self.decided());
        let function = decided.register.find(function)?;
        Some(view.ask(function, &decided.off))
    }

    /// Makes a key and answers its id. A player gets one that may do only what they may.
    pub fn create(
        &self,
        name: &str,
        level: &str,
        hash: key::Hash,
        now: u64,
        by: By<'_>,
    ) -> Result<String, Text> {
        self.create_lifted(name, level, Vec::new(), (hash, now), by)
    }

    /// Makes a key for which these locks are lifted from the beginning. Only the console can.
    pub fn create_lifted(
        &self,
        name: &str,
        level: &str,
        lifted: Vec<Lock>,
        (hash, now): (key::Hash, u64),
        by: By<'_>,
    ) -> Result<String, Text> {
        let valid = |c: char| c.is_alphanumeric() || "_-.".contains(c);
        let letters = name.chars().count();
        if letters == 0 || letters > MOST_LETTERS || !name.chars().all(valid) {
            return Err(text("key.wrong-name", name));
        }
        let mut keys = locked(&self.keys);
        keys.check()?;
        if keys.find(name).is_some() {
            return Err(text("key.name-taken", name));
        }
        if keys.len() >= MOST_KEYS {
            return Err(text("key.full", MOST_KEYS.to_string()));
        }
        let mut key = Key {
            name: name.to_owned(),
            level: String::new(),
            rights: Vec::new(),
            worlds: None,
            area: None,
            ceiling: None,
            by: None,
            held: BTreeSet::new(),
            lifted: BTreeSet::new(),
            hash,
            before: None,
            is_paused: false,
            ends: None,
            addresses: Vec::new(),
            confirm: self.settings.get().confirm.default,
            asks_program: false,
            listing: Listing::Auto,
            limits: OwnLimits::default(),
            made: now,
        };
        if let By::Player { id, .. } = by {
            key.ceiling = Some(Vec::new());
            key.by = Some(id.to_owned());
        }
        self.apply(&mut key, Change::Level(level.to_owned()), by)?;
        if !lifted.is_empty() {
            self.apply(&mut key, Change::Lift(lifted), by)?;
        }
        let id = loop {
            let id = random_id()?;
            if keys.get(&id).is_none() {
                break id;
            }
        };
        self.keep(&mut keys, |keys| keys.set(&id, key))?;
        Ok(id)
    }

    /// Changes a key. Nothing changes if the player may not do that or the file cannot be
    /// written.
    pub fn change(&self, id: &str, change: Change, by: By<'_>) -> Result<(), Text> {
        let mut keys = locked(&self.keys);
        keys.check()?;
        let mut key = Key::clone(keys.get(id).ok_or_else(|| text("key.unknown", id))?);
        self.apply(&mut key, change, by)?;
        self.keep(&mut keys, |keys| keys.set(id, key))
    }

    /// Takes a key away for good.
    pub fn remove(&self, id: &str) -> Result<(), Text> {
        let mut keys = locked(&self.keys);
        keys.check()?;
        self.keep(&mut keys, |keys| keys.remove(id))
    }

    /// Writes the changed keys first and takes them over only then.
    fn keep(&self, keys: &mut Keys, change: impl FnOnce(&mut Keys)) -> Result<(), Text> {
        let mut new = keys.clone();
        change(&mut new);
        let failed = |error: io::Error| text("keyfile.not-written", error.to_string());
        new.write(&self.folder).map_err(failed)?;
        *keys = new;
        self.changed();
        Ok(())
    }

    fn apply(&self, key: &mut Key, change: Change, by: By<'_>) -> Result<(), Text> {
        // What only takes something away anybody may do who may use the command. What the console
        // has set only the console loosens: at a key of its own everything, at one of a player what
        // it has bounded there.
        let settings = self.settings.get();
        let looser = loosens(&change, key, &settings);
        let is_held = |held: &Held| key.held.contains(held);
        let sees_private = |key: &Key| rights_of(key, &self.decided()).sees_private();
        if let (By::Player { .. }, Some(looser)) = (by, looser)
            && (key.ceiling.is_none() || is_held(&looser) || key.has_more())
        {
            return Err(text("key.of-console", key.name.clone()));
        }
        let is_more = looser.is_some() || matches!(change, Change::Secret(..));
        let has_more = |key: &Key| key.level == FULL || key.asks_program || self.has_lifted(key);
        if matches!(by, By::Remote) && is_more && has_more(key) {
            return Err(text("key.of-console", key.name.clone()));
        }
        if !matches!(by, By::Player { .. }) && key.ceiling.is_some() {
            let (held, is_bound) = match &change {
                Change::Pause => (Some(Held::Pause), true),
                Change::Resume => (Some(Held::Pause), false),
                Change::Confirm(confirm) => {
                    let usual = settings.confirm.default.strictness();
                    (Some(Held::Confirm), confirm.strictness() > usual)
                }
                Change::Limits(limits) => {
                    let is_bound = OwnLimits::default().is_wider_than(*limits, &settings);
                    (Some(Held::Limits), is_bound)
                }
                Change::Area(area) => (Some(Held::Area), area.is_some()),
                Change::Right(entry) => (
                    Some(Held::Rights),
                    !entry.allows() || is_held(&Held::Rights),
                ),
                Change::Level(_) => (Some(Held::Rights), true),
                Change::PutBack(locks) if locks.contains(&Lock::Private) && sees_private(key) => {
                    (Some(Held::Rights), true)
                }
                Change::Reset(_)
                | Change::Listing(_)
                | Change::AskProgram(_)
                | Change::Secret(..)
                | Change::Lift(_)
                | Change::PutBack(_) => (None, false),
            };
            if let Some(held) = held {
                key.held.remove(&held);
                key.held.extend(is_bound.then_some(held));
            }
        }
        match change {
            Change::Pause => key.is_paused = true,
            Change::Resume => key.is_paused = false,
            Change::Listing(listing) => key.listing = listing,
            Change::AskProgram(is_on) => {
                if is_on && !matches!(by, By::Console) {
                    return Err(text("key.only-console-asks-program", key.name.clone()));
                }
                key.asks_program = is_on;
            }
            // A narrower choice puts back what was lifted there, or it would do nothing.
            Change::Limits(limits) => {
                key.limits = limits;
                key.lifted.remove(&Lock::Limits);
            }
            Change::Area(area) => key.area = area,
            Change::Confirm(confirm) => {
                if confirm == Confirm::Never && !matches!(by, By::Console) {
                    return Err(text("key.only-console", "never"));
                }
                key.confirm = confirm;
                if confirm != Confirm::Never {
                    key.lifted.remove(&Lock::Questions);
                }
            }
            Change::Right(entry) if !entry.allows() => {
                if entry.is_about(PRIVATE) {
                    key.lifted.remove(&Lock::Private);
                }
                key.rights.retain(|old| !old.is_same(&entry));
                key.rights.push(entry);
            }
            Change::Right(entry) => {
                key.rights.retain(|old| !old.is_same(&entry));
                key.rights.push(entry);
                self.bound(key, by)?;
            }
            Change::Reset(entry) => {
                if entry.is_about(PRIVATE) {
                    key.lifted.remove(&Lock::Private);
                }
                key.rights.retain(|old| !old.is_same(&entry));
                self.bound(key, by)?;
            }
            Change::Lift(locks) => {
                if !matches!(by, By::Console) {
                    return Err(text("key.only-console-lifts", key.name.clone()));
                }
                key.lifted.extend(locks);
            }
            Change::PutBack(locks) => {
                for lock in locks {
                    key.lifted.remove(&lock);
                    match lock {
                        Lock::Questions if key.confirm == Confirm::Never => {
                            key.confirm = settings.confirm.default;
                        }
                        Lock::Private if sees_private(key) => {
                            let denies = Entry::allowing(PRIVATE).denying();
                            key.rights.retain(|old| !old.is_same(&denies));
                            key.rights.push(denies);
                        }
                        Lock::Limits => key.limits = key.limits.put_back(),
                        _ => {}
                    }
                }
            }
            Change::Level(level) => {
                if self.decided().levels.get(&level).is_none() {
                    return Err(text("level.unknown", level));
                }
                if level == FULL && !matches!(by, By::Console) {
                    return Err(text("key.only-console", FULL));
                }
                key.level = level;
                self.bound(key, by)?;
            }
            Change::Secret(hash, until) => {
                // Whoever gets the secret can do what the key can.
                self.check_held(key, by)?;
                key.before = until.map(|until| (key.hash, until));
                key.hash = hash;
            }
        }
        // A right or a level can open the same as a lifted lock.
        if matches!(by, By::Remote) && is_more && self.has_lifted(key) {
            return Err(text("key.only-console-lifts", key.name.clone()));
        }
        Ok(())
    }

    /// Whether a lock is lifted for a key.
    fn has_lifted(&self, key: &Key) -> bool {
        self.view_of(Arc::new(key.clone()))
            .lifted()
            .next()
            .is_some()
    }

    /// Lets a key that a player has widened have only what they may do themself: functions they
    /// do not hold stay out, also those that come later and that a group such as `shop.*` allows.
    fn bound(&self, key: &mut Key, by: By<'_>) -> Result<(), Text> {
        let By::Player { may, .. } = by else {
            return Ok(());
        };
        // Without a bound the key is one of the console and may already do more than they.
        let mut ceiling = key.ceiling.take();
        let known = ceiling.as_mut();
        let known = known.ok_or_else(|| text("key.of-console", key.name.clone()))?;
        let rights = rights_of(key, &self.decided());
        if let Some(entry) = rights.beyond_functions(may) {
            return Err(text("key.not-held", entry.to_string()));
        }
        let held = self.view_of(Arc::new(key.clone()));
        let held = held.functions().map(|function| &function.node);
        known.extend(held.filter(|node| may(node)).cloned());
        let pages = rights
            .entries()
            .filter(|entry| entry.is_page() && entry.allows());
        known.extend(pages.map(Entry::whole).filter(|node| may(node)));
        known.sort();
        known.dedup();
        key.ceiling = ceiling;
        Ok(())
    }

    /// Whether a player may do all that a key may.
    fn check_held(&self, key: &Key, by: By<'_>) -> Result<(), Text> {
        let By::Player { may, .. } = by else {
            return Ok(());
        };
        // What the console has given is in the hands of whoever has the secret.
        if key.ceiling.is_none() || key.has_more() {
            return Err(text("key.of-console", key.name.clone()));
        }
        let view = self.view_of(Arc::new(key.clone()));
        let name = |node: &str| node.strip_prefix(FUNCTION).unwrap_or(node).to_owned();
        if let Some(function) = view.functions().find(|function| !may(&function.node)) {
            return Err(text("key.not-held", name(&function.node)));
        }
        let held = key.ceiling.iter().flatten();
        if let Some(page) = held
            .clone()
            .find(|node| node.starts_with(PAGE) && !may(node))
        {
            return Err(text("key.not-held", page.clone()));
        }
        match view.rights.beyond_functions(may) {
            Some(entry) => Err(text("key.not-held", entry.to_string())),
            None => Ok(()),
        }
    }
}

impl Rights {
    /// The first entry that allows something beside functions and worlds which a player does not
    /// hold themself.
    fn beyond_functions(&self, may: &dyn Fn(&str) -> bool) -> Option<&Entry> {
        self.entries().find(|entry| {
            // Of functions and pages a key has only those its player holds.
            let is_open = entry.is_function() || entry.is_world() || entry.is_page();
            entry.allows() && !is_open && (entry.is_group() || !may(entry.node()))
        })
    }
}

fn rights_of(key: &Key, decided: &Decided) -> Rights {
    Rights::of(key, &decided.levels, decided.is_free, decided.is_plain)
}

/// What of a key a change loosens, if it does.
fn loosens(change: &Change, key: &Key, settings: &Settings) -> Option<Held> {
    match change {
        Change::Resume if key.is_paused => Some(Held::Pause),
        Change::Confirm(confirm) if confirm.strictness() < key.asks().strictness() => {
            Some(Held::Confirm)
        }
        Change::Limits(limits) if limits.is_wider_than(key.limits(), settings) => {
            Some(Held::Limits)
        }
        // Another place is looser, too, unless it is a part of the one before.
        Change::Area(area)
            if key
                .area
                .as_ref()
                .is_some_and(|before| !area.as_ref().is_some_and(|area| before.holds(area))) =>
        {
            Some(Held::Area)
        }
        Change::Right(entry) if entry.allows() => Some(Held::Rights),
        Change::Reset(_) | Change::Level(_) => Some(Held::Rights),
        _ => None,
    }
}

/// What is wrong with a setting that its rule cannot see.
fn wrong_setting(key: String, what: Text) -> Problem {
    let mut problem = Problem::of("config.toml", Message::from(what));
    problem.key = key;
    problem
}

/// Bytes nobody can guess.
pub fn random<const N: usize>() -> Result<[u8; N], Text> {
    let mut bytes = [0; N];
    let failed = |error: getrandom::Error| text("key.no-random", error.to_string());
    getrandom::fill(&mut bytes).map_err(failed)?;
    Ok(bytes)
}

/// An id of eight letters that nobody can guess.
pub fn random_id() -> Result<String, Text> {
    // Without letters that look like others.
    const LETTERS: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz023456789";
    let bytes: [u8; ID_LETTERS] = random()?;
    let letter = |byte: &u8| char::from(LETTERS[usize::from(byte % 32)]);
    Ok(bytes.iter().map(letter).collect())
}

#[cfg(test)]
mod tests;
