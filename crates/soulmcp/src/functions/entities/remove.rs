use std::collections::BTreeMap;
use std::fmt::Write as _;

use soulkit::uuid;
use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::data::mob_category;
use soulkit_server::sdk::abi::entities::{EntityInfo, prop, remove_list_flag};
use soulkit_server::sdk::nbt::{Compound, Nbt};
use soulkit_server::sdk::{BlockPos, Key, Uuid, World, raw, registry_entries};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::names::{Fit, fitting, meant};
use super::super::places::{find, plain};
use super::super::tick::{failed, look};
use super::super::undo::{self, keep};
use super::super::{Own, Reply};
use super::{PLAYER, all, place, within};

const REGISTRY: &str = "minecraft:entity_type";
const FURTHEST: u32 = 256;
/// Entities in one call.
const MOST: usize = 10_000;
/// Those that are looked at in one tick, and those that go in one.
const LOOKED_AT: usize = 500;
const BATCH: usize = 100;
/// About how many bytes are kept of one.
const BYTES: u64 = 1500;

record! {
    /// Which ones: a kind around a place, or single ones by their ids.
    pub struct Input {
        /// The world; without it the main world.
        world: Option<String>,
        /// The kind, such as `item` or `cow`, or `monster` for all monsters.
        kind: Option<String>,
        /// The middle.
        around: Option<BlockPos>,
        /// Blocks from the middle, up to 256.
        radius: u32 = 32,
        /// Instead of a kind: these ones, by the ids of entities.list.
        ids: Option<Vec<String>>,
        /// Whether those with a name and tame animals go as well. They stay otherwise.
        also_named: bool = false,
    }
}

record! {
    /// What is gone.
    pub struct Answer {
        /// The world.
        world: String,
        /// How many were removed.
        removed: u32,
        /// How many of each kind.
        kinds: BTreeMap<String, u32>,
        /// Those that fit, but have a name or are tame, and stayed.
        spared: u32,
        /// Those that fit, but are outside of the area of your key, and stayed.
        outside: u32 = 0,
        /// The number with which undo.run brings them back with all they carried.
        undo: Option<u64>,
    }
}

pub struct Remove;

struct Plan {
    world: World,
    name: String,
    /// Those that go, with their kind.
    going: Vec<(Uuid, String)>,
    /// Those of them that somebody has named or tamed.
    dear: Vec<Uuid>,
    spared: usize,
    outside: usize,
}

/// The kinds a word means.
fn kinds(word: &str) -> Result<Vec<String>, Stop> {
    if word
        .trim()
        .trim_end_matches('s')
        .eq_ignore_ascii_case("monster")
    {
        let mut all = registry_entries(REGISTRY).map_err(failed)?;
        all.retain(|id| {
            let kind = Key::of(id).and_then(|kind| raw::data::entity_type(kind.raw()));
            kind.is_ok_and(|kind| kind.category == mob_category::MONSTER)
        });
        return Ok(all);
    }
    // A word that fits several kinds would remove more than somebody thinks of.
    let exact = fitting(REGISTRY, word, Fit::Name)?;
    if !exact.is_empty() {
        return Ok(exact);
    }
    let similar: Vec<_> = meant(REGISTRY, word, "kind of entity")?;
    let similar: Vec<_> = similar.iter().take(12).map(|id| plain(id)).collect();
    Err(Stop::Refused(format!(
        "There is no kind of entity {word}. There is: {}.",
        similar.join(", ")
    )))
}

