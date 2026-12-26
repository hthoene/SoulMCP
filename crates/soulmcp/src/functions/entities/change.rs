use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::entities::prop;
use soulkit_server::sdk::{
    BlockPos, Ctx, Key, Location, Result as SdkResult, Text, Uuid, Value, Vec3, World, raw,
};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::names::exactly;
use super::super::places::{at, find, is_inside, plain};
use super::super::tick::{failed, look};
use super::super::undo;
use super::super::voice::clean;
use super::super::{Own, Reply};
use super::{PLAYER, id_of, no_such};

const LETTERS: usize = 64;

record! {
    /// Which entity, and what to change about it. What is left out stays as it is.
    pub struct Input {
        /// The world it is in; without it the main world.
        world: Option<String>,
        /// Its id, such as entities.list tells.
        id: String,
        /// The name above it; an empty one takes it away.
        name: Option<String>,
        /// Move it to this block in the same world, where the chunk has to be loaded.
        position: Option<BlockPos>,
        /// Its health, more than 0 and at most what it can have.
        health: Option<f64>,
        /// Whether it moves and acts by itself.
        ai: Option<bool>,
        /// Whether it shines through walls.
        glowing: Option<bool>,
        /// Whether nothing can hurt it.
        invulnerable: Option<bool>,
        /// Whether it makes no sound.
        silent: Option<bool>,
        /// New base values of attributes, such as `{"max_health": 40, "scale": 2}`.
        attributes: Option<BTreeMap<String, f64>>,
    }
}

record! {
    /// What was changed.
    pub struct Answer {
        /// Its id.
        id: String,
        /// Its kind.
        kind: String,
        /// The fields that have changed.
        changed: Vec<String>,
        /// The number with which undo.run makes it what it was.
        undo: Option<u64>,
    }
}

pub struct Change;

/// Values of an entity: the new ones, or those from before.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Values {
    /// A text of the game; empty for none.
    name: Option<String>,
    /// Where it stands, and where it looks.
    place: Option<([f64; 3], [f32; 2])>,
    health: Option<f64>,
    /// Properties that are on or off.
    flags: Vec<(u32, bool)>,
    /// Attributes by their whole names.
    attributes: Vec<(String, f64)>,
}

/// Why an entity does not take a value.
pub type Missing = String;

impl Values {
    /// The same values as the entity has them now, or which of them it does not have.
    pub fn now(&self, ctx: &Ctx<'_>, id: Uuid) -> SdkResult<Result<Self, Missing>> {
        let entity = ctx.entity(id);
        let mut now = Self::default();
        if self.name.is_some() {
            // Without a name it is an error.
            now.name = Some(entity.name().unwrap_or_default());
        }
        if self.place.is_some() {
            let at = entity.location()?;
            now.place = Some(([at.pos.x, at.pos.y, at.pos.z], [at.yaw, at.pitch]));
        }
        let number = |prop| match entity.get(prop) {
            Ok(Value::None) | Err(_) => None,
            Ok(value) => value.as_f64(),
        };
        if self.health.is_some() {
            now.health = number(prop::HEALTH);
            if now.health.is_none() {
                return Ok(Err("health".to_owned()));
            }
        }
        for (flag, _) in &self.flags {
            let Some(is_on) = number(*flag) else {
                return Ok(Err(word(*flag).to_owned()));
            };
            now.flags.push((*flag, is_on > 0.0));
        }
        for (name, _) in &self.attributes {
            match entity.attribute(Key::of(name)?) {
                Ok(value) => now.attributes.push((name.clone(), value.base)),
                Err(_) => return Ok(Err(plain(name))),
            }
        }
        Ok(Ok(now))
    }

    /// Gives them to the entity.
    pub fn put(&self, ctx: &Ctx<'_>, world: World, id: Uuid) -> SdkResult<()> {
        let entity = ctx.entity(id);
        // The most it can have comes before what it has.
        for (name, base) in &self.attributes {
            entity.set_attribute_base(Key::of(name)?, *base)?;
        }
        if let Some(health) = self.health {
            entity.set(prop::HEALTH, &Value::float(health))?;
        }
        for (flag, is_on) in &self.flags {
            entity.set(*flag, &Value::Bool(*is_on))?;
        }
        if let Some(name) = &self.name {
            let name = if name.is_empty() {
                Text::plain("")
            } else {
                Text::json(name.as_str())
            };
            entity.set_name(&name)?;
        }
        if let Some(([x, y, z], [yaw, pitch])) = self.place {
            entity.teleport(&Location {
                world: world.0,
                pos: Vec3 { x, y, z },
                yaw,
                pitch,
            })?;
        }
        Ok(())
    }

