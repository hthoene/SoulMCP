//! The way back of entities: those that were removed come back with all they carried, those that
//! were spawned go.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use soulkit_server::sdk::abi::entities::{spawn_list_flag, spawn_result};
use soulkit_server::sdk::nbt::{Compound, Nbt};
use soulkit_server::sdk::{BlockPos, World, raw};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;
use soulmcp_core::undo::{How, Undo};

use super::super::places::{block, find};
use super::super::tick::{failed, in_chunk};
use super::Way;

pub const REMOVED: Way = Way {
    kind: "removed-entities",
    check: |call, data| in_world(call, data).map(|_| None),
    back: bring_back,
};

pub const SPAWNED: Way = Way {
    kind: "spawned-entities",
    check: |call, data| in_world(call, data).map(|_| None),
    back: take_away,
};

/// How often it is tried: the entities of a chunk are there up to two ticks after its blocks.
const TRIES: u32 = 5;
/// The largest file of kept entities that is read.
const LARGEST: u64 = 64 << 20;

/// Taken back by spawning those that [`keep`] has written into the folder of the entry.
pub fn removed(world: &str) -> How {
    How {
        kind: REMOVED.kind.to_owned(),
        data: json!({ "world": world }),
    }
}

/// Taken back by removing those with these ids.
pub fn spawned(world: &str, at: BlockPos, ids: &[String]) -> How {
    How {
        kind: SPAWNED.kind.to_owned(),
        data: json!({ "world": world, "at": [at.x, at.y, at.z], "ids": ids }),
    }
}

fn in_world(call: &Call<'_>, data: &Value) -> Result<(World, String), Stop> {
    find(call, Some(data["world"].as_str().unwrap_or_default()))
}

/// Writes entities with their whole data into a folder, as one of several files.
pub fn keep(folder: &Path, number: usize, entities: &[Nbt]) -> Result<(), Stop> {
    let list = Compound::new().with("entities", entities.to_vec());
    let part = folder.join(format!("{number}.part"));
    let written = fs::write(&part, list.to_bytes());
    let written = written.and_then(|()| fs::rename(&part, folder.join(format!("{number}.nbt"))));
    written.map_err(|error| Stop::Failed(format!("They cannot be kept: {error}.")))
}

/// The block an entity is in.
fn place(entity: &Nbt) -> Option<[i32; 3]> {
    let place = entity.as_compound()?.get("Pos")?.as_list()?;
    let along = |axis: usize| Some(block(place.get(axis)?.as_f64()?));
    Some([along(0)?, along(1)?, along(2)?])
}

/// The chunk an entity is in.
fn chunk(entity: &Nbt) -> Option<(i32, i32)> {
    place(entity).map(|[x, _, z]| (x >> 4, z >> 4))
}

/// The version of the data the server saves.
fn data_version() -> i32 {
    let mut version = 0;
    // Without one the data count as its own.
    let _ = raw::data::game(&mut |game| version = game.data_version);
    version
}