fn plan(call: &Call<'_>, input: &Input) -> Result<Plan, Stop> {
    let (world, name) = find(call, input.world.as_deref())?;
    let mut found = match (&input.ids, &input.kind, input.around) {
        (Some(ids), None, None) => {
            let ids = ids.iter().map(|id| {
                uuid::read(id).ok_or_else(|| Stop::Refused(format!("{id} is no id of an entity.")))
            });
            let ids = ids.collect::<Result<std::collections::HashSet<_>, _>>()?;
            let mut found = look(call, world, move |ctx, _| all(ctx, world))?;
            found.retain(|one| ids.contains(&one.uuid.to_u128()));
            found
        }
        (None, Some(kind), Some(around)) => {
            if !(1..=FURTHEST).contains(&input.radius) {
                let why = format!("radius has to be from 1 to {FURTHEST}.");
                return Err(Stop::Refused(why));
            }
            let kinds = kinds(kind)?;
            let kinds = kinds
                .iter()
                .filter_map(|kind| Some(Key::of(kind).ok()?.raw()));
            let kinds: Vec<_> = kinds.collect();
            let mut found = look(call, world, move |ctx, _| all(ctx, world))?;
            found.retain(|one| {
                kinds.contains(&one.kind) && within(one, around, f64::from(input.radius))
            });
            found
        }
        _ => {
            let why =
                "Give a kind and around, or ids alone: nothing is removed without saying what.";
            return Err(Stop::refused(why));
        }
    };
    let player = Key::of(PLAYER).map(Key::raw).unwrap_or_default();
    found.retain(|one| one.kind != player);
    let all = found.len();
    found.retain(|one| call.is_in_area(&name, place(one)));
    let outside = all - found.len();
    if found.len() > MOST {
        return Err(Stop::Refused(format!(
            "These are {} entities, and {MOST} are the most for one call. Take a smaller radius.",
            found.len()
        )));
    }
    let dear = dear(call, world, &found)?;
    let is_dear = |id: Uuid| dear.iter().any(|one| one.to_u128() == id.to_u128());
    let spared = if input.also_named { 0 } else { dear.len() };
    if !input.also_named {
        found.retain(|one| !is_dear(one.uuid));
    }
    if found.is_empty() {
        return Err(Stop::Refused(if outside > 0 && spared == 0 {
            format!("All {outside} that fit are outside of the area of your key.")
        } else if spared > 0 {
            format!("Only {spared} with a name or tame ones fit, which stay without also-named.")
        } else {
            "Nothing fits. Only loaded chunks have entities; entities.list shows them.".to_owned()
        }));
    }
    let name_of = |one: &EntityInfo| plain(&Key::from_raw(one.kind).name().unwrap_or_default());
    Ok(Plan {
        world,
        name,
        going: found.iter().map(|one| (one.uuid, name_of(one))).collect(),
        dear: if input.also_named { dear } else { Vec::new() },
        spared,
        outside,
    })
}

/// Those that have a name or are tame.
fn dear(call: &Call<'_>, world: World, of: &[EntityInfo]) -> Result<Vec<Uuid>, Stop> {
    let mut dear = Vec::new();
    for batch in of.chunks(LOOKED_AT) {
        call.go_on()?;
        let ids: Vec<_> = batch.iter().map(|one| one.uuid).collect();
        dear.extend(look(call, world, move |ctx, _| {
            let is_dear = |id: &Uuid| {
                let one = ctx.entity(*id);
                // A number, 1 for a tame one; other kinds do not have it.
                let is_tame = one.get(prop::TAMED).ok().and_then(|tame| tame.as_f64());
                is_tame.is_some_and(|tame| tame != 0.0) || one.name().is_ok()
            };
            Ok(ids.into_iter().filter(is_dear).collect::<Vec<_>>())
        })?);
    }
    Ok(dear)
}

fn counted(going: &[(Uuid, String)]) -> BTreeMap<String, u32> {
    let mut kinds = BTreeMap::new();
    for (_, kind) in going {
        *kinds.entry(kind.clone()).or_insert(0) += 1;
    }
    kinds
}

fn listed(kinds: &BTreeMap<String, u32>) -> String {
    let some = kinds.iter().take(8);
    let some: Vec<_> = some
        .map(|(kind, count)| format!("{count} {kind}"))
        .collect();
    match kinds.len().saturating_sub(8) {
        0 => some.join(", "),
        more => format!("{} and {more} more kinds", some.join(", ")),
    }
}

/// Removes some and answers their whole data, both in the same tick, so that nothing they carry is
/// there twice or lost.
fn take(call: &Call<'_>, world: World, ids: Vec<Uuid>) -> Result<Vec<(Uuid, Vec<u8>)>, Stop> {
    look(call, world, move |ctx, world| {
        let data = ids.into_iter().filter_map(|id| {
            // Whoever is gone meanwhile has none.
            let data = raw::entities::nbt_bytes(ctx, id).ok()?;
            Some((id, data))
        });
        let data: Vec<_> = data.collect();
        let ids: Vec<_> = data.iter().map(|(id, _)| *id).collect();
        world.remove_entity_list(&ids, remove_list_flag::DISCARD_CONTENTS)?;
        Ok(data)
    })
}

