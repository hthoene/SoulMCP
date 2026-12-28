use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::files::mask::has_sections;
use soulmcp_core::files::rules::{is_of_player, is_program};
use soulmcp_core::files::{Kind, Place, Rules, Spot};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::{Own, Reply, undo};
use super::change::rename;
use super::{guarded, may_guarded, rules, version, wrong};

record! {
    /// What goes where.
    pub struct Input {
        /// The file or folder by its path.
        from: String,
        /// Its new path with its name. Folders that are missing are made; nothing may be there yet.
        to: String,
    }
}

record! {
    /// What has happened, or would happen.
    pub struct Answer {
        /// Where it was.
        from: String,
        /// Where it is.
        to: String,
        /// The number for undo.run.
        undo: Option<u64>,
    }
}

pub struct Move;

fn plan(call: &Call<'_>, input: &Input) -> Result<(Place, Place), Stop> {
    let rules = rules(call)?;
    let from = rules.there(&input.from, false).map_err(wrong)?;
    rules.may_move(&from).map_err(wrong)?;
    let to = rules.find(&input.to, false).map_err(wrong)?;
    // Out of a pack undo.run could not bring it back.
    rules.may_fill(&from).map_err(wrong)?;
    rules.may_fill(&to).map_err(wrong)?;
    if to.about.is_some() {
        return Err(Stop::Refused(format!(
            "There is something at {} already. Give the whole new path with its name.",
            to.shown
        )));
    }
    if from.is(Kind::Folder) && to.path().starts_with(from.path()) {
        return Err(Stop::refused("A folder cannot go into itself."));
    }
    if [&from, &to]
        .iter()
        .any(|place| rules.settings(place).is_some())
        && !may_guarded(call)
    {
        guarded(&["the settings of the server as a whole".to_owned()])?;
    }
    is_no_trick(call, &rules, &from, &to)?;
    Ok((from, to))
}

/// Refuses what would open by another name or place what is closed here.
fn is_no_trick(call: &Call<'_>, rules: &Rules, from: &Place, to: &Place) -> Result<(), Stop> {
    let is_file = !from.is(Kind::Folder);
    if is_file && is_program(&to.name) && !is_program(&from.name) {
        return Err(Stop::refused(
            "This name would make a program of it. plugins.install puts plugins where they belong.",
        ));
    }
    let path = rules.server.path().join("plugins");
    let plugins = Spot::of(&path);
    let is_in = |place: &Place| match &plugins {
        Some(plugins) => place.is_in(plugins),
        None => place.path().starts_with(&path),
    };
    // Another name in the same folder puts nothing in, except for a folder that is one for plugins.
    let is_renamed = from.path().parent() == to.path().parent() && (is_file || to.name != "wasm");
    let may_install = || call.is_by_person() || call.view.function("plugins.install").is_some();
    if (is_program(&from.name) || !is_file)
        && is_in(to)
        && !(is_in(from) && is_renamed)
        && !may_install()
    {
        return Err(Stop::refused(
            "This could put in a plugin, for which your key would need soulmcp.function.plugins.install.",
        ));
    }
    if is_file && !rules.sees_secrets && has_sections(&from.name) != has_sections(&to.name) {
        return Err(Stop::refused(
            "With this name secrets in it could not be told from the rest any more. Keep the end of the \
             name.",
        ));
    }
    let hides = |place: &Place| is_of_player(&place.name);
    if hides(from) && !hides(to) && !call.view.rights.sees_private() {
        return Err(Stop::refused(
            "A file of a player keeps their id in its name.",
        ));
    }
    Ok(())
}

fn question(from: &Place, to: &Place) -> Question {
    let about = from.about.as_ref().map(version).unwrap_or_default();
    let question = Question::from(format!("Move {} to {}.", from.shown, to.shown));
    question.with_facts([format!("{} {about}", from.shown)])
}

impl Own for Move {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Moves or renames a file or folder. Nothing is written over. undo.run \
            moves it back. A person has to agree.";
        Tool::danger("files.move", text)
            .title("Move a file or folder")
            .preview()
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let (from, to) = plan(call, input)?;
        Ok(Some(question(&from, &to)))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (from, to) = plan(call, &input)?;
        call.still_fits(&question(&from, &to))?;
        let mut answer = Answer {
            from: from.shown.clone(),
            to: to.shown.clone(),
            undo: None,
        };
        if !call.is_preview {
            let back = Input {
                from: to.shown.clone(),
                to: from.shown.clone(),
            };
            let new = New {
                about: format!("{} was moved to {}.", from.shown, to.shown),
                how: undo::again("files.move", back),
                kept_bytes: None,
            };
            answer.undo = Some(rename(call, new, &from, to)?);
        }
        Ok(answer.into())
    }
}
