//! The plugins with pages, `<plugin>:panel`: which there are, and questions to them. The agreement is
//! `docs/panel.md` of `SoulKit`.

use std::collections::BTreeMap;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use soulkit_api::panel;
use soulkit_api::sdk::calls::{ApiInfo, Data, PluginApi, apis};
use soulkit_server::sdk::{Error, ErrorCode, Owner, Result};

use super::{locked, lost};

/// How long somebody waits at least. For what a plugin does it is that much longer than the server,
/// which ends each call with an answer.
const PATIENCE: Duration = Duration::from_secs(10);

/// A plugin with pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offers {
    /// Its id.
    pub plugin: String,
    /// The version of its pages.
    pub version: (u32, u32),
    /// What it can be asked.
    pub functions: Vec<String>,
}

impl Offers {
    /// Whether we can read its pages.
    pub fn is_readable(&self) -> bool {
        panel::readable([self.version]).is_some()
    }

    /// Whether it has this function.
    pub fn has(&self, function: &str) -> bool {
        self.functions.iter().any(|name| name == function)
    }
}

/// The plugins with pages, or some that are made up for a test.
pub trait Owners: Send + Sync {
    /// All that there are, each once.
    fn offers(&self) -> Vec<Offers>;

    /// Asks one, and waits for the answer on a thread of our own.
    fn ask(&self, plugin: &str, function: &str, request: Data) -> Result<Data>;

    /// Waits so long, or until this plugin stops.
    fn pause(&self, time: Duration);

    /// Ends all waiting.
    fn close(&self);
}

type Version = (u32, u32);

/// Those of the server.
#[derive(Default)]
pub struct Live {
    calls: Arc<Mutex<Calls>>,
    /// By plugin and the version that is looked for. The SDK wants names that live for ever, and there
    /// are only as many as plugins with pages were ever loaded.
    known: Mutex<BTreeMap<(String, Version), &'static PluginApi>>,
}

/// The questions whose answer is still to come.
#[derive(Default)]
struct Calls {
    is_closed: bool,
    count: u64,
    open: BTreeMap<u64, Open>,
}

struct Open {
    plugin: String,
    way: Sender<Result<Data>>,
    /// Nobody waits any more, but the plugin is still at it.
    is_late: bool,
}

/// The pages an interface has, if a plugin offers them itself: none speaks for another.
fn offer(api: ApiInfo) -> Option<Offers> {
    let (plugin, what) = api.name.rsplit_once(':')?;
    (what == panel::NAME && plugin == api.plugin).then(|| Offers {
        plugin: plugin.to_owned(),
        version: api.version,
        functions: api.functions.into_iter().map(|one| one.name).collect(),
    })
}

/// One of each plugin: the version we can read, or else the newest.
fn chosen(mut offers: Vec<Offers>) -> Vec<Offers> {
    offers.sort_by(|a, b| {
        let rank = |one: &Offers| (one.is_readable(), one.version);
        a.plugin.cmp(&b.plugin).then_with(|| rank(b).cmp(&rank(a)))
    });
    offers.dedup_by(|next, first| next.plugin == first.plugin);
    offers
}

impl Calls {
    fn open(&mut self, plugin: &str, function: &str, way: Sender<Result<Data>>) -> Result<u64> {
        if self.is_closed {
            return Err(Error::new(ErrorCode::Disabled, "SoulMCP is stopping"));
        }
        // Whoever is still busy with something is not asked for more, except how far it is.
        let is_late = |one: &Open| one.is_late && one.plugin == plugin;
        if function != "order" && self.open.values().any(is_late) {
            let why = "it has not answered the question before yet";
            return Err(Error::new(ErrorCode::Busy, why));
        }
        self.count += 1;
        let plugin = plugin.to_owned();
        let open = Open {
            plugin,
            way,
            is_late: false,
        };
        self.open.insert(self.count, open);
        Ok(self.count)
    }
}