impl Own for Remove {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Removes, clears or kills dropped items, animals or monsters, by kind or by their ids. \
            Those with a name and tame ones stay unless you ask for them. undo.run brings them \
            back.";
        Tool::danger("entities.remove", text)
            .title("Remove entities")
            .long()
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let plan = plan(call, input)?;
        let place = input.around.filter(|_| input.ids.is_none()).map(|at| {
            let radius = input.radius;
            format!(" within {radius} blocks of {} {} {}", at.x, at.y, at.z)
        });
        let kinds = listed(&counted(&plan.going));
        let mut text = format!(
            "Remove {kinds}{} in {}.",
            place.unwrap_or_default(),
            plan.name
        );
        if !plan.dear.is_empty() {
            let _ = write!(
                text,
                " {} of them have a name or are tame.",
                plan.dear.len()
            );
        } else if plan.spared > 0 {
            let _ = write!(text, " {} with a name or tame ones stay.", plan.spared);
        }
        let id = |id: &Uuid| format!("named or tame: {}", uuid::write(id.to_u128()));
        let facts: Vec<_> = plan.dear.iter().map(id).collect();
        Ok(Some(Question::from(text).with_facts(facts)))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(call, &input)?;
        let kinds: BTreeMap<_, _> = plan
            .going
            .iter()
            .cloned()
            .map(|(id, kind)| (id.to_u128(), kind))
            .collect();
        let about = format!(
            "Removed in {}: {}.",
            plan.name,
            listed(&counted(&plan.going))
        );
        let count = u64::try_from(plan.going.len()).unwrap_or(u64::MAX);
        let kept = call.can_undo(New {
            about,
            how: undo::removed(&plan.name),
            kept_bytes: Some(count.saturating_mul(BYTES)),
        })?;
        let mut gone: Vec<(Uuid, String)> = Vec::new();
        let mut end = Ok(());
        for (number, batch) in plan.going.chunks(BATCH).enumerate() {
            let share = f64::from(u32::try_from(gone.len()).unwrap_or(u32::MAX));
            let share = share / f64::from(u32::try_from(plan.going.len()).unwrap_or(u32::MAX));
            call.is_at(Some(share), "removing entities");
            let ids = batch.iter().map(|(id, _)| *id).collect();
            let taken = match call.go_on().and_then(|()| take(call, plan.world, ids)) {
                Ok(taken) => taken,
                Err(why) => {
                    end = Err(why);
                    break;
                }
            };
            let whole = taken.iter().filter_map(|(id, data)| {
                let mut data = Compound::from_bytes(data).ok()?;
                let kind = kinds.get(&id.to_u128())?;
                data.insert("id", full(kind));
                // Each comes back by itself; what rode on it may have stayed.
                data.remove("Passengers");
                Some(Nbt::from(data))
            });
            let whole: Vec<_> = whole.collect();
            let ids = taken.iter().map(|(id, _)| *id);
            gone.extend(ids.filter_map(|id| Some((id, kinds.get(&id.to_u128())?.clone()))));
            if let Err(why) = keep(&kept.folder(), number, &whole) {
                let back = undo::come_back(call, plan.world, whole);
                gone.truncate(gone.len().saturating_sub(taken.len()));
                let lost = back.len();
                end = Err(Stop::Failed(format!(
                    "{} {lost} of them are lost.",
                    why.why()
                )));
                break;
            }
        }
        if gone.is_empty() {
            end?;
            return Err(Stop::refused("They are gone already."));
        }
        let number = kept.has_happened();
        if let Err(why) = end {
            return Err(Stop::Failed(format!(
                "It broke off. {} are removed, which undo.run {number} brings back. {}",
                gone.len(),
                why.why()
            )));
        }
        let answer = Answer {
            world: plan.name,
            removed: u32::try_from(gone.len()).unwrap_or(u32::MAX),
            kinds: counted(&gone),
            spared: u32::try_from(plan.spared).unwrap_or(u32::MAX),
            outside: u32::try_from(plan.outside).unwrap_or(u32::MAX),
            undo: Some(number),
        };
        Ok(answer.into())
    }
}

/// With the name space of the game.
fn full(kind: &str) -> String {
    if kind.contains(':') {
        kind.to_owned()
    } else {
        format!("minecraft:{kind}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_says_how_many_of_which() {
        let of = |kind: &str| (Uuid::NIL, kind.to_owned());
        let kinds = counted(&[of("cow"), of("item"), of("item")]);
        assert_eq!(listed(&kinds), "1 cow, 2 item");
        let many: Vec<_> = (0..10).map(|kind| of(&format!("k{kind}"))).collect();
        assert!(listed(&counted(&many)).ends_with("1 k7 and 2 more kinds"));
    }
}
