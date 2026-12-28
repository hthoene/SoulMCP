//! What an agent gets beside functions: things to read by an address, ready-made tasks, and events in
//! the form of MCP. All of it leans on the functions of the key, and has no right of its own.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use soulkit_api::tools::json as data;

use super::happened::told_events;
use super::{Gate, Runner, Visitor, fields, fresh, now, other};
use crate::core::Core;
use crate::events::Wanted;
use crate::jobs::State;
use crate::lock::Lock;
use crate::protocol::{Ask, Era, Wish, Wrong, code};
use crate::register::SCHEME;
use crate::told::base64;
use crate::usage::Usage;
use crate::view::View;

/// How soon a program asks again for events of a kind, in milliseconds.
const AGAIN_MS: u32 = 10_000;
/// Events in one answer.
const MOST_EVENTS: u64 = 100;

/// How long somebody waits at most for what takes long to read.
const PATIENCE: Duration = Duration::from_secs(40);

type Fields = Map<String, Value>;

/// The answer of a list, with what the newer versions want of it.
fn list(ask: &Ask, name: &str, all: &[Value]) -> Fields {
    let mut result = fields(json!({ (name): all }));
    if ask.era == Era::Modern {
        result.append(&mut fresh());
    }
    result
}

/// Without the fields that are not there.
fn present(value: Value) -> Value {
    let present = fields(value).into_iter();
    present.filter(|(_, value)| !value.is_null()).collect()
}

/// What the key can read by an address.
pub(super) fn resources(view: &View) -> Vec<Value> {
    let guides = view.guides().map(|(group, _)| {
        json!({
            "uri": format!("{SCHEME}guide/{group}"),
            "name": format!("guide.{group}"),
            "title": format!("Guide to {group}"),
            "description": format!("How the functions of {group} work together."),
            "mimeType": "text/plain",
        })
    });
    let others = view.resources().map(|one| {
        present(json!({
            "uri": one.uri(),
            "name": one.name,
            "title": one.what.title,
            "description": one.what.text,
        }))
    });
    others.chain(guides).collect()
}

/// The ready-made tasks of the key.
pub(super) fn prompts(view: &View) -> Vec<Value> {
    let prompts = view.prompts().map(|one| {
        let blanks = one.what.blanks.iter().map(|blank| {
            json!({ "name": blank.name, "description": blank.text, "required": blank.needed })
        });
        present(json!({
            "name": one.called(),
            "title": one.what.title,
            "description": one.what.text,
            "arguments": blanks.collect::<Vec<_>>(),
        }))
    });
    prompts.collect()
}

/// The kinds of events the key hears of, as MCP has them.
pub(super) fn kinds(view: &View) -> Vec<Value> {
    let kinds = view.kinds().map(|one| {
        json!({
            "name": one.name,
            "description": one.what.text,
            "delivery": ["poll"],
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "payloadSchema": data::from_data(one.what.fields.data().clone()),
        })
    });
    kinds.collect()
}

fn prompt(view: &View, name: &str, given: &BTreeMap<String, String>) -> Result<Fields, String> {
    let prompt = view.prompts().find(|one| one.called() == name);
    let prompt = &prompt.ok_or("There is no such prompt.")?.what;
    let unknown = |name: &&String| !prompt.blanks.iter().any(|blank| blank.name == **name);
    if let Some(unknown) = given.keys().find(unknown) {
        return Err(format!("This prompt has no field {unknown}."));
    }
    let text = prompt.fill(|name| given.get(name).map(String::as_str));
    let text = text.map_err(|missing| format!("{missing} has to be filled in."))?;
    Ok(fields(json!({
        "description": prompt.text,
        "messages": [{ "role": "user", "content": { "type": "text", "text": text } }],
    })))
}

/// Whoever asks, and with which key.
#[derive(Clone, Copy)]
pub(super) struct Whose<'a> {
    pub(super) core: &'a Core,
    pub(super) runner: &'a dyn Runner,
    pub(super) view: &'a View,
    pub(super) visitor: &'a Visitor,
    pub(super) usage: &'a Usage,
    pub(super) is_gone: &'a dyn Fn() -> bool,
}

impl Gate {
    /// Answers what is about none of the functions.
    pub(super) fn beside(&self, whose: Whose<'_>, ask: &Ask) -> Result<Fields, Wrong> {
        let view = whose.view;
        let wrong = |text: String| ask.wrong(200, code::PARAMS, text);
        match &ask.wish {
            Wish::Resources => Ok(list(ask, "resources", &resources(view))),
            Wish::Templates => Ok(list(ask, "resourceTemplates", &[])),
            Wish::Read(uri) => self.read(whose, ask, uri),
            Wish::Prompts => Ok(list(ask, "prompts", &prompts(view))),
            Wish::Prompt { name, given } => prompt(view, name, given).map_err(wrong),
            Wish::Kinds => Ok(list(ask, "events", &kinds(view))),
            Wish::Poll {
                name,
                after,
                limit,
                since,
            } => self.poll(whose, ask, name, (*after, *limit, *since)),
            Wish::Task(id) => self.task(whose, ask, id),
            Wish::UpdateTask(id) => self.task(whose, ask, id).map(|_| Fields::new()),
            Wish::CancelTask(id) => self.cancel_task(whose, ask, id),
            _ => Err(ask.wrong(404, code::METHOD, "There is no such method.")),
        }
    }

