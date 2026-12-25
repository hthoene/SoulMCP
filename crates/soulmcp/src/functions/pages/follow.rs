//! What became of a change or a pressed button. It is asked for once and never again: if nobody knows
//! whether it has happened, only its order is asked for.

use std::time::Duration;

use soulkit_api::panel::{End, Order, Outcome, Reader};
use soulkit_api::{Fault, Reason, Refused, Value};
use soulmcp_core::hide::line;
use soulmcp_core::pages::without;
use soulmcp_core::told::Stop;

use super::{Desk, MOST, why};

/// How soon a plugin is asked for the first time how far it is, and how often at most.
const PAUSES: [Duration; 2] = [Duration::from_millis(50), Duration::from_secs(1)];
/// How long it is waited for the disk before the agent is told that it is not there yet.
const DISK: Duration = Duration::from_secs(5);
/// How many times in a row a plugin may give no answer.
const SILENT: u32 = 5;

/// How it has ended.
pub enum Came<T> {
    /// It is in force.
    Done {
        /// What was done.
        done: T,
        /// Whether it is on the disk.
        saved: bool,
        /// Why it is not.
        note: Option<String>,
    },
    /// Nothing has happened: the plugin wants a person to agree to this.
    Ask(String),
}

/// Why it is not done.
pub enum Not {
    /// Nothing has happened: the plugin has said no.
    Refused(Refused),
    /// Nothing has happened, for another reason.
    Nothing(Fault),
    /// All of it or a part may have happened.
    Unclear(String),
}

/// A request that is on its way.
pub struct Way<'a> {
    pub desk: &'a Desk<'a>,
    pub plugin: &'a str,
    /// What the request is called.
    pub id: &'a str,
    /// What was in it that nobody shall read.
    pub secrets: &'a [String],
}

impl Way<'_> {
    fn reader(&self) -> Reader<'static> {
        self.desk.reader(self.plugin)
    }

    /// Follows a request to its end.
    pub fn end<T: Value>(&self, sent: Result<Outcome<T>, Fault>) -> Result<Came<T>, Not> {
        match sent {
            Ok(Outcome::Done { done, saved, .. }) => Ok(self.saved(done, saved)),
            Ok(Outcome::Ask(text)) => Ok(Came::Ask(text)),
            Ok(Outcome::Order(id)) => self.follow(&id),
            Err(Fault::Refused(refused)) => Err(Not::Refused(refused)),
            Err(fault) if !fault.is_unclear() => Err(Not::Nothing(fault)),
            _ => self.follow(self.id),
        }
    }

    /// Waits a little until what is done is on the disk.
    fn saved<T>(&self, done: T, mut saved: bool) -> Came<T> {
        let [mut pause, most] = PAUSES;
        let mut waited = Duration::ZERO;
        let mut note = None;
        while !saved && waited < DISK && self.desk.call.is_wanted() {
            self.desk.owners.pause(pause);
            waited += pause;
            pause = (pause * 2).min(most);
            let Ok(progress) = self.reader().order(Order::new(self.id)) else {
                break;
            };
            note = progress.text.map(|text| self.clean(&text));
            match progress.end {
                None => {}
                Some(End::Done) => saved = true,
                Some(_) => break,
            }
        }
        let note = note.filter(|_| !saved);
        Came::Done { done, saved, note }
    }

    fn clean(&self, text: &str) -> String {
        line(&without(text, self.secrets), MOST)
    }

    fn follow<T: Value>(&self, id: &str) -> Result<Came<T>, Not> {
        let [mut pause, most] = PAUSES;
        let mut silent = 0;
        loop {
            self.desk.owners.pause(pause);
            pause = (pause * 2).min(most);
            let mut order = Order::new(id);
            order.cancel = !self.desk.call.is_wanted();
            let progress = match self.reader().order(order) {
                Ok(progress) => progress,
                Err(Fault::Refused(refused)) if refused.reason == Reason::NotFound => {
                    return Err(Not::Unclear(
                        "the plugin does not know it any more".to_owned(),
                    ));
                }
                Err(fault) => {
                    silent += 1;
                    if silent >= SILENT || self.desk.call.gate.is_over() {
                        return Err(Not::Unclear(self.clean(&why(self.plugin, &fault))));
                    }
                    continue;
                }
            };
            silent = 0;
            let text = progress
                .text
                .map(|text| self.clean(&text))
                .unwrap_or_default();
            let Some(end) = progress.end else {
                self.desk.call.is_at(progress.share, &text);
                continue;
            };
            let answer = progress.answer.map(|answer| Outcome::<T>::read(Ok(answer)));
            return match (end, answer) {
                (_, Some(Err(Fault::Refused(refused)))) => Err(Not::Refused(refused)),
                (End::Refused, _) => Err(Not::Refused(Refused::new(Reason::Invalid, text))),
                (End::Done, Some(Ok(Outcome::Done { done, .. }))) => Ok(Came::Done {
                    done,
                    saved: true,
                    note: None,
                }),
                (End::Unsaved, Some(Ok(Outcome::Done { done, .. }))) => Ok(Came::Done {
                    done,
                    saved: false,
                    note: Some(text),
                }),
                (End::Done, _) => Err(Not::Unclear(
                    "it has ended well, but the plugin does not say what it has done".to_owned(),
                )),
                _ if text.is_empty() => Err(Not::Unclear("it has not ended well".to_owned())),
                _ => Err(Not::Unclear(text)),
            };
        }
    }
}

/// What the agent is told if nobody knows what has happened.
pub fn unclear(what: &str) -> Stop {
    Stop::Unclear(format!(
        "It may have happened, or a part of it: {}. Do not repeat it: read with pages.read what it is \
         now, and compare.",
        what.trim_end_matches('.')
    ))
}
