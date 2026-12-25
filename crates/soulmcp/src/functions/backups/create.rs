use std::path::Path;
use std::time::Duration;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{raw, server_rule};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::operator::{Backup, State, backup, backups, wait};
use super::super::places::seen;
use super::super::tick::failed;
use super::super::{Own, Reply};

/// How long the server may take to begin.
const PATIENCE: Duration = Duration::from_secs(10);

record! {
    /// A backup that was made.
    pub struct Answer {
        /// Its name in the folder of the backups.
        backup: String,
        /// The worlds in it that your key may see.
        worlds: Vec<String>,
        /// What it holds.
        holds: String,
        /// What it does not hold, so that nobody relies on it.
        not_in_it: String,
        /// How long it stays.
        stays: String,
        /// Seconds it has taken.
        seconds: u64,
    }
}

pub struct Create;

fn runs(backup: &Backup) -> bool {
    backup.state == State::Runs
}

impl Own for Create {
    type Input = ();
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Makes a backup, a safety copy of all loaded worlds, now, while the server goes \
            on: buildings, chests and inventories. Plugins, their data and settings are not in it.";
        Tool::change("backups.create", text)
            .title("Make a backup")
            .long()
    }

    fn check(_: &Call<'_>, (): &()) -> Result<Option<Question>, Stop> {
        let text = "Make a backup of all worlds, without plugins and settings.";
        Ok(Some(text.into()))
    }

    fn run(call: &Call<'_>, (): ()) -> Result<Reply<Answer>, Stop> {
        // Not in `check`: the same call again gets the number of its own job.
        if let Some(backup) = backup().filter(runs) {
            return Err(Stop::Refused(format!(
                "Another backup runs already, for {} seconds. Call again when it is done.",
                backup.begun.elapsed().as_secs()
            )));
        }
        let worlds = seen(call).into_iter().map(|(_, name)| name).collect();
        let before = backups();
        raw::server::start_backup().map_err(failed)?;
        let own = || backup().filter(|backup| backup.number >= before);
        let own = wait(PATIENCE, own).ok_or_else(|| {
            Stop::refused(
                "The server has not begun a backup. Either it still copies the last one to another \
                 machine, or a plugin has said no; log.read says more.",
            )
        })?;
        let file = loop {
            let now = backup().filter(|now| now.number == own.number);
            match now.map(|now| now.state) {
                Some(State::Done(file)) => break file,
                Some(State::Failed) => {
                    let why = "The backup has failed, and there is none. log.read with the level \
                        error says why.";
                    return Err(Stop::Failed(why.to_owned()));
                }
                Some(State::Runs) | None => {}
            }
            // The server does not tell how much is left.
            let seconds = own.begun.elapsed().as_secs();
            call.is_at(None, &format!("the worlds are copied, for {seconds} s"));
            if !call.is_wanted() {
                let why = "The backup goes on: nobody can stop one. log.read says how it ends.";
                return Err(Stop::Unclear(why.to_owned()));
            }
            let ended = || backup().filter(|backup| !runs(backup));
            wait(Duration::from_secs(1), ended);
        };
        let seconds = own.begun.elapsed().as_secs();
        let name = Path::new(&file).file_name();
        let kept = server_rule("backup.keep").ok();
        let stays = match kept.as_deref() {
            Some("0") => "Until somebody deletes it.".to_owned(),
            Some(number) => format!(
                "Until there are {number} newer ones: the server deletes the oldest (backup.keep)."
            ),
            None => "Until the server deletes it as an old one (backup.keep).".to_owned(),
        };
        let answer = Answer {
            backup: name.map_or(file.clone(), |name| name.to_string_lossy().into_owned()),
            worlds,
            holds: "All loaded worlds as they are now: blocks, chests, animals, and of players \
                their inventories, places and progress."
                .to_owned(),
            not_in_it: "Plugins with their data and settings, the settings of the server, \
                operators, whitelist and bans, and maybe worlds that are not loaded."
                .to_owned(),
            stays,
            seconds,
        };
        Ok(answer.into())
    }
}
