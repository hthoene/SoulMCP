//! Events of other plugins. They keep them, and are asked for them once a second while an agent follows
//! one of their kinds; nobody asks otherwise.

use std::sync::Arc;

use soulkit_api::tools::{News, json, news_later};
use soulkit_server::sdk::{Owner, warn};
use soulmcp_core::events::{Event, Events};
use soulmcp_core::gate::now;
use soulmcp_core::hide::line;
use soulmcp_core::register::{Source, group_of};

use super::{Answered, Foreign, locked};
use crate::state::State;

/// How far the events of a plugin were read.
#[derive(Debug, Default)]
pub(super) struct Reading {
    /// Whether a question is on its way.
    is_asked: bool,
    /// The number of the last event; `None` before the first answer.
    last: Option<u64>,
    /// Whether the console was told that it does not answer.
    is_told: bool,
}

/// The kinds of a plugin by their full names.
fn kinds(source: &Source) -> impl Iterator<Item = String> {
    let group = source.plugin.as_deref().map(group_of).unwrap_or_default();
    let kinds = source.more.kinds.iter();
    kinds.map(move |kind| format!("{group}.{}", kind.name))
}

/// Passes on what a plugin has told of these kinds. With an event of another one it does nothing.
fn pass_on(events: &Events, source: &Source, news: News) {
    if news.missed {
        for kind in kinds(source) {
            events.missed(&kind);
        }
    }
    let group = source.plugin.as_deref().map(group_of).unwrap_or_default();
    for happened in news.events {
        let kind = format!("{group}.{}", happened.name);
        if kinds(source).any(|known| known == kind) {
            events.tell(Event {
                kind,
                at: happened.at.min(now()),
                fields: json::from_data(happened.fields),
                ..Event::default()
            });
        }
    }
}

impl Foreign {
    /// Asks the plugins somebody follows for what has happened. Never waits for them.
    pub fn ask_news(&self, state: &Arc<State>) {
        let mut found = locked(&self.shared.found);
        let mut asks = Vec::new();
        for (plugin, found) in &mut *found {
            let events = &state.gate.events;
            if !kinds(&found.source).any(|kind| events.is_followed(&kind)) {
                found.reading.last = None;
            } else if !found.reading.is_asked {
                found.reading.is_asked = true;
                asks.push((Arc::clone(plugin), found.api, found.reading.last));
            }
        }
        // The answer may come at once, and takes the lock itself.
        drop(found);
        for (plugin, api, after) in asks {
            let (shared, own) = (Arc::clone(&self.shared), Arc::downgrade(state));
            let name = Arc::clone(&plugin);
            let heard = move |answer: Answered<News>| {
                let mut found = locked(&shared.found);
                let Some(found) = found.get_mut(&name) else {
                    return;
                };
                found.reading.is_asked = false;
                match (answer, own.upgrade()) {
                    (Ok(news), Some(state)) => {
                        found.reading.last = Some(news.last);
                        pass_on(&state.gate.events, &found.source, news);
                    }
                    (Err(fault), Some(_)) if !found.reading.is_told => {
                        found.reading.is_told = true;
                        let why = line(&fault.to_string(), 300);
                        warn!(
                            "{name} does not say what has happened, so no agent hears of it: {why}"
                        );
                    }
                    _ => {}
                }
            };
            let reply = heard.clone();
            let sent = news_later(api, Owner::Background, after, move |_, answer| {
                reply(answer);
                Ok(())
            });
            if let Err(fault) = sent {
                heard(Err(fault));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use soulkit_api::tools::{Feed, Kind};
    use soulkit_api::{Unknown, Value as _, record};
    use soulkit_server::sdk::data;
    use soulmcp_core::events::Wanted;
    use soulmcp_core::hide::line;
    use soulmcp_core::register::More;

    use super::*;

    record! {
        struct Sold {
            /// What.
            item: String,
        }
    }

    #[test]
    fn only_what_a_plugin_has_described_is_passed_on() {
        assert!(!Feed::new().is_followed());
        let source = Source {
            more: Arc::new(More {
                kinds: vec![Kind::new("sold", "Something is sold.", "price").of::<Sold>()],
                ..More::default()
            }),
            ..Source::new(Some("shop"), [])
        };
        let events = Events::new(0);
        let kinds = ["shop.sold".to_owned(), "server.slow".to_owned()];
        events.follow(&kinds, Instant::now());
        let wanted = |after| Wanted {
            id: "k",
            sees_private: false,
            kinds: &kinds,
            after,
            limit: 9,
            bytes: 9000,
        };
        let start = events.news(&wanted(None)).last;
        let sold = |name: &str| {
            let fields = data!({ "item": "dirt" });
            data!({ "number": 1, "at": 5, "name": name, "fields": fields })
        };
        let news = |missed: bool| {
            let events = vec![sold("sold"), sold("server.slow"), sold("other")];
            let news = data!({ "last": 9, "missed": missed, "events": events });
            News::read(&news, Unknown::Refused).unwrap()
        };
        pass_on(&events, &source, news(false));
        let told = events.news(&wanted(Some(start)));
        assert!(!told.missed && told.events.len() == 1);
        assert_eq!(told.events[0].1.kind, "shop.sold");
        assert_eq!(told.events[0].1.fields["item"], "dirt");
        pass_on(&events, &source, news(true));
        assert!(events.news(&wanted(Some(told.last))).missed);
    }
}
