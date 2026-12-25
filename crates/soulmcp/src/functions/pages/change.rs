use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::pages::Edit;
use soulmcp_core::told::{Question, Stop};

use super::super::{Own, Reply};
use super::Desk;
use super::apply::{Ready, Wish};
use super::read::{Item, item};

record! {
    /// What to change. All of it happens, or nothing.
    pub struct Input {
        /// The plugin.
        plugin: String,
        /// The changes, up to 100.
        changes: Vec<Edit>,
    }
}

record! {
    /// What was done.
    pub struct Answer {
        /// What would happen, for a preview.
        would: Option<String>,
        /// The values that were changed, as they are now. A new object has the name it has got.
        now: Vec<Item>,
        /// Whether it is on the disk. It counts in any case.
        saved: bool = false,
        /// If it is not: name it in pages.saved.
        id: Option<String>,
        /// What else you should know.
        note: Option<String>,
        /// The number for undo.run.
        undo: Option<u64>,
    }
}

pub struct Change;

fn ready(desk: &Desk<'_>, input: &Input) -> Result<Ready, Stop> {
    let edits = input.changes.iter().cloned().map(Wish::Edit);
    Ready::new(desk, &input.plugin, edits.collect())
}

impl Own for Change {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Changes settings and contents on the pages of a plugin: other values (set), entries of \
            lists such as members (add, take), a new object (make) or none any more (remove). Name each \
            value as you have seen it in from: if somebody has changed it meanwhile, nothing happens and \
            you are told. Put changes that belong together into one call. A person is asked first about \
            what can give power over the server.";
        Tool::change("pages.change", text)
            .title("Change a page")
            .long()
            .preview()
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        ready(&Desk::open(call)?, input)?.asks()
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let desk = Desk::open(call)?;
        let ready = ready(&desk, &input)?;
        let mut answer = Answer {
            would: None,
            now: Vec::new(),
            saved: false,
            id: None,
            note: None,
            undo: None,
        };
        if call.is_preview {
            answer.would = Some(ready.question().to_string());
            return Ok(answer.into());
        }
        call.still_fits(&ready.question())?;
        let done = ready.run(&desk)?;
        let world = |name: &str| desk.world(name);
        let mut eyes = desk.eyes(&world);
        for changed in done.changed {
            let Some(site) = done.sites.get(&changed.page) else {
                continue;
            };
            let (mut now, is_foreign) = item(site, &mut eyes, &changed.values, None);
            if is_foreign {
                call.reads_foreign();
            }
            now.object = changed.object;
            now.version = changed.version.map(|version| version.to_string());
            answer.now.push(now);
        }
        answer.saved = done.saved;
        answer.id = (!done.saved).then_some(done.id);
        answer.note = (!done.notes.is_empty()).then(|| done.notes.join("; "));
        answer.undo = call.undo();
        Ok(answer.into())
    }
}