    /// Reads what stands at an address. It is a call of the function behind it, with the same rights,
    /// limits and lines in the log.
    fn read(&self, whose: Whose<'_>, ask: &Ask, uri: &str) -> Result<Fields, Wrong> {
        let Whose { core, view, .. } = whose;
        let mut contents = Vec::new();
        let guide = uri
            .strip_prefix(SCHEME)
            .and_then(|path| path.strip_prefix("guide/"));
        if let Some(guide) = guide.and_then(|group| view.guide(group)) {
            contents.push(json!({ "uri": uri, "mimeType": "text/plain", "text": guide }));
        } else {
            let found = view.resources().find(|one| one.uri() == uri);
            let found = found.and_then(|one| Some((one, view.function(one.needs.first()?)?)));
            let (found, function) = found.ok_or_else(|| {
                let wrong = ask.wrong(200, code::PARAMS, "There is no such resource.");
                wrong.with(json!({ "uri": uri }))
            })?;
            let input = data::from_data(found.what.input.clone());
            let told = self.call(
                core,
                whose.runner,
                view,
                whose.visitor,
                whose.usage,
                (&function.called, &input, None),
                whose.is_gone,
            );
            let broken = |text| ask.wrong(200, code::BROKEN, text);
            let mut told = told.map_err(broken)?;
            if let Some(number) = told.job.filter(|_| told.asks.is_none()) {
                // Nobody asks for an address a second time to hear what became of it.
                let is_wanted = || !(whose.is_gone)();
                let id = &whose.visitor.id;
                let job = self.jobs.wait(number, id, PATIENCE, true, &is_wanted);
                if let Some(State::Ended(_, end)) = job.map(|job| job.state) {
                    told = end;
                }
            }
            if told.is_error || told.job.is_some() {
                return Err(broken(told.data.map_or(told.text, |data| data.to_string())));
            }
            if let Some(picture) = &told.picture {
                let blob = base64(&picture.bytes);
                contents.push(json!({ "uri": uri, "mimeType": picture.kind, "blob": blob }));
            }
            let text = told.data.unwrap_or_default().to_string();
            contents.push(json!({ "uri": uri, "mimeType": "application/json", "text": text }));
        }
        let mut result = fields(json!({ "contents": contents }));
        if ask.era == Era::Modern {
            // It is another one with each look.
            result.append(&mut fields(json!({ "ttlMs": 0, "cacheScope": "private" })));
        }
        Ok(result)
    }

    /// Answers what has happened of one kind.
    fn poll(
        &self,
        whose: Whose<'_>,
        ask: &Ask,
        name: &str,
        (after, limit, since): (Option<u64>, Option<u64>, Option<u64>),
    ) -> Result<Fields, Wrong> {
        let Whose { core, view, .. } = whose;
        let Some(kind) = view.kind(name) else {
            let wrong = ask.wrong(200, code::UNKNOWN, "There is no such kind of event.");
            return Err(wrong.with(json!({ "kind": "event" })));
        };
        let kinds = [kind.name.clone()];
        self.follow(whose.runner, &kinds);
        let sees_private = view.rights.sees_private();
        let news = self.events.news(&Wanted {
            id: &whose.visitor.id,
            sees_private,
            kinds: &kinds,
            after,
            limit: usize::try_from(limit.unwrap_or(MOST_EVENTS).clamp(1, MOST_EVENTS)).unwrap_or(1),
            bytes: core.settings.get().answers.size_kb * 700,
        });
        let all = news.events.len();
        // To leave one out would tell its time.
        let is_new =
            |at: u64| since.is_none_or(|since| at * 1000 >= now() * 1000 - since.min(now() * 1000));
        let new = news.events.into_iter();
        let new = new.filter(|(_, event)| event.hides_time && !sees_private || is_new(event.at));
        let new: Vec<_> = told_events(core, view, new).collect();
        if !new.is_empty() && kind.what.foreign {
            whose.usage.has_read_foreign(Instant::now());
        }
        let is_cut = new.len() < all;
        let events = new.into_iter().map(|event| {
            json!({
                "eventId": event.number.to_string(),
                "name": event.kind,
                "timestamp": if event.time.contains('T') {
                    event.time
                } else {
                    format!("{}T00:00:00Z", event.time)
                },
                "data": event.fields,
            })
        });
        Ok(fields(json!({
            "events": events.collect::<Vec<_>>(),
            "cursor": news.last.to_string(),
            "truncated": news.missed || is_cut,
            "hasMore": news.is_more,
            "nextPollMs": AGAIN_MS,
        })))
    }
}

/// Takes a request that is no call. Programs ask for events all the time, each kind for itself, and
/// how far their tasks are, so that has a limit of its own and leaves the others alone.
pub(super) fn take(core: &Core, view: &View, usage: &Usage, ask: &Ask) -> Result<(), Wrong> {
    let taken = match &ask.wish {
        Wish::Call { .. } => Ok(()),
        Wish::Poll { .. } | Wish::Task(_) if view.is_lifted(Lock::Limits) => Ok(()),
        Wish::Poll { .. } | Wish::Task(_) => {
            usage.poll(&core.settings.get().limits, Instant::now())
        }
        _ => other(core, view, usage),
    };
    taken.map_err(|full| ask.wrong(429, code::REQUEST, full.why()))
}
