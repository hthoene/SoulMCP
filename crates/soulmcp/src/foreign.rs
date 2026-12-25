//! Functions of other plugins: finds the plugins that offer some, reads what they say of them, and
//! calls them. The agreement is `docs/tools.md` of SoulKit.

use std::any::Any;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use soulkit::config::Api as ApiSettings;
use soulkit_api::tools::{self, Answer, By, Follow, Offered, Progress, call_later, follow_later};
use soulkit_api::{Api, Fault};
use soulkit_server::api::{Extensions, Gate, News};
use soulkit_server::sdk::calls::{Data, apis};
use soulkit_server::sdk::{Ctx, Error, ErrorCode, Load, Mode, Owner, Result, warn};
use soulmcp_core::register::{More, Source};

mod news;
pub mod pages;
mod run;

/// How long a call may take. The server ends each with an answer after 30 seconds; this is for a
/// server that is too busy to do so.
const PATIENCE: Duration = Duration::from_secs(40);

/// What the answer of a call is, or why there is none.
type Answered<T = Answer> = std::result::Result<T, Fault>;
/// What to do with the answer when it comes.
type Reply<T> = Box<dyn FnOnce(&Ctx<'_>, Answered<T>) -> Result<()> + Send>;

/// The functions of other plugins. Clones share them.
#[derive(Clone)]
pub struct Foreign {
    plugins: Extensions<Offered>,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    found: Mutex<BTreeMap<Arc<str>, Found>>,
    waiting: Mutex<Waiting>,
}

/// What a plugin offers, and how to call it.
struct Found {
    api: &'static Api,
    source: Source,
    reading: news::Reading,
}

/// The calls whose answer is still to come.
#[derive(Default)]
struct Waiting {
    is_closed: bool,
    calls: u64,
    /// Dropping what it holds ends the waiting.
    open: BTreeMap<u64, Box<dyn Any + Send>>,
}

impl fmt::Debug for Foreign {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let found = locked(&self.shared.found);
        f.debug_tuple("Foreign").field(&found.keys()).finish()
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing done under these locks can panic half done.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Foreign {
    /// `changed` is called each time some come or go, on the global owner; [`sources`](Self::sources)
    /// says what there is then.
    pub fn new(changed: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::<Shared>::default();
        let own = Arc::clone(&shared);
        // Which functions count, and for whom, the rights of the keys say.
        let gate = Gate::new(|| Arc::new(ApiSettings::default()), |api| api);
        let plugins = Extensions::new(tools::NAME, tools::VERSION, &gate, move |_, news| {
            own.heard(match news {
                News::Came { plugin, api, adds } => {
                    let adds = really_offered(&plugin, adds);
                    News::Came { plugin, api, adds }
                }
                gone @ News::Gone { .. } => gone,
            });
            changed();
        });
        Self { plugins, shared }
    }

    /// Hears from now on which plugins come and go. In `load`.
    pub fn listen<P: Send + 'static, M: Mode<P>>(&self, load: &mut Load<P, M>) -> Result<()> {
        self.plugins.listen(load)
    }

    /// Asks the plugins that are there already. In `enable`.
    pub fn look(&self, ctx: &Ctx<'_>) {
        self.plugins.look(ctx);
    }

    /// The functions of all plugins, in the order of their ids.
    pub fn sources(&self) -> Vec<Source> {
        self.shared.sources()
    }

    /// Calls a function by its name in the plugin, once, and waits for what it says. On a thread of
    /// our own, never on one of the server. `input` is what the schema of the function has let
    /// through.
    ///
    /// If a fault [is unclear](Fault::is_unclear), the function may have run. Whoever calls again
    /// then may do it twice.
    fn call(&self, plugin: &str, function: &str, input: Data, by: By) -> Answered {
        self.ask(plugin, |api, reply| {
            call_later(api, Owner::Background, function, input, by, reply)
        })
    }

    /// Asks a plugin how far work is that goes on there, or tells it to stop.
    fn ask_how_far(&self, plugin: &str, follow: Follow, by: By) -> Answered<Progress> {
        self.ask(plugin, |api, reply| {
            follow_later(api, Owner::Background, follow, by, reply)
        })
    }

    /// Hands `send` the plugin and what takes its answer, and waits for that.
    fn ask<T: Send + 'static>(
        &self,
        plugin: &str,
        send: impl FnOnce(&'static Api, Reply<T>) -> Answered<()>,
    ) -> Answered<T> {
        let found = locked(&self.shared.found)
            .get(plugin)
            .map(|found| found.api);
        let api = found.ok_or_else(|| Fault::Missing("the plugin is gone".to_owned()))?;
        let (sender, answer) = channel::<Answered<T>>();
        let number = locked(&self.shared.waiting).open(sender)?;
        let shared = Arc::clone(&self.shared);
        let reply = move |_: &Ctx<'_>, answer: Answered<T>| {
            let waits = locked(&shared.waiting).open.remove(&number);
            // Nobody waits any more if it took too long.
            if let Some(waits) = waits.and_then(|waits| waits.downcast::<Sender<_>>().ok()) {
                let _ = waits.send(answer);
            }
            Ok(())
        };
        let answer = send(api, Box::new(reply)).and_then(|()| {
            answer
                .recv_timeout(PATIENCE)
                .unwrap_or_else(|end| Err(lost(end)))
        });
        locked(&self.shared.waiting).open.remove(&number);
        answer
    }

    /// Waits so long, or until this plugin stops.
    fn pause(&self, time: Duration) {
        let (sender, end) = channel::<()>();
        let number = locked(&self.shared.waiting).open(sender);
        if let Ok(number) = number {
            let _ = end.recv_timeout(time);
            locked(&self.shared.waiting).open.remove(&number);
        }
    }

    /// Ends all waiting, for the time when this plugin stops: its answers do not come any more.
    pub fn close(&self) {
        let mut waiting = locked(&self.shared.waiting);
        waiting.is_closed = true;
        waiting.open.clear();
    }
}

