//! A call of an agent, carried out by another plugin: what it says, in our words, and work that goes
//! on there followed to its end.

use std::time::Duration;

use soulkit_api::Fault;
use soulkit_api::tools::{Answer, By, End, Follow, json};
use soulkit_server::sdk::data;
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Done, Stop};

use super::Foreign;

/// How soon a plugin is asked for the first time how far its work is, and how often at most.
const PAUSES: [Duration; 2] = [Duration::from_millis(100), Duration::from_secs(1)];
/// How many times in a row it may give no answer.
const SILENT: u32 = 10;

impl Foreign {
    /// Calls the function and waits for its end, on the thread of the call.
    pub fn run(&self, plugin: &str, call: &Call<'_>) -> Result<Done, Stop> {
        let by = By {
            agent: Some(call.view.key.name.clone()),
            confirmed: call.is_confirmed,
            preview: call.is_preview,
        };
        let input = call.input.clone();
        match self.call(plugin, &call.function.tool.name, input, by.clone()) {
            Ok(Answer::Done(data)) => Ok(json::from_data(data).into()),
            Ok(Answer::Ask(text)) => Err(Stop::Ask(text.into())),
            Ok(Answer::Order(order)) => self.follow(plugin, call, &order, &by),
            Err(fault) if fault.is_unclear() => Err(Stop::Unclear(fault.to_string())),
            Err(fault @ (Fault::Refused(_) | Fault::Missing(_))) => {
                Err(Stop::Refused(fault.to_string()))
            }
            Err(fault) => Err(Stop::Failed(fault.to_string())),
        }
    }

    /// Asks again and again how far the work is, and tells the plugin once it shall stop.
    fn follow(&self, plugin: &str, call: &Call<'_>, order: &str, by: &By) -> Result<Done, Stop> {
        let [mut pause, most] = PAUSES;
        let mut silent = 0;
        loop {
            self.pause(pause);
            pause = (pause * 2).min(most);
            let wanted = call.go_on();
            let follow = Follow {
                order: order.to_owned(),
                cancel: wanted.is_err(),
            };
            let progress = self.ask_how_far(plugin, follow, by.clone());
            if call.gate.is_over() {
                let what = "SoulMCP has stopped, and does not hear any more what came of it";
                return Err(Stop::Unclear(what.to_owned()));
            }
            let progress = match progress {
                Ok(progress) => progress,
                Err(fault @ (Fault::Refused(_) | Fault::Missing(_))) => {
                    return Err(Stop::Unclear(format!("{plugin} has lost it: {fault}")));
                }
                Err(fault) => {
                    silent += 1;
                    if silent >= SILENT {
                        return Err(Stop::Unclear(format!(
                            "{plugin} does not say more: {fault}"
                        )));
                    }
                    continue;
                }
            };
            silent = 0;
            let text = progress.text.unwrap_or_default();
            match progress.end {
                None => call.is_at(progress.share, &text),
                Some(End::Done) => {
                    let answer = progress.answer.unwrap_or_else(|| data!({}));
                    return Ok(json::from_data(answer).into());
                }
                // A word a later version may have is no success.
                Some(_) if text.is_empty() => return wanted.and(Err(Stop::Failed(FAILED.into()))),
                Some(_) => {
                    return Err(Stop::Failed(format!(
                        "{}. {FAILED}",
                        text.trim_end_matches('.')
                    )));
                }
            }
        }
    }
}

const FAILED: &str = "It has not ended well, and a part may have happened.";
