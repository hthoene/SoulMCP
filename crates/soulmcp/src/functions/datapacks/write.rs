use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::packs::{Bounds, META, Part, build, is_plain_name};
use soulmcp_core::told::{Question, Stop};

use super::super::undo::room::{Room, day, until};
use super::super::{Own, Reply};
use super::change::{
    Change, Coming, Pack, also_in_others, asked, change, effects, id, may_change, name_of,
};

/// Files in one call.
const MOST: usize = 100;
/// Names that stand in the question.
const NAMED: usize = 12;

record! {
    /// A file of the pack.
    pub struct File {
        /// Its path in the pack: `pack.mcmeta`, `data/shop/function/open.mcfunction`,
        /// `data/minecraft/tags/function/load.json`.
        path: String,
        /// The whole new content. Without it the file goes.
        text: Option<String>,
    }
}

record! {
    /// The files to write.
    pub struct Input {
        /// The pack by its name, such as `shop`. A new one is made if there is none, and needs a
        /// `pack.mcmeta`.
        pack: String,
        /// All files that change, up to 100. They count together or not at all.
        files: Vec<File>,
    }
}

record! {
    /// What has happened, or would happen.
    pub struct Answer {
        /// The pack, as `/datapack` and datapacks.switch take it.
        pack: String,
        /// Whether it is new.
        is_new: bool = false,
        /// Whether it counts now. One that is off counts once it is switched on.
        on: bool,
        /// Each file with what has become of it: `new`, `changed` or `gone`.
        files: Vec<String>,
        /// Until when undo.run can bring the old version back. It goes earlier if its room is needed.
        kept_until: Option<String>,
        /// What was kept until now and goes for good, since its room is needed.
        gone_for_good: Vec<String> = Vec::new(),
        /// The number for undo.run.
        undo: Option<u64>,
    }
}

pub struct Write;

/// All that is known before it happens.
struct Plan {
    pack: Pack,
    changes: BTreeMap<String, Option<String>>,
    /// The files with what becomes of them.
    files: Vec<String>,
    /// The ids of what is written.
    ids: Vec<String>,
    /// How many functions come.
    functions: usize,
    /// What a person has to know of single files: what runs by itself or takes the place of others.
    says: Vec<String>,
    room: Room,
}

fn plan(call: &Call<'_>, input: &Input) -> Result<Plan, Stop> {
    let commands = may_change(call)?;
    let name = name_of(&input.pack)?;
    if name.to_ascii_lowercase().ends_with(".zip") {
        return Err(Stop::refused(
            "A pack that is a zip file cannot be changed here.",
        ));
    }
    let no = |why: String| Err(Stop::Refused(format!("Nothing has happened: {why}")));
    if input.files.is_empty() || input.files.len() > MOST {
        return no(format!("give 1 to {MOST} files."));
    }
    let pack = Pack::look(name)?;
    if !pack.is_there() && !is_plain_name(name) {
        return no(
            "a new pack is called with up to 64 letters a to z, digits, _, - and dots.".to_owned(),
        );
    }
    let (mut changes, mut files, mut ids) = (BTreeMap::new(), Vec::new(), Vec::new());
    let (mut parts, mut says, mut functions) = (Vec::new(), Vec::new(), 0);
    for File { path, text } in &input.files {
        let part =
            Part::of(path).map_err(|why| Stop::Refused(format!("Nothing has happened: {why}")))?;
        let is_there = pack.files.contains_key(path);
        let becomes = match (text, is_there) {
            (None, _) if part == Part::Meta => return no(format!("no pack is without {META}.")),
            (None, false) => return no(format!("there is no {path} in {name}.")),
            (None, true) => "gone",
            (Some(_), true) => "changed",
            (Some(_), false) => "new",
        };
        if changes.insert(path.clone(), text.clone()).is_some() {
            return no(format!("{path} is there twice."));
        }
        files.push(format!("{becomes} {path}"));
        if let Some(text) = text {
            if let Some(effect) = part.effect(text) {
                says.push(format!("{path} {effect}."));
            }
            if let Part::Tag {
                runs: Some(when), ..
            } = part
            {
                let runs = format!("{path} has functions that run by themselves {when}.");
                says.insert(0, runs);
            }
            functions += usize::from(matches!(part, Part::Function(_)));
            match &part {
                Part::Function(id) | Part::Json(id) | Part::Tag { id, .. } => ids.push(id.clone()),
                Part::Meta => {}
            }
        }
        parts.push((part, path, text));
    }
    if !pack.files.contains_key(META) && !changes.contains_key(META) {
        return no(format!(
            "a pack needs a {META}, such as {{\"pack\": {{\"description\": \"…\", \"min_format\": 129, \
             \"max_format\": 129}}}} with the format of this version of the game, which the command version \
             tells."
        ));
    }
    // A changed function can be one of those that run by themselves already.
    for path in pack.files.keys() {
        if let Ok(Part::Tag {
            runs: Some(when), ..
        }) = Part::of(path)
            && functions > 0
            && !changes.contains_key(path)
        {
            let runs = format!(
                "{path}, which is there already, has functions that run by themselves {when}."
            );
            says.insert(0, runs);
        }
    }
    let come = changes.iter().filter(|(_, text)| text.is_some());
    let come: Vec<_> = come.map(|(path, _)| path).collect();
    says.extend(also_in_others(name, &come)?);
    // Its own functions once all of this has come.
    let stay = pack
        .files
        .keys()
        .filter(|path| !changes.contains_key(*path));
    let come = changes.iter().filter(|(_, text)| text.is_some());
    let own = stay.chain(come.map(|(path, _)| path));
    let own: BTreeSet<_> = own
        .filter_map(|path| match Part::of(path) {
            Ok(Part::Function(id)) => Some(id),
            _ => None,
        })
        .collect();
    let settings = call.settings();
    let bounds = Bounds {
        commands: &commands,
        rights: &call.view.rights,
        settings: &settings.commands,
        asks: &settings.confirm.commands,
        own: &own,
    };
    let meta = pack.meta();
    for (part, path, text) in parts {
        if let Some(text) = text {
            let checked = bounds.check(&part, text, meta.as_deref());
            checked.map_err(|why| Stop::Refused(format!("Nothing has happened: {path}: {why}")))?;
        }
    }
    let room = if pack.is_there() {
        Room::new(call, &pack.name, pack.bytes)?
    } else {
        Room::default()
    };
    Ok(Plan {
        pack,
        changes,
        files,
        ids,
        functions,
        says,
        room,
    })
}

