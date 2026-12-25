//! A restart an agent has asked for, across that restart: nothing else of a call survives it, and
//! the agent wants to know whether it worked.

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::{Deserialize, Serialize};

use crate::keys::write_private;

const FILE: &str = "restart.json";
/// Seconds the server may be early, since both clocks are rounded.
const EARLY: u64 = 2;

/// A restart that is to come.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Planned {
    /// The name of the key.
    pub by: String,
    /// What players read.
    pub reason: String,
    /// When it is due, in seconds since 1970.
    pub due: u64,
    /// The tick of the server when it was asked for. A server that has begun anew counts from 0.
    pub tick: u64,
}

/// A restart that has worked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worked {
    /// The name of the key.
    pub by: String,
    /// What players have read.
    pub reason: String,
    /// When the server went, in seconds since 1970.
    pub due: u64,
    /// When it was back.
    pub back: u64,
}

/// What is known of restarts agents have asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Known {
    planned: Option<Planned>,
    last: Option<Worked>,
}

/// Keeps it in a file of the plugin. Everything here touches files and belongs beside the ticks.
#[derive(Debug)]
pub struct Restarts {
    file: PathBuf,
    known: Known,
}

impl Restarts {
    /// Reads what an earlier start has left in the folder of the plugin. `tick` is the one the
    /// server is in; if it has not begun anew, only the plugin has.
    pub fn open(folder: &Path, tick: u64, now: u64) -> Self {
        let file = folder.join(FILE);
        // Without the file, or with a damaged one, nothing is known. Nothing depends on it.
        let text = fs::read(&file).unwrap_or_default();
        let mut known: Known = serde_json::from_slice(&text).unwrap_or_default();
        let is_new = |planned: &mut Planned| tick < planned.tick;
        let gone = known.planned.take_if(is_new);
        let is_changed = gone.is_some();
        // One that came before its time was a stop or a crash.
        if let Some(planned) = gone.filter(|planned| planned.due <= now + EARLY) {
            known.last = Some(Worked {
                by: planned.by,
                reason: planned.reason,
                due: planned.due,
                back: now,
            });
        }
        let own = Self { file, known };
        if is_changed {
            // If it cannot be written, the next start says the same once more.
            let _ = own.write();
        }
        own
    }

    fn write(&self) -> io::Result<()> {
        write_private(&self.file, &serde_json::to_vec(&self.known)?)
    }

    /// Notes one before it is asked for, or that there is none any more.
    pub fn plan(&mut self, planned: Option<Planned>) -> io::Result<()> {
        if self.known.planned == planned {
            return Ok(());
        }
        self.known.planned = planned;
        self.write()
    }

    /// The last one that has worked.
    pub const fn last(&self) -> Option<&Worked> {
        self.known.last.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use soulkit::testing::folder;

    use super::*;

    #[test]
    fn a_restart_is_known_afterwards() {
        let folder = folder("restart");
        let mut before = Restarts::open(&folder, 5, 100);
        assert_eq!(before.last(), None);
        let planned = Planned {
            by: "helper".to_owned(),
            reason: "New plugin".to_owned(),
            due: 200,
            tick: 900,
        };
        before.plan(Some(planned.clone())).unwrap();
        // Only the plugin was loaded again.
        assert_eq!(Restarts::open(&folder, 950, 150).last(), None);
        let worked = Restarts::open(&folder, 0, 230);
        assert_eq!(
            worked.last().map(|last| (last.due, last.back)),
            Some((200, 230))
        );
        // A later start still knows it, and one that came too early does not count.
        let mut later = Restarts::open(&folder, 0, 900);
        assert_eq!(later.last().map(|last| last.back), Some(230));
        later
            .plan(Some(Planned {
                due: 2000,
                ..planned.clone()
            }))
            .unwrap();
        assert_eq!(
            Restarts::open(&folder, 0, 1000)
                .last()
                .map(|last| last.back),
            Some(230)
        );
        // One that was called off does not count either.
        later.plan(Some(planned)).unwrap();
        later.plan(None).unwrap();
        assert_eq!(
            Restarts::open(&folder, 0, 3000)
                .last()
                .map(|last| last.back),
            Some(230)
        );
        fs::write(folder.join(FILE), "{").unwrap();
        assert_eq!(Restarts::open(&folder, 0, 3000).last(), None);
    }
}