impl Live {
    fn api(&self, plugin: &str) -> Result<&'static PluginApi> {
        // Looked up each time: a plugin can come back with another version. So nobody can fill the
        // memory with names of plugins there are not, either.
        let offers = self.offers().into_iter().filter(|one| one.plugin == plugin);
        let Some(found) = panel::readable(offers.map(|one| one.version)) else {
            let why = "the plugin has no pages we can read";
            return Err(Error::new(ErrorCode::NotFound, why));
        };
        let mut known = locked(&self.known);
        let new = || -> &'static PluginApi {
            let name = Box::leak(format!("{plugin}:{}", panel::NAME).into_boxed_str());
            Box::leak(Box::new(PluginApi::new(name, found.look_for)))
        };
        Ok(known
            .entry((plugin.to_owned(), found.look_for))
            .or_insert_with(new))
    }
}

impl Owners for Live {
    fn offers(&self) -> Vec<Offers> {
        let all = apis().unwrap_or_default().into_iter();
        chosen(all.filter_map(offer).collect())
    }

    fn ask(&self, plugin: &str, function: &str, request: Data) -> Result<Data> {
        let api = self.api(plugin)?;
        let (way, answer) = channel();
        let number = locked(&self.calls).open(plugin, function, way)?;
        let calls = Arc::clone(&self.calls);
        let sent = api.call_later(Owner::Background, function, request, move |_, answer| {
            if let Some(open) = locked(&calls).open.remove(&number) {
                // Nobody waits any more if it took too long.
                let _ = open.way.send(answer);
            }
            Ok(())
        });
        if let Err(error) = sent {
            locked(&self.calls).open.remove(&number);
            return Err(error);
        }
        let least = panel::patience(function);
        let patience = if least > PATIENCE {
            least + PATIENCE
        } else {
            PATIENCE
        };
        answer.recv_timeout(patience).unwrap_or_else(|end| {
            if let Some(open) = locked(&self.calls).open.get_mut(&number) {
                open.is_late = true;
            }
            Err(lost(end).into())
        })
    }

    fn pause(&self, time: Duration) {
        let (way, end) = channel();
        let Ok(number) = locked(&self.calls).open("", "order", way) else {
            return;
        };
        let _: std::result::Result<_, RecvTimeoutError> = end.recv_timeout(time);
        locked(&self.calls).open.remove(&number);
    }

    fn close(&self) {
        let mut calls = locked(&self.calls);
        calls.is_closed = true;
        calls.open.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offers(plugin: &str, version: (u32, u32)) -> Offers {
        Offers {
            plugin: plugin.to_owned(),
            version,
            functions: Vec::new(),
        }
    }

    #[test]
    fn of_two_versions_the_one_we_can_read_counts() {
        let all = [
            ("b", (2, 0)),
            ("a", (0, 2)),
            ("a", (1, 0)),
            ("a", (2, 0)),
            ("b", (0, 3)),
        ];
        let all = all.map(|(plugin, version)| offers(plugin, version));
        assert_eq!(
            chosen(all.into()),
            [offers("a", (1, 0)), offers("b", (2, 0))]
        );
        for (version, is_readable) in [
            ((0, 2), true),
            ((1, 0), true),
            ((1, 7), true),
            ((2, 0), false),
        ] {
            assert_eq!(
                offers("a", version).is_readable(),
                is_readable,
                "{version:?}"
            );
        }
    }

    #[test]
    fn a_plugin_that_is_late_is_only_asked_how_far_it_is() {
        let mut calls = Calls::default();
        let way = || channel().0;
        let first = calls.open("shop", "apply", way()).unwrap();
        calls.open("shop", "read", way()).unwrap();
        calls.open.get_mut(&first).unwrap().is_late = true;
        let busy = calls.open("shop", "read", way()).unwrap_err();
        assert_eq!(busy.code(), ErrorCode::Busy);
        assert!(calls.open("shop", "order", way()).is_ok());
        assert!(calls.open("zoo", "read", way()).is_ok());
        calls.is_closed = true;
        assert!(calls.open("shop", "order", way()).is_err());
    }
}
