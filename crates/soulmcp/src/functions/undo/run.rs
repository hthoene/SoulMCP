use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::node::FUNCTION;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::Undo;

use super::super::{Own, Reply};
use super::{WAYS, Way};

record! {
    /// What to take back.
    pub struct Input {
        /// Its number: `undo` in the answer to what you have done, or from undo.list.
        number: u64,
    }
}

record! {
    /// What was taken back.
    pub struct Answer {
        /// What had been done, and is no more.
        undone: String,
        /// The number with which undo.run does it once more; missing if that is not possible.
        undo: Option<u64>,
        /// What else you should know.
        note: Option<String>,
    }
}

pub struct Run;

impl Own for Run {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Takes back something you have done, such as a deleted world or a changed game \
            rule, by its number. What others have changed since then in the same place is lost.";
        Tool::change("undo.run", text)
            .title("Take something back")
            .long()
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let (undo, way) = find(call, input.number)?;
        let take_back = |question: Option<Question>| {
            let Question { text, words, facts } = question.unwrap_or_default();
            let text = format!("Take back: {} {text}", undo.new.about);
            let text = text.trim_end().to_owned();
            Question { text, words, facts }
        };
        match (way.check)(call, &undo.new.how.data) {
            Ok(question) => Ok(Some(take_back(question))),
            Err(Stop::Ask(question)) => Err(Stop::Ask(take_back(Some(question)))),
            Err(stop) => Err(stop),
        }
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (undo, way) = find(call, input.number)?;
        let undos = &call.gate.undos;
        let taken = undos.take(undo.number);
        taken.ok_or_else(|| Stop::refused("Somebody takes it back already."))?;
        let mut taken = Taken {
            call,
            number: undo.number,
            is_undone: false,
        };
        let note = (way.back)(call, &undo, &undo.new.how.data)?;
        taken.is_undone = true;
        drop(taken);
        let answer = Answer {
            undone: undo.new.about,
            undo: call.undo(),
            note,
        };
        Ok(answer.into())
    }
}

/// What can be taken back with this number by whoever calls, and how.
fn find(call: &Call<'_>, number: u64) -> Result<(Undo, &'static Way), Stop> {
    let undos = &call.gate.undos;
    // That of another key is as unknown as one that does not exist.
    let is_own = |id: &str| call.is_by_person() || call.id == id;
    let known = undos.get(number).filter(|undo| is_own(&undo.id));
    let undo = known.ok_or_else(|| {
        let why = "There is nothing of yours with this number that can be taken back. undo.list \
            shows what there is.";
        Stop::refused(why)
    })?;
    // Whoever has lost the function should not reach through its undo what it changes.
    if call.view.function(&undo.function).is_none() {
        let right = format!("{FUNCTION}{}", undo.function);
        let why = format!("Your key does not have the right {right} any more.");
        return Err(Stop::Refused(why));
    }
    let mut ways = WAYS.iter();
    let way = ways.find(|way| way.kind == undo.new.how.kind);
    let way = way.ok_or_else(|| {
        Stop::refused("This version of SoulMCP does not know how to take it back.")
    })?;
    Ok((undo, way))
}

/// An entry that is being taken back. Whatever happens, nobody waits for it for ever.
struct Taken<'a> {
    call: &'a Call<'a>,
    number: u64,
    is_undone: bool,
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        let undos = &self.call.gate.undos;
        if self.is_undone {
            undos.undone(self.number);
        } else {
            undos.not_undone(self.number);
        }
    }
}
