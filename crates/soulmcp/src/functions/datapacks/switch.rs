use std::collections::BTreeSet;
use std::fmt::Write as _;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{PackChange, PackPlace, PackProblem, data_dir, warn};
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
    AT_START, FILE, Pack, RELOADS, also_in_others, asked, effects, for_start, id, left_out,
    may_change, name_of, shown,
};
use super::reload::{End, alone, check, on, run, told};

record! {
    /// Which pack.
    pub struct Input {
        /// The pack by its name, from datapacks.list. Only those of the folder, `file/<name>`.
        pack: String,
        /// Whether it shall be on.
        on: bool,
        /// Switched on it counts right before this one in the order; without a place it comes last
        /// and replaces what is the same in all others.
        before: Option<String>,
        /// The same right after this one. With both, `after` counts if the one for `before` is off.
        after: Option<String>,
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
        /// What of it counts only from the next start of the server on, if anything.
        from_next_start: Option<String>,
        /// What the server has left out of any pack that is on, and why. None of it is in this one if
        /// that was switched on.
        left_out: Vec<String> = Vec::new(),
        /// The number for undo.run.
        undo: Option<u64>,
    }
}

pub struct Switch;

/// Where a pack comes in the order, by the full name of another one that is on.
#[derive(Debug)]
enum Place {
    Before(String),
    After(String),
}

impl Place {
    /// The place that is asked for, if any, among those that are on.
    fn of(input: &Input, on: &[String]) -> Result<Option<Self>, Stop> {
        let is_on = |name: &&String| on.contains(name);
        let (before, after) = (input.before.as_ref(), input.after.as_ref());
        if let Some(before) = before.filter(is_on) {
            return Ok(Some(Self::Before(before.clone())));
        }
        if let Some(after) = after.filter(is_on) {
            return Ok(Some(Self::After(after.clone())));
        }
        let missing: Vec<_> = before
            .into_iter()
            .chain(after)
            .map(|name| in_words(name))
            .collect();
        if missing.is_empty() {
            return Ok(None);
        }
        Err(Stop::Refused(format!(
            "Nothing has happened: the place in the order is gone, since {} is not on. datapacks.list has \
             the order. datapacks.switch can switch the pack on at another place, or last without one.",
            missing.join(" or ")
        )))
    }

    fn as_sdk(&self) -> PackPlace<'_> {
        match self {
            Self::Before(name) => PackPlace::Before(name),
            Self::After(name) => PackPlace::After(name),
        }
    }

    /// For a question.
    fn words(&self) -> String {
        let (how, name) = match self {
            Self::Before(name) => ("before", name),
            Self::After(name) => ("after", name),
        };
        format!(
            " It comes right {how} the data pack {} in the order.",
            in_words(name)
        )
    }
}

/// The full name of a pack, which others may have given it.
fn in_words(name: &str) -> String {
    shown(&hide::line(name.strip_prefix(FILE).unwrap_or(name), 100))
}

/// All that is known before it happens.
struct Plan {
    name: String,
    /// Where it shall come, if not last.
    place: Option<Place>,
    /// The packs before and behind it now, for the way back.
    beside: (Option<String>, Option<String>),
    /// The pack, if it is switched on.
    pack: Option<Pack>,
    /// Whether some of it is only read at a start.
    is_for_start: bool,
    question: Question,
}

