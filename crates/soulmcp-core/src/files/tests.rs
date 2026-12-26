//! Paths that try to lead somewhere else, and what each rule keeps closed.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use soulkit::testing::folder;

use super::rules::{Ground, is_of_player, is_program, is_secret_file};
use super::search::{self, search};
use super::*;

fn server(name: &str) -> (PathBuf, Rules) {
    let all = folder(name).canonicalize().unwrap();
    let server = all.join("server");
    for folder in [
        "plugins/soulmcp",
        "plugins/Shop",
        "logs",
        "world/datapacks/pack",
        "world/dimensions/minecraft/old",
    ] {
        fs::create_dir_all(server.join(folder)).unwrap();
    }
    fs::create_dir_all(all.join("maps")).unwrap();
    for (file, text) in [
        ("server/soulshale.toml", "[plugins]\npins = \"\"\n"),
        ("server/plugins/soulmcp/keys.toml", "[keys]\n"),
        (
            "server/plugins/Shop/config.yml",
            "price: 5\npassword: hunter2\n",
        ),
        ("server/plugins/Shop/tls.key", "price"),
        ("server/logs/latest.log", "Steve: price?\n"),
        ("server/world/a.txt", "a"),
        ("maps/list.txt", "price list"),
        ("outside.txt", "secret"),
    ] {
        fs::write(all.join(file), text).unwrap();
    }
    let spot = |path: &str| Spot::of(&server.join(path)).unwrap();
    let ground = |name: &str, path: &str, is_open, is_loaded| Ground {
        name: name.to_owned(),
        spot: spot(path),
        is_open,
        is_loaded,
    };
    let rules = Rules {
        server: spot(""),
        roots: Vec::new(),
        goes_outside: false,
        logs: Some(spot("logs")),
        own: spot("plugins/soulmcp"),
        sees_own: false,
        worlds: vec![
            ground("world", "world", true, true),
            ground("old", "world/dimensions/minecraft/old", true, false),
        ],
        writes_loaded: false,
        sees_secrets: false,
        reads_logs: false,
        fills_packs: false,
    };
    (all, rules)
}

#[test]
fn no_path_leads_out() {
    let (all, rules) = server("files-paths");
    for path in [
        "../outside.txt",
        "plugins/../../outside.txt",
        "plugins/..",
        "..",
        "a\\..\\b",
    ] {
        assert!(
            matches!(rules.find(path, true), Err(Wrong::Upwards)),
            "{path}"
        );
    }
    let outside = all.join("outside.txt");
    for path in ["/etc/passwd", "/", outside.to_str().unwrap()] {
        assert!(
            matches!(rules.find(path, true), Err(Wrong::Outside)),
            "{path}"
        );
    }
    assert!(matches!(
        rules.find("soulshale.toml/a", true),
        Err(Wrong::NoFolder(_))
    ));
    let place = rules.there("./plugins//Shop/config.yml", true).unwrap();
    assert_eq!(
        (place.shown.as_str(), place.name.as_str()),
        ("plugins/Shop/config.yml", "config.yml")
    );
    // The full path of something in the server is the same file.
    let full = all.join("server/plugins/Shop");
    assert_eq!(
        rules.there(full.to_str().unwrap(), true).unwrap().shown,
        "plugins/Shop"
    );
    let new = rules.find("plugins/New/deep/a.yml", true).unwrap();
    assert_eq!(
        (new.missing.len(), new.shown.as_str()),
        (2, "plugins/New/deep/a.yml")
    );
    assert!(rules.find("", true).unwrap().is(Kind::Folder));
    let open = Rules {
        goes_outside: true,
        ..rules.clone()
    };
    assert!(open.there(outside.to_str().unwrap(), true).is_ok());
    let root = Rules {
        roots: vec![Spot::of(&all.join("maps")).unwrap()],
        ..rules
    };
    assert!(
        root.there(all.join("maps/list.txt").to_str().unwrap(), true)
            .is_ok()
    );
    assert!(root.find(outside.to_str().unwrap(), true).is_err());
}

