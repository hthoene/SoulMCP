use std::collections::BTreeMap;

use soulkit_api::tools::Tool;
use soulkit_api::{record, words};
use soulkit_server::sdk::plugins;
use soulmcp_core::files::package::Form;
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::told::Stop;

use super::super::log::last;
use super::super::tick::failed;
use super::super::worlds::extra::server;
use super::super::{Own, Reply};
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
        /// The server does not tell whether it runs, as with all in Java and WebAssembly.
        Unknown = "unknown",
    }
}

record! {
    /// A plugin.
    pub struct Plugin {
        /// Its id or name.
        id: String,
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
        /// What is wrong with it: with its file, or the last warning of the log that names it.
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

impl Own for List {
    type Input = ();
    type Output = Answer;

    fn tool() -> Tool {
        let text = "All plugins with version, kind and state, and why one has failed, as far as the log \
            tells. Of plugins in Java and WebAssembly the server does not tell whether they run; \
            log.read may.";
        Tool::read("plugins.list", text).title("List the plugins")
    }

    fn run(call: &Call<'_>, (): ()) -> Result<Reply<Answer>, Stop> {
        let server = server()?;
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
