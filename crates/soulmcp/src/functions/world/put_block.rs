use std::fs;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::nbt::{Compound, Nbt};
use soulkit_server::sdk::{BlockPos, BlockState, ErrorCode, World, WorldMut, plugins, raw};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::places::{find, is_inside, plain};
use super::super::tick::{failed, in_chunk};
use super::super::undo::{self, BLOCK_DATA};
use super::super::voice::clean;
use super::super::{Own, Reply};

/// Lines of a sign, and letters in each.
const LINES: usize = 4;
const LETTERS: usize = 80;
/// Blocks that run commands or place others, which need rights of their own.
const NEVER: [&str; 7] = [
    "command_block",
    "chain_command_block",
    "repeating_command_block",
    "structure_block",
    "jigsaw",
    "test_block",
    "test_instance_block",
];
/// Plugins that know whose a place is, which none of them tells us yet.
const OWNERS: [&str; 2] = ["soulguard", "soulplots"];

record! {
    /// Which block to put where.
    pub struct Input {
        /// The world; without it the main world.
        world: Option<String>,
        /// Where.
        position: BlockPos,
        /// The block, with properties if they matter: `chest[facing=north]`, `air` to take one away.
        block: String,
        /// If it is a sign: up to four lines of text.
        text: Option<Vec<String>>,
    }
}

record! {
    /// What has changed.
    pub struct Answer {
        /// The world.
        world: String,
        /// Where.
        position: BlockPos,
        /// What was there.
        before: String,
        /// What is there now.
        block: String,
        /// The number with which undo.run brings the old block back, with what it held.
        undo: Option<u64>,
    }
}

pub struct PutBlock;

/// A block with what it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// The block with its properties, as the server writes it.
    pub block: String,
    /// The data of the block entity as binary NBT; empty without one.
    pub data: Vec<u8>,
}

fn now(
    world: &WorldMut<'_>,
    ctx: &soulkit_server::sdk::Ctx<'_>,
    at: BlockPos,
) -> Result<State, Stop> {
    let block = world.block(at).and_then(BlockState::text).map_err(failed)?;
    let data = match raw::blocks::entity_nbt_bytes(ctx, world.world().0, at) {
        Ok(data) => data,
        Err(error) if error.code() == ErrorCode::NotFound => Vec::new(),
        Err(error) => return Err(failed(error)),
    };
    Ok(State { block, data })
}

/// What is at a place now.
pub fn seen(call: &Call<'_>, world: World, at: BlockPos) -> Result<State, Stop> {
    in_chunk(call, world, at, move |ctx, world| now(world, ctx, at))
}

/// Puts a block where `before` is, and nothing if something else is there by now: what it holds
/// is in one place only. Answers what is there afterwards.
fn put(
    call: &Call<'_>,
    world: World,
    at: BlockPos,
    before: State,
    new: State,
) -> Result<State, Stop> {
    in_chunk(call, world, at, move |ctx, world| {
        if now(world, ctx, at)? != before {
            let why = "The block has changed this very moment. Nothing was done; look at it again.";
            return Err(Stop::refused(why));
        }
        let state = BlockState::parse(&new.block).map_err(failed)?;
        let data = if new.data.is_empty() {
            Compound::new()
        } else {
            // The server refuses data that say where they belong.
            let mut data = Compound::from_bytes(&new.data).map_err(failed)?;
            for name in ["id", "x", "y", "z"] {
                data.remove(name);
            }
            data
        };
        let is_put = world.set_block_with_data(at, state, &data);
        if !is_put.map_err(failed)? {
            let why = "The server does not take this block with what it holds. Nothing was done.";
            return Err(Stop::Failed(why.to_owned()));
        }
        now(world, ctx, at)
    })
}