#[cfg(unix)]
#[test]
fn a_link_leads_only_to_what_is_open() {
    use std::os::unix::fs::symlink;
    let (all, rules) = server("files-links");
    let at = all.join("server");
    symlink(all.join("outside.txt"), at.join("full")).unwrap();
    symlink("../outside.txt", at.join("up")).unwrap();
    symlink("..", at.join("above")).unwrap();
    symlink("plugins/Shop", at.join("shop")).unwrap();
    symlink(at.join("plugins/Shop"), at.join("shop2")).unwrap();
    symlink("plugins/soulmcp", at.join("own")).unwrap();
    symlink("world", at.join("ground")).unwrap();
    symlink("circle", at.join("circle")).unwrap();
    symlink(all.join("maps"), at.join("maps")).unwrap();
    for path in ["full", "up", "above", "above/outside.txt", "maps/list.txt"] {
        assert!(
            matches!(rules.find(path, true), Err(Wrong::Outside)),
            "{path}"
        );
    }
    assert!(matches!(rules.find("circle/a", true), Err(Wrong::Circle)));
    for path in ["shop/config.yml", "shop2/config.yml"] {
        assert_eq!(
            rules.there(path, true).unwrap().shown,
            "plugins/Shop/config.yml"
        );
    }
    // What is closed by its own name is closed by another one as well.
    assert!(matches!(
        rules.find("own/keys.toml", true),
        Err(Wrong::Missing(_))
    ));
    let place = rules.there("ground/a.txt", true).unwrap();
    assert!(rules.may_change(&place).is_err());
    // Whoever deletes a link means the link.
    let place = rules.there("shop", false).unwrap();
    assert!(place.is(Kind::Link) && rules.may_take(&place).is_ok());
    let root = Rules {
        roots: vec![Spot::of(&all.join("maps")).unwrap()],
        ..rules.clone()
    };
    assert!(root.there("maps/list.txt", true).is_ok());
    let open = Rules {
        goes_outside: true,
        ..rules
    };
    assert!(open.there("full", true).is_ok());
}

#[cfg(unix)]
#[test]
fn a_folder_that_is_exchanged_after_the_look_changes_nothing() {
    use std::os::unix::fs::symlink;
    let (all, rules) = server("files-race");
    let at = all.join("server/plugins");
    let mut place = rules.find("plugins/Shop/new.yml", true).unwrap();
    let old = rules.there("plugins/Shop/config.yml", true).unwrap();
    fs::rename(at.join("Shop"), at.join("Moved")).unwrap();
    symlink(&all, at.join("Shop")).unwrap();
    assert_eq!(place.make_folders().unwrap(), 0);
    place.folder.create(&place.name, None).unwrap();
    assert!(at.join("Moved/new.yml").exists() && !all.join("new.yml").exists());
    assert!(old.folder.file(&old.name).is_ok());
    // A file that has become a link is not opened either.
    symlink(all.join("outside.txt"), at.join("Moved/link")).unwrap();
    assert!(old.folder.file("link").is_err());
}

#[test]
fn each_lock_keeps_its_files() {
    let (_, rules) = server("files-locks");
    let find = |rules: &Rules, path: &str| rules.find(path, true).unwrap();
    assert!(matches!(
        rules.find("plugins/soulmcp", true),
        Err(Wrong::Missing(_))
    ));
    assert!(matches!(
        rules.find("plugins/soulmcp/keys.toml", true),
        Err(Wrong::Missing(_))
    ));
    let plugins = find(&rules, "plugins");
    assert!(!rules.shows(&plugins, "soulmcp") && rules.shows(&plugins, "Shop"));
    // It would go along.
    assert!(rules.may_take(&plugins).is_err());
    let sees = Rules {
        sees_own: true,
        ..rules.clone()
    };
    assert!(
        sees.may_change(&find(&sees, "plugins/soulmcp/keys.toml"))
            .is_ok()
    );
    assert!(sees.shows(&find(&sees, "plugins"), "soulmcp"));

    let key = find(&rules, "plugins/Shop/tls.key");
    assert!(rules.may_read(&key).is_err() && rules.may_move(&key).is_err());
    let sees = Rules {
        sees_secrets: true,
        ..rules.clone()
    };
    assert!(sees.may_read(&key).is_ok());

    let log = find(&rules, "logs/latest.log");
    assert!(rules.may_read(&log).is_err() && rules.may_move(&log).is_err());
    let packed = find(&rules, "logs/2026-12-24-1.log.gz");
    assert!(rules.may_read(&packed).is_err());
    assert!(rules.may_move(&find(&rules, "logs")).is_err());
    let reads = Rules {
        reads_logs: true,
        ..rules.clone()
    };
    assert!(reads.may_read(&log).is_ok());

    let ground = find(&rules, "world/a.txt");
    assert!(rules.may_read(&ground).is_ok() && rules.may_change(&ground).is_err());
    assert!(
        rules
            .may_change(&find(&rules, "world/datapacks/pack/a.json"))
            .is_ok()
    );
    let writes = Rules {
        writes_loaded: true,
        ..rules.clone()
    };
    assert!(writes.may_change(&ground).is_ok());
    // A world as a whole has functions of its own, loaded or not.
    for path in [
        "world",
        "world/dimensions",
        "world/dimensions/minecraft/old",
    ] {
        assert!(writes.may_take(&find(&writes, path)).is_err(), "{path}");
    }
    let mut closed = rules.clone();
    closed.worlds[1].is_open = false;
    assert!(
        closed
            .find("world/dimensions/minecraft/old/a", true)
            .is_err()
    );
    assert!(closed.find("world/a.txt", true).is_ok());

    assert!(rules.may_change(&find(&rules, "")).is_err());
    for name in ["a\u{202e}b", " a", "a\"", "a.", &"a".repeat(121)] {
        let place = rules.find(&format!("plugins/{name}/x"), true).unwrap();
        assert!(
            matches!(rules.may_change(&place), Err(Wrong::Name(_))),
            "{name}"
        );
    }
    assert!(rules.settings(&find(&rules, "soulshale.toml")).is_some());
}

