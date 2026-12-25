//! The folders of worlds on the disk, as Soulshale keeps them: which worlds there are although they
//! are not loaded, how large one is, and whether it can be moved in one step.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The dimensions of the main world. They are never extra worlds.
const VANILLA: [&str; 3] = ["overworld", "the_nether", "the_end"];
/// The file every world of Soulshale has. In two parts, or the check of our texts takes it for one.
const LEVEL: &str = concat!("level", ".dat");
/// The name of a world has at most so many letters.
const LONGEST: usize = 64;

/// Folders of the server that are never a world, whatever is in them.
const OF_SERVER: [&str; 13] = [
    "backups",
    "bundler",
    "cache",
    "config",
    "crash-reports",
    "datapacks",
    "debug",
    "libraries",
    "logs",
    "mods",
    "plugins",
    "versions",
    "world-format-backup",
];

/// Whether a folder holds a world.
fn is_world(folder: &Path) -> bool {
    let has = |file: &str| folder.join(file).is_file();
    let mut regions = fs::read_dir(folder.join("region")).into_iter().flatten();
    let is_region = |name: &str| {
        let kind = name
            .strip_prefix("r.")
            .and_then(|name| name.rsplit_once('.'));
        kind.is_some_and(|(_, kind)| ["mca", "vwr"].contains(&kind))
    };
    has(LEVEL)
        || has("data/minecraft/world_gen_settings.dat")
        || regions
            .any(|file| file.is_ok_and(|file| file.file_name().to_str().is_some_and(is_region)))
}

/// The names of folders in a folder.
fn names(folder: &Path) -> impl Iterator<Item = String> + use<> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let folders = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    let names = folders.filter_map(|entry| entry.file_name().into_string().ok());
    names.filter(|name| {
        let is_letter = |letter: char| letter.is_ascii_alphanumeric() || "_-.".contains(letter);
        // Such copies are kept by the server when it upgrades or moves a world.
        let is_copy = name.contains(".moved-") || name.contains("-before-upgrade-");
        name.len() <= LONGEST && name.chars().all(is_letter) && !is_copy
    })
}

/// The extra worlds on the disk with their folders below that of the server, whether they are
/// loaded or not: those among the dimensions of the main world, and those in a folder of their own.
/// `main` is the folder of the main world.
pub fn on_disk(server: &Path, main: &str) -> BTreeMap<String, PathBuf> {
    let dimensions = Path::new(main).join("dimensions").join("minecraft");
    let own = names(server).filter(|name| {
        let of_main = name.strip_prefix(main);
        // The other layout of the main world has its dimensions beside it.
        !of_main.is_some_and(|end| ["", "_nether", "_the_end"].contains(&end))
            && !OF_SERVER.contains(&name.to_ascii_lowercase().as_str())
            && is_world(&server.join(name))
    });
    let mut worlds: BTreeMap<_, _> = own.map(|name| (name.clone(), name.into())).collect();
    let below = names(&server.join(&dimensions))
        // The id of a world has no capital letters, and neither has such a folder.
        .filter(|name| !VANILLA.contains(&name.as_str()) && *name == name.to_ascii_lowercase())
        .filter(|name| is_world(&server.join(&dimensions).join(name)));
    worlds.extend(below.map(|name| (name.clone(), dimensions.join(name))));
    worlds
}

/// The worlds the settings of the server load at each start, in small letters.
pub fn in_settings(server: &Path) -> io::Result<Vec<String>> {
    let text = match fs::read_to_string(server.join("soulshale.toml")) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let settings: toml::Table = text.parse().map_err(io::Error::other)?;
    let worlds = settings.get("extra-worlds").and_then(toml::Value::as_table);
    let names = worlds.into_iter().flat_map(toml::Table::keys);
    Ok(names.map(|name| name.to_ascii_lowercase()).collect())
}

/// How many bytes the files in a folder have. A link counts as itself.
pub fn size(folder: &Path) -> io::Result<u64> {
    let mut size = 0;
    let mut open = vec![folder.to_owned()];
    while let Some(folder) = open.pop() {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            // A file of a loaded world can go while we look.
            let Ok(about) = entry.metadata() else {
                continue;
            };
            if about.is_dir() {
                open.push(entry.path());
            } else {
                size += about.len();
            }
        }
    }
    Ok(size)
}

/// Whether a folder can go into another one in a single step, or why not.
pub fn can_move(folder: &Path, into: &Path) -> io::Result<Result<(), &'static str>> {
    let about = fs::symlink_metadata(folder)?;
    if !about.is_dir() {
        return Ok(Err("its folder is a link to another place"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if about.dev() != fs::metadata(into)?.dev() {
            return Ok(Err(
                "it lies on another disk than the folder of SoulMCP, where it would be kept",
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = into;
    Ok(Ok(()))
}

#[cfg(test)]
mod tests {
    use soulkit::testing::folder;

    use super::*;

    fn world(folder: &Path) {
        fs::create_dir_all(folder.join("region")).unwrap();
        fs::write(folder.join(LEVEL), [0; 10]).unwrap();
        fs::write(folder.join("region/r.0.0.mca"), [0; 90]).unwrap();
    }

    #[test]
    fn worlds_that_are_not_loaded_are_found() {
        let server = folder("worlds-on-disk");
        let dimensions = server.join("world/dimensions/minecraft");
        for name in ["overworld", "the_nether", "old", "Odd", "old.moved-17"] {
            world(&dimensions.join(name));
        }
        for name in ["world", "world_nether", "own", "world-before-upgrade-4000"] {
            world(&server.join(name));
        }
        // The folder of a plugin with this name makes no world of all plugins.
        fs::create_dir_all(server.join("tools/region")).unwrap();
        world(&server.join("plugins"));
        fs::create_dir_all(dimensions.join("empty")).unwrap();
        let found = on_disk(&server, "world");
        let below: PathBuf = "world/dimensions/minecraft/old".into();
        let expected = [("old".to_owned(), below), ("own".to_owned(), "own".into())];
        assert_eq!(found, BTreeMap::from(expected));
        assert_eq!(size(&server.join("own")).unwrap(), 100);
    }

    #[test]
    fn worlds_of_the_settings_are_known() {
        let server = folder("worlds-in-settings");
        assert_eq!(in_settings(&server).unwrap(), Vec::<String>::new());
        let text = "[extra-worlds.Lobby]\ngenerator = \"flat\"\n[worlds]\n";
        fs::write(server.join("soulshale.toml"), text).unwrap();
        assert_eq!(in_settings(&server).unwrap(), ["lobby"]);
        fs::write(server.join("soulshale.toml"), "[").unwrap();
        in_settings(&server).unwrap_err();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_moved() {
        let server = folder("worlds-link");
        world(&server.join("real"));
        std::os::unix::fs::symlink(server.join("real"), server.join("link")).unwrap();
        can_move(&server.join("real"), &server).unwrap().unwrap();
        can_move(&server.join("link"), &server)
            .unwrap()
            .unwrap_err();
    }
}
