//! What is kept from every key until the owner of the server lifts it for one, on the console.

/// Something that is kept from a key unless it is lifted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lock {
    /// A person is asked before danger.
    Questions,
    /// Passwords, tokens and keys are hidden.
    Secrets,
    /// Addresses, private messages and exact times of players are hidden. The right
    /// `soulmcp.see.private` opens it, too.
    Private,
    /// Calls, jobs, pictures, backups and questions are counted.
    Limits,
}

/// A lock as people see it.
#[derive(Clone, Copy, Debug)]
pub struct About {
    /// The lock.
    pub lock: Lock,
    /// Its name in commands, in `keys.toml` and in the log.
    pub name: &'static str,
    /// The text that says what it means to lift it.
    pub text: &'static str,
}

/// All locks. Each is in force for a key until it is lifted.
pub const LOCKS: &[About] = &[
    About {
        lock: Lock::Questions,
        name: "questions",
        text: "lock.questions",
    },
    About {
        lock: Lock::Secrets,
        name: "secrets",
        text: "lock.secrets",
    },
    About {
        lock: Lock::Private,
        name: "private",
        text: "lock.private",
    },
    About {
        lock: Lock::Limits,
        name: "limits",
        text: "lock.limits",
    },
];