#[test]
fn kinds_are_known_by_their_names() {
    assert!(is_program("A.JAR") && is_program("lib.so") && !is_program("a.yml"));
    assert!(is_secret_file(".env") && is_secret_file("a.PEM") && is_secret_file(".env.local"));
    assert!(is_secret_file("forwarding.secret") && !is_secret_file("keys.yml"));
    assert!(
        is_of_player("069a79f4-44e9-4726-a5be-fca90e38aaf5.dat") && !is_of_player("config.yml")
    );
}

#[test]
fn a_search_finds_what_the_key_may_read() {
    let (_, rules) = server("files-search");
    let look = |rules: &Rules, folder: &str, text: &str, name: Option<&str>| {
        let end = Instant::now() + Duration::from_secs(60);
        let wanted = search::Wanted {
            text,
            name,
            limit: 10,
            end,
            sees_private: false,
        };
        let found = search(rules, &rules.there(folder, true).unwrap(), &wanted).unwrap();
        found
            .hits
            .into_iter()
            .map(|hit| (hit.path, hit.line, hit.text))
            .collect::<Vec<_>>()
    };
    let config = "plugins/Shop/config.yml".to_owned();
    assert_eq!(
        look(&rules, "", "PRICE", None),
        [(config.clone(), 1, "price: 5".to_owned())]
    );
    assert_eq!(look(&rules, "", "price", Some(".toml")), []);
    assert_eq!(look(&rules, &config, "hidden", None).len(), 1);
    assert_eq!(look(&rules, "", "hunter", None), []);
    assert_eq!(look(&rules, "", "[keys]", None), []);
    let sees = Rules {
        sees_secrets: true,
        reads_logs: true,
        ..rules
    };
    assert_eq!(look(&sees, "", "price", None).len(), 3);
}

#[cfg(unix)]
#[test]
fn a_link_or_a_copy_opens_nothing() {
    let (all, rules) = server("files-other-names");
    let server = all.join("server");
    fs::create_dir(server.join("config")).unwrap();
    fs::write(server.join("config/server.properties"), "enable-rcon=false").unwrap();
    let link = |to: &str, from: &str| std::os::unix::fs::symlink(to, server.join(from)).unwrap();
    link("config/server.properties", "server.properties");
    link("logs", "protocol");
    for path in ["server.properties", "config/server.properties"] {
        for follows in [true, false] {
            let place = rules.there(path, follows).unwrap();
            assert_eq!(
                rules.settings(&place),
                Some(options::File::Properties),
                "{path}"
            );
        }
    }
    let config = rules.there("plugins/Shop/config.yml", true).unwrap();
    assert_eq!(rules.settings(&config), None);
    let log = rules.there("protocol/latest.log", true).unwrap();
    assert!(rules.may_read(&log).is_err());
    fs::write(server.join(".soulmcp.part"), "half").unwrap();
    assert!(matches!(
        rules.there(".soulmcp.part", true),
        Err(Wrong::Missing(_))
    ));
    assert!(is_secret_file("web.KEY.bak") && is_secret_file("ID_RSA~"));
    assert!(!is_secret_file("config.yml.bak"));
    assert!(mask::has_sections("Shop.TOML") && mask::has_sections("shop.toml.old"));
}