    /// The block it is moved to, if it is.
    pub fn to(&self) -> Option<BlockPos> {
        self.place.map(|([x, y, z], _)| at(Vec3 { x, y, z }))
    }

    fn names(&self) -> Vec<String> {
        let fields = [
            ("name", self.name.is_some()),
            ("position", self.place.is_some()),
            ("health", self.health.is_some()),
        ];
        let fields = fields.iter().filter(|(_, is)| *is);
        let fields = fields.map(|(name, _)| (*name).to_owned());
        let flags = self.flags.iter().map(|(flag, _)| word(*flag).to_owned());
        let attributes = self.attributes.iter().map(|(name, _)| plain(name));
        fields.chain(flags).chain(attributes).collect()
    }
}

/// The field a property belongs to.
fn word(flag: u32) -> &'static str {
    match flag {
        prop::NO_AI => "ai",
        prop::GLOWING => "glowing",
        prop::INVULNERABLE => "invulnerable",
        _ => "silent",
    }
}

fn wanted(input: &Input) -> Result<(Values, Option<String>), Stop> {
    let mut values = Values::default();
    let words = match input.name.as_deref() {
        Some(name) if name.trim().is_empty() => {
            values.name = Some(String::new());
            None
        }
        Some(name) => {
            let name = clean(name, "name", LETTERS)?;
            values.name = Some(serde_json::Value::from(name.as_str()).to_string());
            Some(name)
        }
        None => None,
    };
    if let Some(at) = input.position {
        let middle = [
            f64::from(at.x) + 0.5,
            f64::from(at.y),
            f64::from(at.z) + 0.5,
        ];
        values.place = Some((middle, [0.0, 0.0]));
    }
    if let Some(health) = input.health {
        if !health.is_finite() || health <= 0.0 {
            let why = "health has to be more than 0. entities.remove takes an entity away.";
            return Err(Stop::refused(why));
        }
        values.health = Some(health);
    }
    let flags = [
        (prop::NO_AI, input.ai.map(|is_on| !is_on)),
        (prop::GLOWING, input.glowing),
        (prop::INVULNERABLE, input.invulnerable),
        (prop::SILENT, input.silent),
    ];
    let flags = flags.into_iter();
    values.flags = flags
        .filter_map(|(flag, is_on)| Some((flag, is_on?)))
        .collect();
    for (name, base) in input.attributes.iter().flatten() {
        let name = exactly("minecraft:attribute", name, "attribute")?;
        let range = Key::of(&name).and_then(|key| raw::data::attribute(key.raw()));
        let range = range.map_err(failed)?;
        if !(range.min..=range.max).contains(base) {
            return Err(Stop::Refused(format!(
                "{} goes from {} to {}.",
                plain(&name),
                range.min,
                range.max
            )));
        }
        values.attributes.push((name, *base));
    }
    if values == Values::default() {
        return Err(Stop::refused("Say what to change about it."));
    }
    Ok((values, words))
}

/// What an entity is like, copied in one look.
struct Seen {
    kind: String,
    before: Result<Values, Missing>,
    looks: [f32; 2],
    place: BlockPos,
    max_health: Option<f64>,
    /// Whether the place it shall go to is loaded.
    is_loaded: bool,
    rides: bool,
    has_players: bool,
}

struct Plan {
    world: World,
    name: String,
    id: Uuid,
    kind: String,
    before: Values,
    after: Values,
    words: Option<String>,
}