/// Puts a block in the place of `before`, which can be taken back. Answers the number for that and
/// what is there now.
pub fn swap(
    call: &Call<'_>,
    (world, name): (World, &str),
    at: BlockPos,
    before: State,
    new: State,
) -> Result<(u64, State), Stop> {
    let place = format!("{} {} {} in {name}", at.x, at.y, at.z);
    let held = before.data.len();
    let about = format!(
        "At {place} {} became {}.",
        plain(&before.block),
        plain(&new.block)
    );
    let kept = call.can_undo(New {
        about,
        how: undo::block(name, at, &before, &new.block),
        kept_bytes: (held > 0).then(|| u64::try_from(held).unwrap_or(u64::MAX)),
    })?;
    let mut blocks = call.blocks()?;
    if let Some(blocks) = &mut blocks {
        blocks.are(0);
    }
    if held > 0 {
        let written = fs::write(kept.folder().join(BLOCK_DATA), &before.data);
        written.map_err(|error| Stop::Failed(format!("Nothing has happened: {error}.")))?;
    }
    let folder = kept.folder();
    match put(call, world, at, before, new) {
        Ok(now) => {
            if let Some(blocks) = &mut blocks {
                blocks.are(1);
            }
            Ok((kept.has_happened(), now))
        }
        Err(why) => {
            // An entry with something in its folder counts as one that has happened.
            let _ = fs::remove_file(folder.join(BLOCK_DATA));
            Err(why)
        }
    }
}

/// The state a text means, and whether it can hold lines of text.
fn wanted(input: &Input) -> Result<State, Stop> {
    let text = input.block.trim().to_lowercase().replace(' ', "_");
    let state = BlockState::parse(&text).map_err(|error| {
        Stop::Refused(format!(
            "{} is no block: {error}. game.lookup finds blocks and their properties.",
            input.block.trim()
        ))
    })?;
    let block = state.text().map_err(failed)?;
    let kind = plain(block.split('[').next().unwrap_or_default());
    if NEVER.contains(&kind.as_str()) {
        return Err(Stop::Refused(format!(
            "No agent places {kind}: it does things that need rights of their own."
        )));
    }
    let Some(lines) = &input.text else {
        return Ok(State {
            block,
            data: Vec::new(),
        });
    };
    if !kind.ends_with("_sign") {
        return Err(Stop::Refused(format!("{kind} is no sign and has no text.")));
    }
    if lines.len() > LINES {
        return Err(Stop::Refused(format!("A sign has {LINES} lines.")));
    }
    let clean = |line: &String| match line.trim() {
        "" => Ok(String::new()),
        line => clean(line, "A line", LETTERS),
    };
    let mut lines = lines.iter().map(clean).collect::<Result<Vec<_>, _>>()?;
    lines.resize(LINES, String::new());
    let lines: Vec<_> = lines.into_iter().map(Nbt::from).collect();
    // The server takes only whole data.
    let front = Compound::new()
        .with("messages", lines)
        .with("color", "black")
        .with("has_glowing_text", false);
    let data = Compound::new().with("front_text", front).to_bytes();
    Ok(State { block, data })
}

/// Whether places here can belong to somebody, which we cannot ask yet.
fn has_owners() -> Result<bool, Stop> {
    let running = plugins().map_err(failed)?;
    Ok(running.iter().any(|(id, _)| OWNERS.contains(&id.as_str())))
}

impl Own for PutBlock {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Puts a single block at a position, such as a chest or a sign with text, or air. undo.run \
            brings back what it was.";
        Tool::change("world.put-block", text)
            .title("Put at a position")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let at = input.position;
        is_inside(world, at)?;
        call.keeps_to_area(&name, [at.x, at.y, at.z])?;
        let new = wanted(input)?;
        let text = format!(
            "Put {} at {} {} {} in {name}.",
            plain(&new.block),
            at.x,
            at.y,
            at.z
        );
        let words = input.text.iter().flatten().cloned().collect::<Vec<_>>();
        let question = Question::from(text).with_words(&words.join(" / "));
        if has_owners()? {
            let text = format!(
                "{} SoulMCP does not know whether this place belongs to somebody.",
                question.text
            );
            return Err(Stop::Ask(Question { text, ..question }));
        }
        Ok(Some(question))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let (at, new) = (input.position, wanted(&input)?);
        call.keeps_to_area(&name, [at.x, at.y, at.z])?;
        let before = seen(call, world, at)?;
        let was = plain(&before.block);
        if before.block == new.block && new.data.is_empty() {
            return Err(Stop::Refused(format!("There is {was} already.")));
        }
        let (undo, now) = swap(call, (world, &name), at, before, new)?;
        let answer = Answer {
            world: name,
            position: at,
            before: was,
            block: plain(&now.block),
            undo: Some(undo),
        };
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_gets_four_clean_lines() {
        let line = |text: &str| clean(text, "A line", LETTERS).unwrap();
        assert_eq!(line("§cHi\u{202e}\nthere"), "cHi there");
    }
}
