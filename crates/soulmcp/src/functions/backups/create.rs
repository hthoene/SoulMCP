use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{World, data_dir, raw, server_rule, warn};
use soulmcp_core::backups::{Makers, folder, going, unnamed};
use soulmcp_core::gate::Call;
use soulmcp_core::lock::Lock;
use soulmcp_core::told::{Question, Stop};

use super::super::operator::{Backup, State, backup, backups, wait};
use super::super::places::seen;
use super::super::tick::failed;
use super::super::worlds::extra::{MAIN, server};
use super::super::{Own, Reply};

/// How long the server may take to begin.
const PATIENCE: Duration = Duration::from_secs(10);
/// How many backups the server keeps.
const KEPT: &str = "backup.keep";

/// When each key has begun its last backup, by the id of the key.
static LAST: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());

fn last() -> MutexGuard<'static, BTreeMap<String, Instant>> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner)
}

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

/// Refuses a second one right after the first.
fn too_soon(call: &Call<'_>) -> Result<(), Stop> {
    if call.view.is_lifted(Lock::Limits) {
        return Ok(());
    }
    let minutes = call.settings().limits.backup_minutes;
    let time = Duration::from_secs(60 * u64::from(minutes));
    let mut last = last();
    last.retain(|_, begun| begun.elapsed() < time);
    let Some(begun) = last.get(call.id) else {
        return Ok(());
    };
    let left = time.saturating_sub(begun.elapsed()).as_secs() + 1;
    Err(Stop::Refused(format!(
        "You have made a backup {} seconds ago, and there is one in {minutes} minutes for each key \
         (limits.backup-minutes). Again in {left} seconds.",
        begun.elapsed().as_secs()
    )))
}

/// The files of all backups without a name, the oldest first.
fn there() -> Result<Vec<String>, Stop> {
    let place = server_rule("backup.directory").unwrap_or_default();
    let main = World::find(MAIN).and_then(|world| world.folder());
    let main = main.map_err(failed)?;
    let main = main.rsplit(['/', '\\']).next().unwrap_or_default();
    unnamed(&folder(&server()?, &place), main)
        .map_err(|error| Stop::Failed(format!("The folder of the backups cannot be read: {error}")))
}

/// Which backups go for the new one, and whether one of them is not by this key.
fn pushed_out(call: &Call<'_>) -> Result<(Vec<String>, bool), Stop> {
    let kept = server_rule(KEPT).ok().and_then(|kept| kept.parse().ok());
    // Without an answer of the server the next one could push out any.
    let going = going(&there()?, kept.unwrap_or(1)).to_vec();
    let makers = Makers::open(&data_dir().map_err(failed)?);
    let is_strange = going.iter().any(|file| !makers.is_by(file, call.id));
    Ok((going, is_strange))
}

/// Writes down that this key has made it, so that it may push it out again.
fn note(call: &Call<'_>, file: &str) -> Result<(), Stop> {
    let mut makers = Makers::open(&data_dir().map_err(failed)?);
    let noted = makers.note(file, call.id, &there()?);
    noted.map_err(|error| Stop::Failed(error.to_string()))
}

impl Own for Create {
    type Input = ();
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Makes a backup, a safety copy of all loaded worlds, now, while the server goes \
            on: buildings, chests and inventories. Plugins, their data and settings are not in it. \
            The server keeps only the newest ones: a person has to agree if an old one goes that \
            you have not made.";
        Tool::change("backups.create", text)
            .title("Make a backup")
            .long()
    }

    fn check(call: &Call<'_>, (): &()) -> Result<Option<Question>, Stop> {
        let text = "Make a backup of all worlds, without plugins and settings.";
        if backup().is_some_and(|backup| runs(&backup)) {
            // The same call again gets the number of its own job.
            return Ok(Some(text.into()));
        }
        too_soon(call)?;
        let (going, is_strange) = pushed_out(call)?;
        let Some(oldest) = going.first() else {
            return Ok(Some(text.into()));
        };
        let more = match going.len() - 1 {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        let whose = if is_strange {
            ", not made with this key"
        } else {
            ""
        };
        let question = Question::from(format!(
            "{text} The server deletes its oldest backup for it: {oldest}{more}{whose} ({KEPT})."
        ));
        let question = question.with_facts(going);
        if is_strange {
            return Err(Stop::Ask(question));
        }
        Ok(Some(question))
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
        last().insert(call.id.to_owned(), own.begun);
        let file = loop {
            let now = backup().filter(|now| now.number == own.number);
            match now.map(|now| now.state) {
                Some(State::Done(file)) => break file,
                Some(State::Failed) => {
                    last().remove(call.id);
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
        let name = name.map_or(file.clone(), |name| name.to_string_lossy().into_owned());
        if let Err(stop) = note(call, &name) {
            // Then a person is asked before it goes.
            warn!(
                "who has made the backup {name} cannot be written down: {}",
                stop.why()
            );
        }
        let kept = server_rule(KEPT).ok();
        let stays = match kept.as_deref() {
            Some("0") => "Until somebody deletes it.".to_owned(),
            Some(number) => format!(
                "Until there are {number} newer ones: the server deletes the oldest (backup.keep)."
            ),
            None => "Until the server deletes it as an old one (backup.keep).".to_owned(),
        };
        let answer = Answer {
            backup: name,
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
