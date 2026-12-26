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
    /// Calls, jobs, pictures, backups, questions, written files and changed blocks are counted.
    Limits,
    /// The folder of SoulMCP, with its keys and its log, does not exist for functions with files.
    OwnFolder,
    /// Files outside the folder of the server are out of reach, except in `files.roots`.
    Outside,
    /// Files of loaded worlds are only read.
    LoadedWorlds,
    /// Settings of the server stay that lock out plugins and commands, or open other ways to its
    /// console.
    ServerSettings,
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
    About {
        lock: Lock::OwnFolder,
        name: "own-folder",
        text: "lock.own-folder",
    },
    About {
        lock: Lock::Outside,
        name: "outside",
        text: "lock.outside",
    },
    About {
        lock: Lock::LoadedWorlds,
        name: "loaded-worlds",
        text: "lock.loaded-worlds",
    },
    About {
        lock: Lock::ServerSettings,
        name: "server-settings",
        text: "lock.server-settings",
    },
];
