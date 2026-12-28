use std::ffi::OsStr;
use std::fmt::Write as _;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::plugins::{self, ChangeResult, PluginInfo, PluginState};
use soulmcp_core::files::Dir;
use soulmcp_core::files::package::sum_of;
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::worlds::extra::server;
use super::super::{Own, Reply};
use super::known::{change, find, form, is_ours, known, named, note};
use super::{on_disk, word};

record! {
    /// Which plugin.
    pub struct Input {
        /// Its id or name as in plugins.list, or its key, such as `java:Shop`, if several are called the
        /// same.
        plugin: String,
    }
}

record! {
    /// What has become of it.
    pub struct Answer {
        /// Its id or name.
        plugin: String,
        /// `running`, `off`, or `after-restart` if it runs only from the next start of the server on.
        state: String,
        /// What the server says about it.
        note: Option<String>,
    }
}

/// Switches a plugin on.
pub struct Enable;
/// Switches a plugin off.
pub struct Disable;

/// The plugins that run and say that they need this one.
fn needed_by(plugin: &PluginInfo) -> Result<Vec<String>, Stop> {
    let running: Vec<_> = known()?;
    let runs = |id: &str, of| {
        let mut running = running.iter();
        running.any(|one| one.id == id && form(one) == of && one.state == PluginState::Running)
    };
    let mut all: Vec<_> = on_disk(&server()?)
        .into_iter()
        .filter_map(|found| found.package.ok())
        .filter(|package| {
            let needs = |need: &String| *need == plugin.id || *need == plugin.name;
            package.needs.iter().any(needs) && runs(&package.id, package.form)
        })
        .map(|package| named(&package.id))
        .collect();
    all.sort_unstable();
    all.dedup();
    Ok(all)
}

/// The file of a plugin as it is now, for which a yes counts.
fn file(plugin: &PluginInfo) -> Result<String, Stop> {
    let path = server()?.join("plugins").join(&plugin.file);
    let (Some(folder), Some(name)) = (path.parent(), path.file_name().and_then(OsStr::to_str))
    else {
        return Ok("no file".to_owned());
    };
    let Ok((mut file, _)) = Dir::open(folder).and_then(|folder| folder.file(name)) else {
        return Ok("no file".to_owned());
    };
    let sum = sum_of(&mut file).map_err(|why| Stop::Refused(why.why()))?;
    Ok(format!("sha256 {sum}"))
}

/// The plugin, if there is something to do, and what a person is asked.
fn plan(input: &Input, on: bool) -> Result<(PluginInfo, Question), Stop> {
    let plugin = find(&input.plugin)?;
    if is_ours(&plugin) {
        return Err(Stop::refused(
            "No agent switches SoulMCP itself. A person does, on the console.",
        ));
    }
    let name = named(&plugin.id);
    let is_so = match plugin.state {
        PluginState::Starting => {
            return Err(Stop::Refused(format!(
                "{name} starts right now. Wait for it."
            )));
        }
        PluginState::Running => on,
        PluginState::Disabled => !on,
        _ => false,
    };
    if is_so {
        let state = if on { "runs" } else { "is off" };
        return Err(Stop::Refused(format!("{name} {state} already.")));
    }
    let kind = match word(form(&plugin)) {
        "native" => "a native plugin",
        "java" => "a plugin in Java",
        _ => "a plugin in WebAssembly",
    };
    let version = named(&plugin.version);
    let question = if on {
        let text = format!(
            "Switch on the plugin {name}, {kind}. It runs at once if it can, and after each restart."
        );
        Question::from(text).with_facts([format!("version {version}"), file(&plugin)?])
    } else {
        let mut text = format!(
            "Switch off the plugin {name}, {kind}. What it does or protects ends at once, and it stays \
             off after a restart until somebody switches it on again."
        );
        let needed_by = needed_by(&plugin)?;
        if !needed_by.is_empty() {
            let _ = write!(text, " These need it: {}.", needed_by.join(", "));
        }
        Question::from(text).with_facts(needed_by)
    };
    Ok((plugin, question))
}

fn turn(call: &Call<'_>, input: &Input, on: bool) -> Result<Reply<Answer>, Stop> {
    let (plugin, question) = plan(input, on)?;
    call.still_fits(&question)?;
    let doing = if on {
        "it is switched on"
    } else {
        "it is switched off"
    };
    let end = change(call, doing, |done| {
        plugins::set_enabled(&plugin.key, on, move |_, end| {
            done(end);
            Ok(())
        })
    })?;
    let state = match end.result {
        ChangeResult::Off => "off",
        ChangeResult::NextStart => "after-restart",
        _ => "running",
    };
    let answer = Answer {
        plugin: named(&plugin.id),
        state: state.to_owned(),
        note: note(call, &end),
    };
    Ok(answer.into())
}

impl Own for Enable {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Switches a plugin on that is off, has failed or has crashed, without a restart if \
            it can do that. A person has to agree.";
        Tool::danger("plugins.enable", text)
            .title("Switch a plugin on")
            .long()
    }

    fn check(_: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        Ok(Some(plan(input, true)?.1))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        turn(call, &input, true)
    }
}

impl Own for Disable {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Switches a plugin off at once and for good, until plugins.enable. What it protects \
            is open then. Plugins in Java that need it go off with it. Not for SoulMCP. A person has \
            to agree.";
        Tool::danger("plugins.disable", text)
            .title("Switch a plugin off")
            .long()
    }

    fn check(_: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        Ok(Some(plan(input, false)?.1))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        turn(call, &input, false)
    }
}