/// Spawns entities where they were, each only if it is not there. Answers those that could not
/// come.
pub fn come_back(call: &Call<'_>, world: World, entities: Vec<Nbt>) -> Vec<Nbt> {
    let mut left = Vec::new();
    let mut chunks: BTreeMap<(i32, i32), Vec<Nbt>> = BTreeMap::new();
    for entity in entities {
        match chunk(&entity) {
            Some(chunk) => chunks.entry(chunk).or_default().push(entity),
            None => left.push(entity),
        }
    }
    for ((x, z), mut waiting) in chunks {
        let at = BlockPos {
            x: x * 16,
            y: 0,
            z: z * 16,
        };
        for _ in 0..TRIES {
            let list = Compound::new()
                .with("DataVersion", data_version())
                .with("entities", waiting.clone())
                .to_bytes();
            let came = in_chunk(call, world, at, move |_, world| {
                let zero = BlockPos { x: 0, y: 0, z: 0 };
                let came = world.spawn_entity_list(&list, zero, spawn_list_flag::KEEP_UUIDS);
                let came = came.map_err(failed)?;
                Ok(came.iter().map(|one| one.result).collect::<Vec<_>>())
            });
            let Ok(came) = came else {
                break;
            };
            let mut results = came.into_iter();
            // One that is there already has come back in another way.
            waiting.retain(|_| {
                let result = results.next().unwrap_or(spawn_result::REFUSED);
                !matches!(result, spawn_result::SPAWNED | spawn_result::EXISTS)
            });
            if waiting.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        left.append(&mut waiting);
    }
    left
}

/// The files with kept entities in a folder.
fn kept(folder: &Path) -> Result<Vec<PathBuf>, Stop> {
    let files = fs::read_dir(folder).map_err(broken)?;
    let paths = files.map(|file| Ok(file.map_err(broken)?.path()));
    let paths: Vec<_> = paths.collect::<Result<_, Stop>>()?;
    let is_kept = |path: &PathBuf| path.extension().is_some_and(|end| end == "nbt");
    Ok(paths.into_iter().filter(is_kept).collect())
}

fn read(path: &Path) -> Result<Vec<Nbt>, Stop> {
    if fs::metadata(path).map_err(broken)?.len() > LARGEST {
        return Err(Stop::Failed("What was kept is too large.".to_owned()));
    }
    let list = Compound::from_bytes(&fs::read(path).map_err(broken)?).map_err(failed)?;
    let entities = list.get("entities").and_then(Nbt::as_list);
    Ok(entities.unwrap_or_default().to_vec())
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "it is what map_err hands over"
)]
fn broken(error: std::io::Error) -> Stop {
    Stop::Failed(format!("What was kept: {error}."))
}

fn bring_back(call: &Call<'_>, undo: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let (world, name) = in_world(call, data)?;
    let folder = call.gate.undos.folder(undo.number);
    let (mut came, mut left) = (0, Vec::new());
    let files = kept(&folder)?;
    if call.view.key.area.is_some() {
        // All of them before the first one comes.
        for path in &files {
            for entity in read(path)? {
                let at = place(&entity).unwrap_or([i32::MAX; 3]);
                call.keeps_to_area(&name, at)?;
            }
        }
    }
    for path in files {
        let entities = read(&path)?;
        let many = entities.len();
        // First it is gone here: after a crash nothing they carry is there twice.
        fs::remove_file(&path).map_err(broken)?;
        let stayed = come_back(call, world, entities);
        came += many - stayed.len();
        left.extend(stayed);
    }
    if left.is_empty() {
        return Ok(None);
    }
    keep(&folder, 0, &left)?;
    Err(Stop::Failed(format!(
        "{came} are back, {} could not come: the server refuses them there, such as monsters in \
         a peaceful world. They are still kept under the same number.",
        left.len()
    )))
}

fn take_away(call: &Call<'_>, _: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let (world, name) = in_world(call, data)?;
    let ids = data["ids"].as_array().into_iter().flatten();
    let ids = ids.filter_map(|id| soulkit::uuid::read(id.as_str()?));
    let ids: Vec<_> = ids.map(soulkit_server::sdk::Uuid::from_u128).collect();
    let many = ids.len();
    let part = |axis: usize| {
        data["at"][axis]
            .as_i64()
            .and_then(|at| i32::try_from(at).ok())
    };
    let at = BlockPos {
        x: part(0).unwrap_or_default(),
        y: part(1).unwrap_or_default(),
        z: part(2).unwrap_or_default(),
    };
    call.keeps_to_area(&name, [at.x, at.y, at.z])?;
    let gone = in_chunk(call, world, at, move |_, world| {
        // What somebody has given them falls to the ground.
        world.remove_entity_list(&ids, 0).map_err(failed)
    })?;
    let gone = usize::try_from(gone).unwrap_or_default();
    Ok((gone < many).then(|| {
        format!(
            "{} were not there any more: dead, or in chunks that are not loaded.",
            many - gone
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entity_comes_back_to_its_chunk() {
        let pos = [-0.5, 64.0, 33.0].map(Nbt::from).to_vec();
        assert_eq!(
            chunk(&Compound::new().with("Pos", pos).into()),
            Some((-1, 2))
        );
        assert_eq!(chunk(&Compound::new().into()), None);
    }
}
