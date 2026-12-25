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

/// How long somebody waits for what a plugin only has to look up.
const PATIENCE: Duration = Duration::from_secs(10);
/// The same for what it does. The server ends each call with an answer after 30 seconds.
const LONG: Duration = Duration::from_secs(40);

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
    /// Whether we can read its pages. A draft is read only by those who were made for it.
    pub fn is_readable(&self) -> bool {
        let (ours, theirs) = (panel::VERSION, self.version);
        ours.0 == theirs.0 && (ours.0 > 0 || ours.1 == theirs.1)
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

/// Those of the server.
#[derive(Default)]
pub struct Live {
    calls: Arc<Mutex<Calls>>,
    /// The SDK wants names that live for ever, and there are only as many as plugins with pages were
    /// ever loaded.
    known: Mutex<BTreeMap<String, &'static PluginApi>>,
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
        if let Some(api) = locked(&self.known).get(plugin) {
            return Ok(api);
        }
        // So that nobody can fill the memory with names of plugins there are not.
        if !self.offers().iter().any(|offers| offers.plugin == plugin) {
            let why = "the plugin has no pages";
            return Err(Error::new(ErrorCode::NotFound, why));
        }
        let mut known = locked(&self.known);
        let new = || -> &'static PluginApi {
            let name = Box::leak(format!("{plugin}:{}", panel::NAME).into_boxed_str());
            Box::leak(Box::new(PluginApi::new(name, panel::VERSION)))
        };
        Ok(known.entry(plugin.to_owned()).or_insert_with(new))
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
        let patience = match function {
            "apply" | "do" => LONG,
            _ => PATIENCE,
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
        let (ours, other) = (panel::VERSION, (panel::VERSION.0, panel::VERSION.1 + 1));
        let all = vec![offers("b", other), offers("a", other), offers("a", ours)];
        assert_eq!(chosen(all), [offers("a", ours), offers("b", other)]);
        assert!(offers("a", ours).is_readable() && !offers("b", other).is_readable());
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
