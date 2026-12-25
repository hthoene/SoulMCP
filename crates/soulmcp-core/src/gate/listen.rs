//! Tells programs that a list of theirs is another one now.

use std::io;
use std::sync::Arc;
use std::time::Instant;

use serde_json::Value;

use super::{Gate, KEEP_ALIVE, Visitor, Way, beside, is_short};
use crate::core::Core;
use crate::doors;
use crate::protocol::{Ask, List, modern};
use crate::view::View;

/// What a program sees now, as far as its stream tells of it.
struct Seen {
    view: Arc<View>,
    is_short: bool,
    /// The lists it hears of. That of the functions is long, so it is not written for this.
    lists: Vec<(List, Vec<Value>)>,
}

impl Seen {
    fn of(view: Arc<View>, is_short: bool, hears: &[List]) -> Self {
        let written = |list| match list {
            List::Functions => Vec::new(),
            List::Prompts => beside::prompts(&view),
            List::Resources => beside::resources(&view),
            List::Kinds => beside::kinds(&view),
        };
        let lists = hears.iter().map(|list| (*list, written(*list))).collect();
        Self {
            view,
            is_short,
            lists,
        }
    }

    /// The lists that are others than before.
    fn others(&self, before: &Self) -> Vec<List> {
        let (was, is) = (
            (&*before.view, before.is_short),
            (&*self.view, self.is_short),
        );
        let both = self.lists.iter().zip(&before.lists);
        let others = both.filter(|((list, now), (_, then))| match list {
            List::Functions => !doors::is_same_list(was, is),
            _ => now != then,
        });
        others.map(|((list, _), _)| *list).collect()
    }
}

impl Gate {
    /// Tells an agent of changes until one of the two has enough.
    pub(super) fn listen(
        &self,
        core: &Core,
        visitor: &Visitor,
        ask: &Ask,
        hears: &[List],
        client: Option<&str>,
        way: &mut dyn Way,
    ) -> io::Result<()> {
        let usage = self.usage(&visitor.id);
        let lists = || {
            let view = core.view(&visitor.id)?;
            let is_short = is_short(core, &view, &usage, client);
            Some(Seen::of(view, is_short, hears))
        };
        // Always read before anything is looked at, and both before the agent knows that we listen,
        // so that no change falls in between.
        let mut seen = core.changes();
        let mut known = lists();
        way.send(&modern::listens(&ask.id, hears))?;
        loop {
            if self.may_go_on(core, visitor).is_err() {
                return way.send(&ask.result(modern::stream_ends(&ask.id), &self.ours));
            }
            core.wait_change(seen, KEEP_ALIVE);
            if way.is_gone() {
                return Ok(());
            }
            let changes = core.changes();
            if changes == seen {
                usage.stays(client, Instant::now());
                way.keep_alive()?;
                continue;
            }
            seen = changes;
            let Some(now) = lists() else {
                continue;
            };
            let others = known.map_or_else(|| hears.to_vec(), |known| now.others(&known));
            known = Some(now);
            for list in others {
                way.send(&modern::changed(&ask.id, list))?;
            }
        }
    }
}
