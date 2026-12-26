use std::collections::BTreeMap;
use std::path::Path;

use soulkit_api::tools::Tool;
use soulkit_api::{record, words};
use soulkit_server::sdk::plugins;
use soulkit_server::sdk::plugins::{PluginInfo, PluginState};
use soulmcp_core::files::package::Form;
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::told::Stop;

use super::super::log::last;
use super::super::tick::failed;
use super::super::worlds::extra::server;
use super::super::{Own, Reply};
use super::known::{form, known, named};
use super::{FORMS, off, on_disk, word};

/// Letters of a line of the log.
const MOST_LETTERS: usize = 500;

words! {
    /// How a plugin is.
    pub enum State {
        /// It runs.
        Running = "running",
        /// It is switched off, and stays so.
        Off = "off",
        /// It is there and does not run, so something is wrong.
        Failed = "failed",
        /// Its file has come since the start. It counts from the next restart on.
        AfterRestart = "after-restart",
        /// It starts right now.
        Starting = "starting",
        /// The server does not tell whether it runs. Older ones do not of any in Java and WebAssembly.
        Unknown = "unknown",
    }
}

record! {
    /// A plugin.
    pub struct Plugin {
        /// Its id or name.
        id: String,
        /// What plugins.enable and plugins.disable also take, if several are called the same.
        key: Option<String>,
        /// The version that runs, or else that of the file.
        version: Option<String>,
        /// What it is made for: `native` for Soulshale, `java` for Paper and Spigot, or `wasm`.
        kind: Option<String>,
        /// How it is.
        state: State,
        /// Its file.
        file: Option<String>,
        /// The version that will run after the next restart, if its file is another one.
        next_version: Option<String>,
        /// What is wrong with it, as the server says, or the last warning of the log that names it.
        error: Option<String>,
    }
}

record! {
    /// The plugins of the server.
    pub struct Answer {
        /// All of them, by their ids.
        plugins: Vec<Plugin>,
    }
}

pub struct List;

/// Why one does not run: what the server says, or else the log.
fn why(call: &Call<'_>, id: &str, reason: &str) -> Option<String> {
    let reason = call.view.hide().text(reason);
    let reason = Some(reason).filter(|reason| !reason.trim().is_empty());
    let line = reason.or_else(|| last(call, id))?;
    Some(hide::line(&line, MOST_LETTERS))
}

/// The plugins as the server tells of them, with what lies in their folders beside them.
fn told(call: &Call<'_>, server: &Path, known: Vec<PluginInfo>) -> Answer {
    let mut found = on_disk(server);
    let mut all = Vec::new();
    for one in known {
        let form = form(&one);
        let at = found.iter().position(|found| {
            let is_it = |id: &String| *id == one.id;
            found.form == form
                && found
                    .package
                    .as_ref()
                    .is_ok_and(|package| is_it(&package.id))
                || !one.file.is_empty()
                    && Path::new("plugins").join(&one.file)
                        == Path::new(form.folder()).join(&found.name)
        });
        let file = at.map(|at| found.swap_remove(at));
        let state = match one.state {
            PluginState::Running => State::Running,
            PluginState::Disabled => State::Off,
            PluginState::Failed => State::Failed,
            PluginState::NextStart => State::AfterRestart,
            PluginState::Starting => State::Starting,
            _ => State::Unknown,
        };
        let version = hide::line(&one.version, 60);
        let next = file.as_ref().and_then(|file| file.package.as_ref().ok());
        let next = next.map(|package| hide::line(&package.version, 60));
        let shown = file.map(|file| format!("{}/{}", form.folder(), hide::line(&file.name, 200)));
        let is_failed = matches!(state, State::Failed);
        all.push(Plugin {
            id: named(&one.id),
            key: Some(named(&one.key)),
            next_version: next.filter(|next| *next != version && !version.is_empty()),
            version: Some(version).filter(|version| !version.is_empty()),
            kind: Some(word(form).to_owned()),
            file: shown.or_else(|| {
                let file = hide::line(&one.file, 200);
                (!file.is_empty()).then(|| format!("plugins/{file}"))
            }),
            // Of one that runs something else can have failed, such as its generator of worlds.
            error: if is_failed || !one.reason.is_empty() {
                why(call, &one.id, &one.reason)
            } else {
                None
            },
            state,
        });
    }
    // The server has not looked at these: they have come since, or are broken.
    all.extend(found.into_iter().map(|found| {
        let file = format!("{}/{}", found.form.folder(), hide::line(&found.name, 200));
        let kind = Some(word(found.form).to_owned());
        match found.package {
            Ok(package) => Plugin {
                id: named(&package.id),
                key: None,
                version: Some(hide::line(&package.version, 60)),
                kind,
                state: if found.is_new {
                    State::AfterRestart
                } else {
                    State::Failed
                },
                file: Some(file),
                next_version: None,
                error: (!found.is_new)
                    .then(|| why(call, &package.id, ""))
                    .flatten(),
            },
            Err(why) => Plugin {
                id: hide::line(&found.name, 200),
                key: None,
                version: None,
                kind,
                state: State::Failed,
                file: Some(file),
                next_version: None,
                error: Some(format!("The file cannot be read: {why}.")),
            },
        }
    }));
    all.sort_by_key(|plugin| plugin.id.to_lowercase());
    Answer { plugins: all }
}

