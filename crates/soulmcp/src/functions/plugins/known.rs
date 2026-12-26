//! What the server tells of its plugins, and what becomes of one that is switched.

use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use soulkit_server::sdk::calls::PluginKind;
use soulkit_server::sdk::plugins::{self, ChangeEnd, ChangeResult, PluginInfo};
use soulkit_server::sdk::{Error, ErrorCode, plugin_id};
use soulmcp_core::files::package::Form;
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::told::Stop;

use super::super::tick::{Awake, failed};

/// How long the server may take until it has switched a plugin. One in Java can load for a while.
const PATIENCE: Duration = Duration::from_mins(2);
/// Letters of an id or a name.
const MOST_NAME: usize = 100;

/// All plugins the server knows, whether they run or not. `None` on a server that does not tell.
pub fn known() -> Result<Option<Vec<PluginInfo>>, Stop> {
    match plugins::all() {
        Ok(all) => Ok(Some(all)),
        Err(error) if error.code() == ErrorCode::Unsupported => Ok(None),
        Err(error) => Err(failed(error)),
    }
}

/// What a plugin is made for.
pub fn form(plugin: &PluginInfo) -> Form {
    match plugin.kind {
        PluginKind::Sandboxed => Form::Wasm,
        PluginKind::Hosted => Form::Java,
        _ => Form::Native,
    }
}

/// A name in one line, for people and agents.
pub fn named(name: &str) -> String {
    hide::line(name, MOST_NAME)
}

/// The one plugin an agent means by its key, id or name.
pub fn find(wanted: &str) -> Result<PluginInfo, Stop> {
    let all = known()?.ok_or_else(|| {
        Stop::refused("This server is too old: it lets no plugin switch another one.")
    })?;
    if let Some(one) = all.iter().find(|one| one.key == wanted) {
        return Ok(one.clone());
    }
    let is_meant = |one: &PluginInfo| {
        one.id.eq_ignore_ascii_case(wanted) || one.name.eq_ignore_ascii_case(wanted)
    };
    let mut meant = all.into_iter().filter(is_meant);
    match (meant.next(), meant.next()) {
        (Some(one), None) => Ok(one),
        (Some(one), Some(other)) => Err(Stop::Refused(format!(
            "Several plugins are called {}. Write its key, such as {} or {}.",
            named(wanted),
            named(&one.key),
            named(&other.key)
        ))),
        (None, _) => Err(Stop::Refused(format!(
            "There is no plugin {}. plugins.list has all of them.",
            named(wanted)
        ))),
    }
}

/// Whether it is SoulMCP, which nobody switches from here.
pub fn is_ours(plugin: &PluginInfo) -> bool {
    plugin.kind == PluginKind::Native && plugin_id().is_ok_and(|own| own == plugin.id)
}

/// Asks the server for a change of a plugin, and waits until it has ended.
pub fn change(
    call: &Call<'_>,
    doing: &str,
    ask: impl FnOnce(Box<dyn FnOnce(ChangeEnd) + Send>) -> soulkit_server::sdk::Result<()>,
) -> Result<ChangeEnd, Stop> {
    // It happens between two ticks, and an empty server may pause.
    let _awake = Awake::hold()?;
    let (sender, ended) = channel();
    ask(Box::new(move |end| {
        // Nobody waits any more if this fails.
        let _ = sender.send(end);
    }))
    .map_err(refused)?;
    let begun = Instant::now();
    let end = loop {
        match ended.recv_timeout(Duration::from_millis(500)) {
            Ok(end) => break end,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Stop::Unclear(
                    "The server has not said how it ended. plugins.list tells how it is."
                        .to_owned(),
                ));
            }
            Err(RecvTimeoutError::Timeout) => {
                let seconds = begun.elapsed().as_secs();
                call.is_at(None, &format!("{doing}, for {seconds} s"));
                if !call.is_wanted() || begun.elapsed() > PATIENCE {
                    return Err(Stop::Unclear(
                        "The server is still at it, and nobody can stop it. plugins.list tells later \
                         how it has ended."
                            .to_owned(),
                    ));
                }
            }
        }
    };
    if end.result == ChangeResult::Failed {
        let why = hide::line(&call.view.hide().text(&end.text), 500);
        return Err(Stop::Failed(format!("The server has not done it: {why}")));
    }
    Ok(end)
}

/// What the server says at once instead of doing it.
fn refused(error: Error) -> Stop {
    match error.code() {
        ErrorCode::Denied => Stop::refused(
            "The server does not allow it: commands.blocked in its soulshale.toml has the command for \
             that.",
        ),
        ErrorCode::Unsupported => Stop::refused(
            "This server cannot do that: it is too old, or nothing on it runs plugins in Java.",
        ),
        _ => failed(error),
    }
}

/// What the server says beside the end, for the agent.
pub fn note(call: &Call<'_>, end: &ChangeEnd) -> Option<String> {
    let text = hide::line(&call.view.hide().text(&end.text), 500);
    (!text.is_empty()).then_some(text)
}
