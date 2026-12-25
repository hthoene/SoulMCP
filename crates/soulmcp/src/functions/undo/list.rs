use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::time;
use soulmcp_core::told::Stop;
use soulmcp_core::undo::{Undo, Undos};

use super::super::{Own, Reply};

record! {
    /// Which part of the list.
    pub struct Input {
        /// How many, up to 100.
        limit: u32 = 20,
        /// Only older ones than this number: `next` of the answer before.
        after: Option<u64>,
    }
}

record! {
    /// Something that can be taken back.
    pub struct One {
        /// The number for undo.run.
        number: u64,
        /// What you have done.
        about: String,
        /// The function.
        function: String,
        /// When it was.
        at: String,
        /// Until when it can be taken back. Something large goes earlier if its room is needed.
        until: String,
        /// Megabytes that are kept for it.
        size_mb: Option<u64>,
    }
}

record! {
    /// What can be taken back.
    pub struct Answer {
        /// How much there is in all.
        total: u32,
        /// The newest first.
        undos: Vec<One>,
        /// If there is more: what to give as `after` for it.
        next: Option<u64>,
    }
}

pub struct List;

impl Own for List {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "What you have done here and can take back, the newest first. undo.run does it. \
            Plugins that build have an undo of their own.";
        Tool::read("undo.list", text).title("Own changes")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let own = (!call.is_by_person()).then_some(call.id);
        let mut undos = call.gate.undos.list(own);
        let total = u32::try_from(undos.len()).unwrap_or(u32::MAX);
        undos.retain(|undo| input.after.is_none_or(|after| undo.number < after));
        let limit = input.limit.clamp(1, 100) as usize;
        let is_more = undos.len() > limit;
        undos.truncate(limit);
        let settings = call.settings();
        let one = |undo: Undo| One {
            number: undo.number,
            at: time::text(undo.at),
            until: time::text(Undos::ends(&undo, &settings.undo)),
            about: undo.new.about,
            function: undo.function,
            size_mb: undo.new.kept_bytes.map(|bytes| bytes.div_ceil(1_000_000)),
        };
        let undos: Vec<_> = undos.into_iter().map(one).collect();
        let next = undos.last().filter(|_| is_more).map(|last| last.number);
        Ok(Answer { total, undos, next }.into())
    }
}