fn plan(call: &Call<'_>, input: &Input) -> Result<Plan, Stop> {
    let (world, name) = find(call, input.world.as_deref())?;
    let id = id_of(&input.id)?;
    let (mut after, words) = wanted(input)?;
    if let Some(at) = input.position {
        is_inside(world, at)?;
        call.keeps_to_area(&name, [at.x, at.y, at.z])?;
    }
    let (wanted, to) = (after.clone(), input.position);
    let seen = look(call, world, move |ctx, world| {
        let Ok(kind) = raw::entities::kind(ctx, id) else {
            return Ok(None);
        };
        let entity = ctx.entity(id);
        let at = entity.location()?;
        let riders = entity.passengers().unwrap_or_default();
        Ok(Some(Seen {
            kind: Key::from_raw(kind).name()?,
            before: wanted.now(ctx, id)?,
            looks: [at.yaw, at.pitch],
            place: super::super::places::at(at.pos),
            max_health: entity
                .get(prop::MAX_HEALTH)
                .ok()
                .and_then(|most| most.as_f64()),
            is_loaded: match to {
                Some(to) => world.is_chunk_loaded(to.x >> 4, to.z >> 4)?,
                None => true,
            },
            rides: raw::entities::vehicle(ctx, id).is_ok_and(|on| on.to_u128() != 0),
            has_players: riders
                .iter()
                .any(|one| soulkit_server::sdk::Player::new(*one).name().is_ok()),
        }))
    })?;
    let seen = seen.ok_or_else(|| no_such(&input.id, &name))?;
    if seen.kind == PLAYER {
        return Err(Stop::refused("This is a player, whom it does not change."));
    }
    let place = seen.place;
    call.keeps_to_area(&name, [place.x, place.y, place.z])?;
    let kind = plain(&seen.kind);
    let before = seen
        .before
        .map_err(|missing| Stop::Refused(format!("A {kind} has no {missing}.")))?;
    if let Some((_, looks)) = &mut after.place {
        *looks = seen.looks;
        if !seen.is_loaded {
            return Err(Stop::refused(
                "Nobody is near that position, so it is not loaded. An entity can only go where something is loaded.",
            ));
        }
        if seen.rides || seen.has_players {
            let why = "It rides on something, or a player rides on it. It stays where it is.";
            return Err(Stop::refused(why));
        }
    }
    let own = "minecraft:max_health";
    let mut most = after.attributes.iter().filter(|(name, _)| name == own);
    let most = most.next().map(|(_, base)| *base).or(seen.max_health);
    if let (Some(health), Some(most)) = (after.health, most)
        && health > most
    {
        return Err(Stop::Refused(format!(
            "Its health goes to {most}. The attribute max_health changes that."
        )));
    }
    Ok(Plan {
        world,
        name,
        id,
        kind,
        before,
        after,
        words,
    })
}

impl Own for Change {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Gives one animal, monster or armor stand a name, moves it, heals it, makes it stand still, glow or \
            live for ever, or sets attributes such as size and speed.";
        Tool::change("entities.change", text)
            .title("Name, heal or move an animal")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let plan = plan(call, input)?;
        let text = format!(
            "Change a {} in {}: {}.",
            plan.kind,
            plan.name,
            plan.after.names().join(", ")
        );
        let asked = Question::from(text);
        Ok(Some(match &plan.words {
            Some(words) => asked.with_words(words),
            None => asked,
        }))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(call, &input)?;
        let (world, id, after) = (plan.world, plan.id, plan.after);
        let changed = after.names();
        let kept = call.can_undo(New {
            about: format!("A {} in {}: {}", plan.kind, plan.name, changed.join(", ")),
            how: undo::changed(&plan.name, id, &plan.before),
            kept_bytes: None,
        })?;
        let done = look(call, world, move |ctx, _| {
            let at = ctx.entity(id).location()?;
            Ok((after.put(ctx, world, id), at))
        })?;
        let undo = Some(kept.has_happened());
        done.0.map_err(failed)?;
        let answer = Answer {
            id: soulkit::uuid::write(id.to_u128()),
            kind: plan.kind,
            changed,
            undo,
        };
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> Input {
        Input {
            world: None,
            id: String::new(),
            name: None,
            position: None,
            health: None,
            ai: None,
            glowing: None,
            invulnerable: None,
            silent: None,
            attributes: None,
        }
    }

    #[test]
    fn what_is_wanted_is_looked_through() {
        assert!(wanted(&input()).is_err());
        let mut dead = input();
        dead.health = Some(0.0);
        assert!(wanted(&dead).is_err());
        let mut cow = input();
        (cow.name, cow.ai) = (Some("§cBob \"B\"".to_owned()), Some(false));
        cow.position = Some(BlockPos { x: -1, y: 64, z: 0 });
        let (values, words) = wanted(&cow).ok().unwrap();
        assert_eq!(values.flags, [(prop::NO_AI, true)]);
        assert_eq!(values.names(), ["name", "position", "ai"]);
        assert_eq!(values.to().map(|at| (at.x, at.y, at.z)), Some((-1, 64, 0)));
        assert!(values.name.unwrap().ends_with("\\\"B\\\"\""));
        assert!(words.is_some());
    }

    #[test]
    fn an_empty_name_takes_it_away() {
        let mut cow = input();
        cow.name = Some(" ".to_owned());
        assert_eq!(wanted(&cow).ok().unwrap().0.name.as_deref(), Some(""));
    }
}
