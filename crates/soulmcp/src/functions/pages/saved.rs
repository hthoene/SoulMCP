use soulkit_api::panel::{End, Order};
use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_api::{Fault, Reason};
use soulmcp_core::gate::Call;
use soulmcp_core::hide::line;
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};
use super::apply::prefix;
use super::{Desk, MOST, stop};

record! {
    /// Which change.
    pub struct Input {
        /// The plugin.
        plugin: String,
        /// The `id` in the answer of pages.change or pages.press.
        id: String,
    }
}

record! {
    /// What became of it.
    pub struct Answer {
        /// `saved`, `saving`, `not-saved`: it counts, but nobody tries any more to write it,
        /// `refused`: nothing has changed, `failed`: a part may have happened, or `unknown`: the plugin
        /// has forgotten it.
        state: String,
        /// What the plugin says of it.
        text: Option<String>,
    }
}

pub struct Saved;

impl Own for Saved {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Whether what you have changed on a page of a plugin is on the disk by now. Only for \
            an answer that says it is not.";
        Tool::read("pages.saved", text).title("Whether a change is saved")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let desk = Desk::open(call)?;
        desk.offer(&input.plugin)?;
        if !input.id.starts_with(&prefix(call)) || input.id.len() > 64 {
            return Err(Stop::refused("This is no id of a change of yours."));
        }
        let progress = desk.reader(&input.plugin).order(Order::new(input.id));
        let (state, text) = match progress {
            Err(Fault::Refused(refused)) if refused.reason == Reason::NotFound => ("unknown", None),
            Err(fault) => return Err(stop(&input.plugin, &fault)),
            Ok(progress) => {
                let state = match progress.end {
                    None => "saving",
                    Some(End::Done) => "saved",
                    Some(End::Unsaved) => "not-saved",
                    Some(End::Refused) => "refused",
                    Some(_) => "failed",
                };
                (state, progress.text)
            }
        };
        let answer = Answer {
            state: state.to_owned(),
            text: text.map(|text| line(&text, MOST)),
        };
        Ok(answer.into())
    }
}
