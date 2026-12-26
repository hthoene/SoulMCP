use std::collections::BTreeSet;
use std::fmt::Write as _;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{data_dir, warn};
use soulmcp_core::commands::Commands;
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::packs::{Bounds, META, Part, Trial, has_more, text};
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::tick::failed;
use super::super::undo::again;
use super::super::{Own, Reply};
use super::change::{
    Pack, RELOADS, also_in_others, asked, effects, id, may_change, name_of, shown,
};
use super::reload::{End, alone, complaints, on, run};

record! {
    /// Which pack.
    pub struct Input {
        /// The pack by its name, from datapacks.list. Only those of the folder, `file/<name>`.
        pack: String,
        /// Whether it shall be on.
        on: bool,
        /// Switched on it counts right before this one in the order; without it, it comes last and
        /// replaces what is the same in all others.
        before: Option<String>,
    }
}

record! {
    /// What has happened, or would happen.
    pub struct Answer {
        /// The pack.
        pack: String,
        /// Whether it is on now.
        on: bool,
        /// Its number in the order, if it is on.
        order: Option<u32>,
        /// The number for undo.run.
        undo: Option<u64>,
    }
}

pub struct Switch;

/// All that is known before it happens.
struct Plan {
    name: String,
    /// The line for the server.
    line: String,
    /// The pack behind it now, for the way back.
    next: Option<String>,
    /// The ids in it, if it is switched on.
    ids: Vec<String>,
    /// Where it is, if it is a folder.
    pack: Option<Pack>,
    question: Question,
}

/// Looks whether an agent may switch a pack on: all in it has to be what it could have written.
fn look_into(
    call: &Call<'_>,
    commands: &Commands,
    pack: &Pack,
) -> Result<(Vec<String>, String), Stop> {
    let name = &pack.name;
    let no = |why: String| {
        Stop::Refused(format!(
            "Nothing has happened: {name} is not switched on by an agent. {why}"
        ))
    };
    let Some(folder) = &pack.folder else {
        return Err(Stop::Refused(format!(
            "There is no data pack {name}. datapacks.list shows what there is."
        )));
    };
    let meta = pack.meta().unwrap_or_default();
    if has_more(&meta) {
        return Err(no(format!(
            "Its {META} has more than a description and formats, such as filter or overlays. A person can \
             switch it on with /datapack."
        )));
    }
    let person = "A person can look at it and switch it on with /datapack.";
    let mut parts = Vec::new();
    // What lies beside the data is for people.
    for path in pack.files.keys().filter(|path| path.starts_with("data/")) {
        let part = Part::of(path).map_err(|_| {
            no(format!(
                "{} counts from the next start on only, or nobody can look into it. {person}",
                hide::line(path, 200)
            ))
        })?;
        parts.push((part, path));
    }
    let mut others = Vec::new();
    if !call.is_by_person() {
        let own: BTreeSet<_> = parts
            .iter()
            .filter_map(|(part, _)| match part {
                Part::Function(id) => Some(id.clone()),
                _ => None,
            })
            .collect();
        let settings = call.settings();
        let bounds = Bounds {
            commands,
            rights: &call.view.rights,
            settings: &settings.commands,
            asks: &settings.confirm.commands,
            own: &own,
        };
        for (part, path) in &parts {
            let text = text(folder, path);
            let text = text.map_err(|error| no(format!("{path}: {error}. {person}")))?;
            let checked = bounds.check(part, &text, None);
            checked.map_err(|why| no(format!("{path}: {why} {person}")))?;
            if let Some(effect) = part.effect(&text) {
                others.push(format!("{path} {effect}."));
            }
        }
    }
    let functions = parts
        .iter()
        .filter(|(part, _)| matches!(part, Part::Function(_)));
    let mut says = match functions.count() {
        0 => String::new(),
        count => format!(" Commands in functions run as the server ({count} of these files)."),
    };
    for (part, path) in &parts {
        if let Part::Tag {
            runs: Some(when), ..
        } = part
        {
            let _ = write!(says, " {path} has functions that run by themselves {when}.");
        }
    }
    let paths: Vec<_> = pack.files.keys().collect();
    others.extend(also_in_others(name, &paths)?);
    says.push_str(&effects(&others));
    let ids = parts.into_iter().filter_map(|(part, _)| match part {
        Part::Function(id) | Part::Json(id) | Part::Tag { id, .. } => Some(id),
        Part::Meta => None,
    });
    Ok((ids.collect(), says))
}