impl Own for List {
    type Input = ();
    type Output = Answer;

    fn tool() -> Tool {
        let text = "All plugins with version, kind and state, and why one has failed. log.read may tell \
            more.";
        Tool::read("plugins.list", text).title("List the plugins")
    }

    fn run(call: &Call<'_>, (): ()) -> Result<Reply<Answer>, Stop> {
        let server = server()?;
        if let Some(known) = known()? {
            return Ok(told(call, &server, known).into());
        }
        let mut running: BTreeMap<_, _> = plugins().map_err(failed)?.into_iter().collect();
        let off: Vec<_> = FORMS
            .iter()
            .map(|form| (*form, off(&server, *form)))
            .collect();
        let mut all = Vec::new();
        for found in on_disk(&server) {
            let file = format!("{}/{}", found.form.folder(), hide::line(&found.name, 200));
            let kind = Some(word(found.form).to_owned());
            let package = match found.package {
                Ok(package) => package,
                Err(why) => {
                    all.push(Plugin {
                        key: None,
                        id: hide::line(&found.name, 200),
                        version: None,
                        kind,
                        state: State::Failed,
                        file: Some(file),
                        next_version: None,
                        error: Some(format!("The file cannot be read: {why}.")),
                    });
                    continue;
                }
            };
            let version = hide::line(&package.version, 60);
            let runs = if found.form == Form::Native {
                running.remove(&package.id)
            } else {
                None
            };
            let is_off = off
                .iter()
                .any(|(form, ids)| *form == found.form && ids.contains(&package.id));
            let state = if runs.is_some() {
                State::Running
            } else if is_off {
                State::Off
            } else if found.is_new {
                State::AfterRestart
            } else if found.form == Form::Native {
                State::Failed
            } else {
                State::Unknown
            };
            let is_other = runs.as_ref().is_some_and(|runs| *runs != version);
            all.push(Plugin {
                error: matches!(state, State::Failed)
                    .then(|| last(call, &package.id))
                    .flatten()
                    .map(|line| hide::line(&line, MOST_LETTERS)),
                id: package.id,
                key: None,
                next_version: is_other.then(|| version.clone()),
                version: Some(runs.unwrap_or(version)),
                kind,
                state,
                file: Some(file),
            });
        }
        // Those without a file here: from another folder, or taken away since the start.
        all.extend(running.into_iter().map(|(id, version)| Plugin {
            id,
            key: None,
            version: Some(version),
            kind: Some(word(Form::Native).to_owned()),
            state: State::Running,
            file: None,
            next_version: None,
            error: None,
        }));
        all.sort_by_key(|plugin| plugin.id.to_lowercase());
        Ok(Answer { plugins: all }.into())
    }
}