/// The function was called, but what it says will not be heard.
fn lost(end: RecvTimeoutError) -> Fault {
    let why = match end {
        RecvTimeoutError::Timeout => "no answer came",
        RecvTimeoutError::Disconnected => "SoulMCP stopped before the answer came",
    };
    Error::new(ErrorCode::Unclear, why).into()
}

impl Waiting {
    /// The number of a new call.
    fn open<T: Send + 'static>(&mut self, sender: Sender<T>) -> std::result::Result<u64, Fault> {
        if self.is_closed {
            return Err(Fault::Missing("SoulMCP is stopping".to_owned()));
        }
        self.calls += 1;
        self.open.insert(self.calls, Box::new(sender));
        Ok(self.calls)
    }
}

impl Shared {
    fn sources(&self) -> Vec<Source> {
        let found = locked(&self.found);
        found.values().map(|found| found.source.clone()).collect()
    }

    fn heard(&self, news: News<Offered>) {
        match news {
            News::Came { plugin, api, adds } => {
                for left_out in &adds.left_out {
                    let (name, why) = (&left_out.name, &left_out.why);
                    warn!(
                        "{plugin} offers something for agents that does not count, {name}: {why}"
                    );
                }
                let source = Source {
                    guide: adds.guide,
                    more: Arc::new(More {
                        resources: adds.resources,
                        prompts: adds.prompts,
                        kinds: adds.events,
                    }),
                    ..Source::new(Some(&plugin), adds.tools)
                };
                locked(&self.found).insert(
                    plugin,
                    Found {
                        api,
                        source,
                        reading: news::Reading::default(),
                    },
                );
            }
            News::Gone { plugin } => {
                locked(&self.found).remove(&plugin);
            }
        }
    }
}

/// Leaves out what the plugin describes but does not offer that way.
fn really_offered(plugin: &str, adds: Offered) -> Offered {
    let name = soulkit_api::extension::name(plugin, tools::NAME);
    let interfaces = apis().unwrap_or_default();
    let is_it = |api: &&soulkit_server::sdk::calls::ApiInfo| {
        api.name == name && api.version.0 == tools::VERSION.0
    };
    let functions = interfaces
        .iter()
        .find(is_it)
        .map(|api| api.functions.as_slice());
    adds.among(functions.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use soulkit_api::tools::Tool;
    use soulkit_server::sdk::data;

    use super::*;

    static SHOP: Api = Api::new("shop:tools", tools::VERSION);

    fn came(names: &[&str]) -> News<Offered> {
        let mut adds = Offered::default();
        adds.tools = names
            .iter()
            .map(|name| Tool::read(*name, "Reads."))
            .collect();
        let (plugin, api) = ("shop".into(), &SHOP);
        News::Came { plugin, api, adds }
    }

    fn names(sources: &[Source]) -> Vec<&str> {
        let tools = sources.iter().flat_map(|source| &source.tools);
        tools.map(|tool| tool.name.as_str()).collect()
    }

    #[test]
    fn functions_come_and_go_with_their_plugin() {
        let shared = Shared::default();
        shared.heard(came(&["price"]));
        assert_eq!(names(&shared.sources()), ["price"]);
        // Loaded anew, with other functions.
        shared.heard(came(&["price", "sell"]));
        assert_eq!(names(&shared.sources()), ["price", "sell"]);
        shared.heard(News::Gone {
            plugin: "shop".into(),
        });
        assert!(shared.sources().is_empty());
    }

    #[test]
    fn whoever_does_not_hear_the_answer_does_not_know() {
        let foreign = Foreign::new(|| {});
        let by = || By {
            agent: None,
            confirmed: false,
            preview: false,
        };
        // Nothing was called.
        let gone = foreign.call("shop", "price", data!({}), by());
        assert!(matches!(gone, Err(Fault::Missing(_))), "{gone:?}");

        let (sender, answer) = channel::<()>();
        let mut waiting = Waiting::default();
        assert_eq!(waiting.open(sender), Ok(1));
        *locked(&foreign.shared.waiting) = waiting;
        foreign.close();
        let end = answer.recv_timeout(PATIENCE).unwrap_err();
        assert!(lost(end).is_unclear() && lost(RecvTimeoutError::Timeout).is_unclear());
        // And no new one begins.
        let stopping = locked(&foreign.shared.waiting).open(channel::<()>().0);
        assert!(matches!(stopping, Err(Fault::Missing(_))));
    }
}
