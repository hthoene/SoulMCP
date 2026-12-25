//! Worlds in values. One that a key may not touch does not exist for it.

use soulkit_api::panel::{Kind, Shape};
use soulkit_api::sdk::calls::Data;

/// The place of the world in an area as text: `cuboid <world> …`.
const IN_AREA: usize = 1;

/// Hands every world a value names to `each`, which may put another name there.
fn visit(
    shape: &Shape,
    value: &mut Data,
    each: &mut dyn FnMut(&mut String) -> Result<(), String>,
) -> Result<(), String> {
    let Some(shape) = shape.usable() else {
        return Ok(());
    };
    match (shape.kind(), value) {
        (Kind::World, Data::Text(world)) => each(world),
        (Kind::Area, Data::Text(area)) => {
            let mut words: Vec<_> = area.split_whitespace().map(str::to_owned).collect();
            if let Some(world) = words.get_mut(IN_AREA) {
                each(world)?;
                *area = words.join(" ");
            }
            Ok(())
        }
        (Kind::Position, Data::Fields(place)) => match place.get_mut("world") {
            Some(Data::Text(world)) => each(world),
            _ => Ok(()),
        },
        (Kind::List { of, .. }, Data::List(all)) => {
            all.iter_mut().try_for_each(|one| visit(&of, one, each))
        }
        (Kind::Map { of, .. }, Data::Fields(all)) => {
            all.values_mut().try_for_each(|one| visit(&of, one, each))
        }
        (Kind::Record { fields, .. }, Data::Fields(all)) => fields.iter().try_for_each(|part| {
            let own = all.get_mut(&part.name);
            own.map_or(Ok(()), |one| visit(&part.shape, one, each))
        }),
        _ => Ok(()),
    }
}

/// The worlds a value names.
pub fn named(shape: &Shape, value: &Data) -> Vec<String> {
    let mut all = Vec::new();
    let mut value = value.clone();
    // This one never refuses.
    let _ = visit(shape, &mut value, &mut |world| {
        all.push(world.clone());
        Ok(())
    });
    all
}

/// The value with each world by its id. `world` finds the id of a world by its id or its name if
/// the key may touch it.
pub fn by_id(
    shape: &Shape,
    mut value: Data,
    world: &dyn Fn(&str) -> Option<String>,
) -> Result<Data, String> {
    visit(shape, &mut value, &mut |name| {
        let id = world(name).ok_or_else(|| format!("There is no world {name}."))?;
        *name = id;
        Ok(())
    })?;
    Ok(value)
}

/// Whether a value of this shape can name a world.
pub fn can_name(shape: &Shape) -> bool {
    let Some(shape) = shape.usable() else {
        return false;
    };
    match shape.kind() {
        Kind::World | Kind::Area | Kind::Position => true,
        Kind::List { of, .. } | Kind::Map { of, .. } => can_name(&of),
        Kind::Record { fields, .. } => fields.iter().any(|part| can_name(&part.shape)),
        _ => false,
    }
}