impl Plan {
    fn question(&self, call: &Call<'_>) -> Question {
        let Self { pack, files, .. } = self;
        let named = files.iter().take(NAMED).cloned().collect::<Vec<_>>();
        let mut named = named.join(", ");
        if files.len() > NAMED {
            let _ = write!(named, " and {} more", files.len() - NAMED);
        }
        let mut text = if pack.is_there() {
            format!(
                "Change the data pack {}: {named}. The old version is kept until {}.",
                pack.shown(),
                day(call)
            )
        } else {
            format!(
                "Make the data pack {}, which is on at once: {named}.",
                pack.name
            )
        };
        if self.functions > 0 {
            let _ = write!(
                text,
                " Commands in functions run as the server ({} of these files).",
                self.functions
            );
        }
        text.push_str(&effects(&self.says));
        text = format!("{text} {}", pack.effect());
        let words: Vec<_> = self.changes.iter().collect();
        let words = words
            .iter()
            .filter_map(|(path, text)| Some(format!("{path}: {}", text.as_ref()?)));
        let words = words.collect::<Vec<_>>().join(" ");
        self.room.ask(asked(text, pack).with_words(&words))
    }
}

impl Own for Write {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Writes files of a data pack: functions, tags, loot tables, recipes, advancements, \
            predicates, item modifiers. All in one call count together. The server reads them at once, and \
            if it cannot, all is as before and you are told why. A function may only have commands of the game \
            your key may run and nobody has to be asked about. A new pack is on at once. files.read shows \
            what is in a pack, in the folder datapacks of the main world. A person has to agree each time.";
        Tool::danger("datapacks.write", text)
            .title("Write files of a data pack")
            .long()
            .preview()
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        Err(Stop::Ask(plan(call, input)?.question(call)))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(call, &input)?;
        call.still_fits(&plan.question(call))?;
        let is_new = !plan.pack.is_there();
        let Plan {
            pack,
            changes,
            files,
            ids,
            room,
            ..
        } = plan;
        let counts = is_new || pack.is_on;
        let mut answer = Answer {
            pack: id(&pack.name),
            is_new,
            on: counts,
            files,
            kept_until: (!is_new).then(|| until(call)),
            gone_for_good: room.names(),
            undo: None,
        };
        if call.is_preview {
            return Ok(answer.into());
        }
        let bytes: usize = changes.values().flatten().map(String::len).sum();
        call.take_bytes(bytes as u64)?;
        let comes = Coming::new(|to| build(pack.folder.as_ref(), to, &changes))?;
        let about = if is_new {
            format!("The data pack {} was made.", pack.name)
        } else {
            format!("The data pack {} was changed.", pack.name)
        };
        answer.undo = Some(change(
            call,
            Change {
                about,
                pack: &pack,
                comes: Some(comes),
                counts,
                ids,
                named: room.numbers(),
            },
        )?);
        Ok(answer.into())
    }
}