/// Looks whether an agent may switch a pack on: all in it has to be what it could have written.
/// Answers what a person has to know of it.
fn look_into(call: &Call<'_>, commands: &Commands, pack: &Pack) -> Result<String, Stop> {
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
                "{} is nothing an agent can look into. {person}",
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
    Ok(says)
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
    let at = |place: Option<usize>| place.and_then(|place| all.get(place)).cloned();
    let beside = (
        at(place.and_then(|place| place.checked_sub(1))),
        at(place.map(|place| place + 1)),
    );
    if !input.on {
        // It can be a zip file, too: little of it is needed.
        let is_for_start = Pack::look(name).is_ok_and(|pack| for_start(pack.files.keys()));
        let text = format!(
            "Switch off the data pack {}. Other packs may need what is in it.{} {RELOADS}",
            shown(name),
            at_start(is_for_start)
        );
        return Ok(Plan {
            place: None,
            question: Question::from(text).with_facts([format!("{full} on")]),
            name: name.to_owned(),
            beside,
            pack: None,
            is_for_start,
        });
    }
    let place = Place::of(input, &all)?;
    let pack = Pack::look(name)?;
    let says = look_into(call, &commands, &pack)?;
    let is_for_start = for_start(pack.files.keys());
    let text = format!(
        "Switch on the data pack {} with {} files.{}{says}{} {RELOADS}",
        pack.shown(),
        pack.files.len(),
        place.as_ref().map(Place::words).unwrap_or_default(),
        at_start(is_for_start)
    );
    Ok(Plan {
        name: name.to_owned(),
        question: asked(text, &pack).with_facts([format!("{place:?}")]),
        place,
        beside,
        is_for_start,
        pack: Some(pack),
    })
}

/// What a question adds for a pack with such files.
fn at_start(is_for_start: bool) -> String {
    if is_for_start {
        format!(" {AT_START}")
    } else {
        String::new()
    }
}

impl Own for Switch {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Switches a data pack on or off, and loads all of them anew. One is switched on only if all \
            in it is what datapacks.write could have written. The server checks it first, which takes some \
            seconds, and with a mistake nothing changes and you are told the file and why; preview does the \
            same check. Dimensions, biomes and the like come and go with the next start. A person has to \
            agree each time.";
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
            from_next_start: plan.is_for_start.then(|| AT_START.to_owned()),
            left_out: Vec::new(),
            undo: None,
        };
        let change = if input.on {
            let place = plan.place.as_ref().map(Place::as_sdk);
            place.map_or(PackChange::Enable(&full), |place| {
                PackChange::EnableAt(&full, place)
            })
        } else {
            PackChange::Disable(&full)
        };
        let is_own = |problem: &PackProblem| input.on && problem.pack == full;
        check(call, change, is_own)?;
        if call.is_preview {
            return Ok(answer.into());
        }
        // Somebody may have been at it since it was looked at.
        if let Some(pack) = &plan.pack
            && Pack::look(&plan.name)?.fact() != pack.fact()
        {
            return Err(Stop::Refused(format!(
                "Nothing has happened: the data pack {} has changed just now. Look at it again.",
                plan.name
            )));
        }
        let what = if input.on { "on" } else { "off" };
        let back = Input {
            pack: plan.name.clone(),
            on: !input.on,
            before: plan.beside.1.clone(),
            after: plan.beside.0.clone(),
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
        let end = run(call, change);
        if matches!(end, Ok(End::Unclear(_))) && call.gate.is_over() {
            // The next start looks after it.
            return Err(Stop::Unclear(
                "The server is stopping. Nobody knows whether the pack counts.".to_owned(),
            ));
        }
        let mut undo_it = false;
        let done = match end {
            Err(stop) => Err(stop),
            Ok(End::Counts(problems)) => {
                undo_it = problems.iter().any(is_own);
                if undo_it {
                    Err(Stop::Failed(format!(
                        "The server cannot read all of {}, so it is off again. {}",
                        plan.name,
                        told(call, problems.iter().filter(|problem| is_own(problem)))
                    )))
                } else {
                    answer.left_out = left_out(call, &problems);
                    Ok(())
                }
            }
            Ok(End::Fails(why)) => Err(Stop::Failed(format!(
                "Nothing has changed: the server cannot load the data packs that way. {why}"
            ))),
            Ok(End::Unclear(why)) => Err(Stop::Unclear(format!(
                "Whether it is {what} is not known: {why}. datapacks.list tells it."
            ))),
        };
        if undo_it && !matches!(run(call, PackChange::Disable(&full)), Ok(End::Counts(_))) {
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
