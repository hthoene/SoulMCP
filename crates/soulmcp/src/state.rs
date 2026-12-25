//! What all commands share.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use soulkit::files::Problem;
use soulkit::message::Text;
use soulkit_server::sdk::{info, warn};
use soulmcp_core::Core;
use soulmcp_core::core::random;
use soulmcp_core::key::{Hash, hash, hex, whole};
use soulmcp_core::keys::write_private;
use soulmcp_core::register::{LeftOut, Source, Why};

/// Where the console finds a new key: what it is told also stands in the log.
const NEW_KEY: &str = "new-key.txt";

/// What all commands share.
#[derive(Debug)]
pub struct State {
    /// What decides.
    pub core: Core,
    /// What the console was told of the functions of other plugins.
    told: Mutex<BTreeSet<String>>,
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
        let (core, problems) = Core::open(folder);
        let told = Mutex::default();
        let state = Self { core, told };
        state.close();
        (state, problems)
    }

    /// Leaves nothing behind that must not stay.
    pub fn close(&self) {
        // A key that could not be deleted when its time was over.
        let _ = self.forget_new_key();
    }

    /// Takes the functions of all other plugins, and tells the console what does not count.
    pub fn offer(&self, others: Vec<Source>) {
        let left_out = self.core.offer(others);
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

/// Seconds since 1970.
pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}