fn plan(call: &Call<'_>, input: &Input) -> Result<Plan, Stop> {
    let commands = may_change(call)?;
    let name = name_of(&input.pack)?;
    let (full, all) = (id(name), on()?);
    let place = all.iter().position(|one| *one == full);
    if place.is_some() == input.on {
        let how = if input.on { "on" } else { "off" };
        return Err(Stop::Refused(format!(
            "Nothing has happened: {name} is {how} already, or there is no such pack in the folder."
        )));
    }
    let next = place.and_then(|place| all.get(place + 1)).cloned();
    if !input.on {
        // It can be a zip file, too: nothing of it is needed.
        let text = format!(
            "Switch off the data pack {}. Other packs may need what is in it. {RELOADS}",
            shown(name)
        );
        return Ok(Plan {
            line: format!("datapack disable \"{full}\""),
            question: Question::from(text).with_facts([format!("{full} on")]),
            name: name.to_owned(),
            next,
            ids: Vec::new(),
            pack: None,
        });
    }
    let before = input.before.as_ref();
    if let Some(before) = before.filter(|before| !all.contains(before)) {
        return Err(Stop::Refused(format!(
            "Nothing has happened: no pack {} is on. datapacks.list has the full names.",
            hide::line(before, 100)
        )));
    }
    let is_plain = |name: &&String| !name.contains(['"', '\\']);
    let order = before.filter(is_plain);
    let order = order
        .map(|before| format!(" before \"{before}\""))
        .unwrap_or_default();
    let pack = Pack::look(name)?;
    let (ids, says) = look_into(call, &commands, &pack)?;
    let text = format!(
        "Switch on the data pack {} with {} files.{says} {RELOADS}",
        pack.shown(),
        pack.files.len()
    );
    Ok(Plan {
        name: name.to_owned(),
        line: format!("datapack enable \"{full}\"{order}"),
        next: None,
        ids,
        question: asked(text, &pack),
        pack: Some(pack),
    })
}

impl Own for Switch {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Switches a data pack on or off, and loads all of them anew. One is switched on only if all \
            in it is what datapacks.write could have written. If the server cannot read it, all is as \
            before. A person has to agree each time.";
        Tool::danger("datapacks.switch", text)
            .title("Switch a data pack on or off")
            .long()
            .preview()
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        Err(Stop::Ask(plan(call, input)?.question))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let _alone = (!call.is_preview).then(alone).transpose()?;
        let plan = plan(call, &input)?;
        call.still_fits(&plan.question)?;
        let full = id(&plan.name);
        let mut answer = Answer {
            pack: full.clone(),
            on: input.on,
            order: None,
            undo: None,
        };
        if call.is_preview {
            return Ok(answer.into());
        }
        let what = if input.on { "on" } else { "off" };
        let back = Input {
            pack: plan.name.clone(),
            on: !input.on,
            before: plan.next.clone(),
        };
        let kept = call.can_undo(New {
            about: format!("The data pack {} was switched {what}.", plan.name),
            how: again("datapacks.switch", back),
            kept_bytes: None,
        })?;
        // One that is on stays so in the files of the world, also if the server dies of it.
        let own = data_dir().map_err(failed)?;
        let trial = plan.pack.as_ref().map(|pack| Trial {
            pack: pack.path.clone(),
            kept: None,
            is_new: false,
            undo: None,
        });
        if let Some(trial) = &trial {
            trial
                .note(&own)
                .map_err(|error| Stop::Failed(format!("Nothing has happened: {error}.")))?;
        }
        let end = run(call, &plan.line);
        if matches!(end, Ok(End::Unclear(_))) && call.gate.is_over() {
            // The next start looks after it.
            return Err(Stop::Unclear(
                "The server is stopping. Nobody knows whether the pack counts.".to_owned(),
            ));
        }
        let mut undo_it = None;
        let done = match end {
            Err(stop) => Err(stop),
            Ok(End::Counts(lines)) => match complaints(call, &lines, &plan.ids) {
                Some(why) if input.on => {
                    undo_it = Some(format!("datapack disable \"{full}\""));
                    Err(why)
                }
                _ => Ok(()),
            }
            .map_err(|why| {
                Stop::Failed(format!(
                    "The server cannot read all of {}, so it is off again. {why}",
                    plan.name
                ))
            }),
            Ok(End::Fails(why)) => Err(Stop::Failed(format!(
                "Nothing has changed: the server cannot load the data packs that way. {why}"
            ))),
            Ok(End::Unclear(why)) => Err(Stop::Unclear(format!(
                "Whether it is {what} is not known: {why}. datapacks.list tells it."
            ))),
        };
        if let Some(line) = undo_it
            && !matches!(run(call, &line), Ok(End::Counts(_)))
        {
            warn!("the data pack {} should be off again and is not", plan.name);
        }
        if let Some(trial) = &trial
            && let Err(error) = trial.succeeds(&own)
        {
            warn!(
                "that the data pack {} works cannot be written down: {error}",
                plan.name
            );
        }
        done?;
        let place = on()?.iter().position(|one| *one == full);
        answer.order = place.and_then(|place| u32::try_from(place + 1).ok());
        answer.undo = Some(kept.has_happened());
        Ok(answer.into())
    }
}
