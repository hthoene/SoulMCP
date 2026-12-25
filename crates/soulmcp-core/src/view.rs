//! What one key sees.

use std::sync::Arc;

use soulkit_api::tools::{Class, Kind, Prompt, Resource};

use crate::hide::Hide;
use crate::key::{Confirm, Key};
use crate::lock::{About, LOCKS, Lock};
use crate::node::{PRIVATE, Rules};
use crate::register::{Beside, Function, Register, called};
use crate::rights::{Answer, Rights};

/// The function that waits for events. Its right is that for all other ways to hear of them, too.
pub const WAIT: &str = "events.wait";

/// What one key sees and may call. The list, the search and the check of a call all ask it, so
/// that a function that is hidden in one place is closed in the others.
#[derive(Clone, Debug)]
pub struct View {
    /// The key.
    pub key: Arc<Key>,
    /// Its rights.
    pub rights: Rights,
    register: Arc<Register>,
    /// The places of its functions in the register.
    functions: Vec<usize>,
}

impl View {
    /// What the key sees. `off` are the functions that no key has.
    pub fn new(key: Arc<Key>, rights: Rights, register: Arc<Register>, off: &Rules) -> Self {
        let functions = register.functions().iter().enumerate();
        let allowed = functions.filter(|(_, function)| rights.ask(&function.node, off).is_yes());
        let functions = allowed.map(|(at, _)| at).collect();
        Self {
            key,
            rights,
            register,
            functions,
        }
    }

    /// The functions of the key in the order of their names.
    pub fn functions(&self) -> impl Iterator<Item = &Function> {
        let all = self.register.functions();
        self.functions.iter().filter_map(|at| all.get(*at))
    }

    /// The places of its functions in the register.
    pub(crate) fn places(&self) -> &[usize] {
        &self.functions
    }

    /// All functions, also those the key may not have.
    pub(crate) fn register(&self) -> &Register {
        &self.register
    }

    /// A function by the name agents call it. One that the key may not have is as unknown as
    /// one that does not exist: nobody can tell the two apart from here.
    pub fn find(&self, called: &str) -> Option<&Function> {
        let all = self.register.functions();
        let name = |at: &usize| all.get(*at).map_or("", |function| function.called.as_str());
        let at = self
            .functions
            .binary_search_by(|at| name(at).cmp(called))
            .ok()?;
        all.get(*self.functions.get(at)?)
    }

    /// A function by its full name, as [`find`](Self::find) has it.
    pub fn function(&self, name: &str) -> Option<&Function> {
        let found = self.find(&called(name));
        found.filter(|function| function.name == name)
    }

    /// The first right a function needs beside its own that the key does not have.
    pub fn lacks<'a>(&self, function: &'a Function) -> Option<&'a str> {
        let tool = &function.tool;
        let private = tool.private.then_some(PRIVATE);
        let mut needed = tool.needs.iter().map(String::as_str).chain(private);
        needed.find(|right| !self.rights.allow(right))
    }

    /// Whether the key can read at once what this function answers, without anybody being asked.
    fn reads(&self, name: &str) -> bool {
        self.function(name).is_some_and(|function| {
            let tool = &function.tool;
            tool.class == Class::Read && self.lacks(function).is_none()
        })
    }

    fn all<'a, T>(&'a self, all: &'a [Beside<T>]) -> impl Iterator<Item = &'a Beside<T>> {
        let has = |one: &&Beside<T>| one.needs.iter().all(|name| self.reads(name));
        all.iter().filter(has)
    }

    /// What the key can read by an address, beside the guides.
    pub fn resources(&self) -> impl Iterator<Item = &Beside<Resource>> {
        self.all(self.register.resources())
    }

    /// The groups whose functions the key has and whose plugins say how they work together.
    pub fn guides(&self) -> impl Iterator<Item = (&str, &str)> {
        let guides = self.register.guides();
        guides.filter(|(group, _)| self.guide(group).is_some())
    }

    /// The ready-made tasks the key has the functions for.
    pub fn prompts(&self) -> impl Iterator<Item = &Beside<Prompt>> {
        let has =
            |one: &&Beside<Prompt>| one.needs.iter().all(|name| self.function(name).is_some());
        self.register.prompts().iter().filter(has)
    }

    /// The kinds of events the key hears of: those a function of its own would tell, too. None if
    /// it may not wait for events at all.
    pub fn kinds(&self) -> impl Iterator<Item = &Beside<Kind>> {
        let waits = self.function(WAIT).is_some();
        self.all(self.register.kinds()).filter(move |_| waits)
    }

    /// A kind of event by its full name, as [`kinds`](Self::kinds) has it.
    pub fn kind(&self, name: &str) -> Option<&Beside<Kind>> {
        self.kinds().find(|kind| kind.name == name)
    }

    /// How the functions of a group work together, if the key has one of them.
    pub fn guide(&self, group: &str) -> Option<&str> {
        self.functions()
            .find(|function| function.group() == group)?;
        self.register.guide(group)
    }

    /// Whether a lock is lifted, by itself or by what opens the same.
    pub fn is_lifted(&self, lock: Lock) -> bool {
        match lock {
            Lock::Questions => self.key.asks() == Confirm::Never,
            Lock::Private => self.rights.sees_private(),
            _ => self.key.lifted.contains(&lock),
        }
    }

    /// The locks that are lifted.
    pub fn lifted(&self) -> impl Iterator<Item = &'static About> {
        LOCKS.iter().filter(|about| self.is_lifted(about.lock))
    }

    /// Hides in texts what this key may not read.
    pub fn hide(&self) -> Hide {
        let shows_secrets = self.is_lifted(Lock::Secrets);
        Hide::new(self.rights.sees_private()).with_secrets(shows_secrets)
    }

    /// Who decides about a function, for people.
    pub fn ask(&self, function: &Function, off: &Rules) -> Answer {
        self.rights.ask(&function.node, off)
    }
}
