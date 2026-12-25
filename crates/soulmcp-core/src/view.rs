//! What one key sees.

use std::sync::Arc;

use crate::hide::Hide;
use crate::key::{Confirm, Key};
use crate::lock::{About, LOCKS, Lock};
use crate::node::Rules;
use crate::register::{Function, Register};
use crate::rights::{Answer, Rights};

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
        self.functions().find(|function| function.name == name)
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
            Lock::Secrets | Lock::Limits => self.key.lifted.contains(&lock),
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
