use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{data_dir, raw, server, server_rule};
use soulmcp_core::gate::{Call, now};
use soulmcp_core::hide::plain;
use soulmcp_core::restart::{Planned, Restarts, Worked};
use soulmcp_core::time;
use soulmcp_core::told::{Question, Stop};

use super::super::operator::{expect_plan, plan, plans, wait};
use super::super::tick::{between_ticks, failed};
use super::super::{Own, Reply};

/// Seconds players need at least to get out of a fight.
const SHORTEST: u32 = 10;
/// A day.
const LONGEST: u32 = 86_400;
/// Letters of a reason. It stands in one line of the chat.
const MOST_LETTERS: usize = 200;
/// How long the server may take to say that a restart is planned.
const PATIENCE: Duration = Duration::from_secs(10);

static KEPT: Mutex<Option<Restarts>> = Mutex::new(None);

record! {
    /// When, and why.
    pub struct Input {
        /// Seconds until then, 10 to 86400. Players see the countdown in the chat.
        seconds: u32 = 60,
        /// Why; players read it behind the countdown.
        reason: Option<String>,
        /// Call off the restart that is planned, whoever has planned it, instead of planning one.
        cancel: bool = false,
    }
}

record! {
    /// What was planned.
    pub struct Answer {
        /// When the server restarts; missing if the restart was called off.
        restarts: Option<String>,
        /// What happens now.
        hint: String,
    }
}

record! {
    /// A restart an agent has asked for, and that has worked.
    pub struct Last {
        /// The name of the key.
        by: String,
        /// The reason players have read.
        reason: Option<String>,
        /// When the server went.
        began: String,
        /// When it was back.
        back: String,
    }
}

pub struct Restart;

fn kept<T>(run: impl FnOnce(&mut Restarts) -> T) -> Option<T> {
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    kept.as_mut().map(run)
}

/// Reads what is known from before this start. `tick` is the one the server was in when the plugin
/// began. Touches a file.
pub fn begin(tick: u64) {
    if let Ok(folder) = data_dir() {
        let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        *kept = Some(Restarts::open(&folder, tick, now()));
    }
}

/// Forgets the planned one. Touches a file.
pub fn called_off() {
    // If that fails, a later restart is taken for this one, and only status tells of it.
    let _ = kept(|kept| kept.plan(None));
}

/// The last one that has worked.
pub fn last() -> Option<Last> {
    let last = kept(|kept| kept.last().cloned())??;
    let Worked {
        by,
        reason,
        due,
        back,
    } = last;
    Some(Last {
        by,
        reason: (!reason.is_empty()).then_some(reason),
        began: time::text(due),
        back: time::text(back),
    })
}

fn reason(input: &Input) -> String {
    let reason = input.reason.as_deref().unwrap_or_default().trim();
    plain(reason)
}

fn call_off() -> Result<Answer, Stop> {
    raw::server::cancel_restart().map_err(failed)?;
    let gone = wait(PATIENCE, || matches!(plan(), Ok(None)).then_some(()));
    gone.ok_or_else(|| {
        Stop::Unclear("The server has not said that the restart is called off.".to_owned())
    })?;
    Ok(Answer {
        restarts: None,
        hint: "The restart is called off, and players were told.".to_owned(),
    })
}

impl Own for Restart {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Restarts the server after a countdown that players see, or calls a planned \
            restart off with cancel. The connection breaks then; when the server is back, \
            last-restart in server.status says that it worked. What server.set has changed is as \
            before after it.";
        Tool::danger("server.restart", text).title("Restart the server")
    }

    fn check(_: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let planned = plan().map_err(failed)?;
        if planned.as_ref().is_some_and(|plan| plan.runs) {
            return Err(Stop::refused(
                "The server is stopping for a restart already.",
            ));
        }
        // Another one may be planned until somebody agrees, and they have not read of that.
        let fact = planned
            .iter()
            .map(|plan| format!("restart {}", plan.number));
        let fact = fact.collect::<Vec<_>>();
        let left = planned.map(|plan| plan.due.saturating_sub(now()));
        if input.cancel {
            let left = left.ok_or_else(|| Stop::refused("No restart is planned."))?;
            let text = format!("Call off the restart that is planned in {left} seconds.");
            return Ok(Some(Question::from(text).with_facts(fact)));
        }
        let seconds = input.seconds;
        if !(SHORTEST..=LONGEST).contains(&seconds) {
            return Err(Stop::Refused(format!(
                "seconds has to be from {SHORTEST} to {LONGEST}."
            )));
        }
        let reason = reason(input);
        if reason.chars().count() > MOST_LETTERS {
            return Err(Stop::Refused(format!(
                "The reason may have {MOST_LETTERS} letters: players read it in one line."
            )));
        }
        let mut text = vec![format!("Restart the server in {seconds} seconds.")];
        if let Some(left) = left {
            text.push(format!(
                "It replaces the restart that is planned in {left} seconds."
            ));
        }
        let online = server::stats().map_err(failed)?.online;
        text.push(format!("Players in the game: {online}."));
        if !reason.is_empty() {
            text.push("They read the reason below.".to_owned());
        }
        let question = Question::from(text.join(" ")).with_words(&reason);
        Ok(Some(question.with_facts(fact)))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        if input.cancel {
            return call_off().map(Reply::from);
        }
        let reason = reason(&input);
        let planned = Planned {
            by: call.view.key.name.clone(),
            reason: reason.clone(),
            due: now() + u64::from(input.seconds),
            tick: server::stats().map_err(failed)?.tick,
        };
        let noted = kept(|kept| kept.plan(Some(planned)));
        if let Some(Err(error)) = noted {
            return Err(Stop::Failed(format!(
                "Nothing has happened: it cannot be written down. {error}"
            )));
        }
        let before = plans();
        expect_plan();
        raw::server::schedule_restart(input.seconds, &reason).map_err(failed)?;
        // It is told of right before it counts, so what counts is there one tick later.
        let is_told = || (plans() > before).then_some(());
        let new = match wait(PATIENCE, is_told) {
            Some(()) => between_ticks(call, plan)?.map_err(failed)?,
            None => None,
        };
        let Some(new) = new else {
            called_off();
            let why = "No restart is planned: another plugin of the server has said no.";
            return Err(Stop::refused(why));
        };
        let is_kept = server_rule("restart.keep-players").is_ok_and(|rule| rule == "true");
        let players = if is_kept {
            "Players stay connected if the server can do that where it runs."
        } else {
            "Players are sent away, and the server comes back only if something starts it again, \
             such as its panel or a script."
        };
        let hint = format!(
            "{players} The connection to you breaks then. Call server.status a minute later: \
             last-restart says whether it worked."
        );
        let answer = Answer {
            restarts: Some(time::text(new.due)),
            hint,
        };
        Ok(answer.into())
    }
}
