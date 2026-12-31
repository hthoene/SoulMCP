use soulkit::testing::folder;

use super::*;
use crate::commands::Command;

fn server() -> Commands {
    let of_game = |name: &str| Command {
        name: name.to_owned(),
        node: Some(format!("minecraft.command.{name}")),
        owner: None,
    };
    let names = [
        "data",
        "datapack",
        "debug",
        "execute",
        "function",
        "gamerule",
        "give",
        "kill",
        "op",
        "reload",
        "return",
        "say",
        "schedule",
        "scoreboard",
        "stop",
        "summon",
        "test",
        "time",
        "whitelist",
    ];
    let mut all: Vec<_> = names.into_iter().map(of_game).collect();
    all.push(Command {
        name: "minecraft:op".to_owned(),
        ..of_game("op")
    });
    all.push(Command {
        name: "soulmcp".to_owned(),
        node: None,
        owner: Some("soulmcp".to_owned()),
    });
    all.push(Command {
        name: "tps".to_owned(),
        node: Some("soulshale.command.tps".to_owned()),
        owner: None,
    });
    Commands::new(all)
}

#[test]
fn a_path_stays_in_the_pack_and_among_what_can_be_checked() {
    let function = |id: &str| Ok(Part::Function(id.to_owned()));
    assert_eq!(
        Part::of("data/shop/function/a/open.mcfunction"),
        function("shop:a/open")
    );
    assert_eq!(Part::of(META), Ok(Part::Meta));
    let load = Part::of("data/minecraft/tags/function/load.json").unwrap();
    assert!(matches!(load, Part::Tag { runs: Some(_), .. }), "{load:?}");
    assert!(Part::of("data/shop/loot_table/box.json").is_ok());
    let start = |id: &str| Ok(Part::Start(id.to_owned()));
    for path in ["dimension/a", "worldgen/biome/a", "enchantment/a"] {
        let path = format!("data/shop/{path}.json");
        assert_eq!(Part::of(&path), start("shop:a"), "{path}");
        assert!(Part::is_for_start(&path));
    }
    assert_eq!(
        Part::of("data/shop/worldgen/noise/deep/a.json"),
        start("shop:deep/a")
    );
    // The server reads these at each reload.
    for path in ["tags/worldgen/biome/a", "loot_table/a"] {
        let path = format!("data/shop/{path}.json");
        assert!(Part::of(&path).is_ok() && !Part::is_for_start(&path));
    }
    let bad = [
        "",
        "..",
        "data/shop/function/../../../../../ops.json",
        "/data/shop/function/a.mcfunction",
        "data//function/a.mcfunction",
        "data/shop/function/.mcfunction",
        "data/shop/function/a.mcfunction/",
        "data/shop/function/a.txt",
        "data/shop/function",
        "data/shop/function/a\\b.mcfunction",
        "data/shop/function/A.mcfunction",
        "data/shop/dimension/a.nbt",
        "data/shop/worldgen/a.json",
        "data/shop/worldgen/biome.json",
        "data/shop/worldgen/nothing/a.json",
        "data/shop/structure/a.nbt",
        "data/shop/tags/worldgen/a.json",
        "data/shop/test_instance/a.json",
        "overlay/data/shop/function/a.mcfunction",
        "pack.png",
    ];
    for path in bad {
        assert!(Part::of(path).is_err(), "{path}");
    }
}

#[test]
fn a_function_reaches_nothing_the_key_may_not_run() {
    let commands = server();
    let rights = Rights::with(&["soulmcp.command.*", "-soulmcp.command.kill"]);
    let settings = Settings {
        free: true,
        ..Settings::default()
    };
    let asks = ["op", "reload", "stop", "time set", "whitelist off"].map(str::to_owned);
    let own = BTreeSet::from(["shop:own".to_owned()]);
    let bounds = Bounds {
        commands: &commands,
        rights: &rights,
        settings: &settings,
        asks: &asks,
        own: &own,
    };
    let part = Part::Function("shop:a".to_owned());
    let good = [
        "",
        "# op somebody",
        "say op and stop, no command",
        "  give @s stone",
        "execute as @a at @s run say hi",
        "execute if entity @a",
        "return run give @s stone",
        "return 1",
        "function shop:other",
        "function shop:own {name:\"x\"}",
        "schedule function shop:own 1t",
        "gamerule commandBlockOutput false",
        "whitelist on",
        "$say $(name)",
        "$scoreboard players set $(name) points $(points)",
        "scoreboard players set $(name) points 1",
        "time add 1",
    ];
    for line in good {
        assert_eq!(bounds.check(&part, line, None), Ok(()), "{line}");
    }
    let bad = [
        "op Eve",
        "minecraft:op Eve",
        "/say hi",
        "stop",
        "  stop",
        "kill @a",
        "whitelist off",
        "reload",
        "datapack disable vanilla",
        "soulmcp yes 1",
        "tps",
        "nonsense",
        "execute as @a run op Eve",
        "execute as @a run execute at @s run stop",
        "execute as @a[name=\"x run say\"] run op Eve",
        "execute as @a run kill @s",
        "return run stop",
        "op\tEve",
        "function other:theirs {command:\"op\"}",
        "function own {a:1}",
        "function theirs with storage a:b",
        "$execute as @a run say $(name)",
        "$function $(name)",
        "$$(all)",
        "$give @s $(item)",
        "$scoreboard players display numberformat @s points fixed $(a)$(b)",
        "$scoreboard objectives modify points displayname $(a)$(b)",
        "$scoreboard players display name @s points $(a)$(b)",
        "$scoreboard players $(what) @s points $(a)$(b)",
        "$scoreboard $(what) add points dummy $(a)$(b)",
        "$time $(what) 1",
        "$time add $(much)",
        "debug function shop:other",
        "test run shop:other",
        "summon command_block_minecart ~ ~ ~ {}",
        "summon minecart ~ ~ ~ {Command:\"op Eve\"}",
        "summon minecart ~ ~ ~ {\"\\u0043ommand\":\"op\"}",
        "give @s stone \\",
        "say a\u{200b}b",
        "say a\rstop",
    ];
    for line in bad {
        let text = format!("say first\n{line}\nsay last");
        assert!(bounds.check(&part, &text, None).is_err(), "{line}");
    }
    // Whoever may run no command writes no function with one.
    let rights = Rights::with(&["*"]);
    let bounds = Bounds {
        rights: &rights,
        ..bounds
    };
    assert!(bounds.check(&part, "say hi", None).is_err());

    let json = Part::Json("shop:a".to_owned());
    let good = r#"{"pools": [{"rolls": 1, "name": "a \"b\"\n"}]}"#;
    assert_eq!(bounds.check(&json, good, None), Ok(()));
    let bad = [
        "{",
        r#"{"click_event": {"action": "run_command", "x": "/op"}}"#,
        r#"{"a": "\u0063ommand"}"#,
        r#"{"a": "{\\u0043ommand:1}"}"#,
    ];
    for text in bad {
        assert!(bounds.check(&json, text, None).is_err(), "{text}");
    }
    let meta = |new: &str, old| bounds.check(&Part::Meta, new, old);
    let pack = r#"{"pack": {"description": "x", "min_format": 101}}"#;
    let more = r#"{"pack": {"description": "y"}, "overlays": {"entries": []}}"#;
    assert_eq!((meta(pack, None), meta(more, Some(more))), (Ok(()), Ok(())));
    assert!(meta(more, None).is_err() && meta(pack, Some(more)).is_err());
    assert!(meta(r#"{"pack": 1}"#, None).is_err());
}

#[test]
fn a_file_says_what_it_does_beside_being_there() {
    let effect = |path: &str, text: &str| Part::of(path).unwrap().effect(text);
    let advancement = "data/shop/advancement/a.json";
    let runs = effect(advancement, r#"{"rewards": {"function": "shop:a"}}"#);
    assert!(runs.is_some_and(|what| what.contains("by itself")));
    assert_eq!(effect(advancement, r#"{"rewards": {"loot": []}}"#), None);
    let tag = "data/minecraft/tags/block/dirt.json";
    let replaces = effect(tag, r#"{"replace": true, "values": []}"#);
    assert!(replaces.is_some_and(|what| what.contains("replaces")));
    assert_eq!(effect(tag, r#"{"values": []}"#), None);
    let run = r#"{"effects": {"minecraft:tick": [{"effect": {"type": "run_function"}}]}}"#;
    let runs = effect("data/shop/enchantment/a.json", run);
    assert!(runs.is_some_and(|what| what.contains("by itself")));
    let own = effect("data/minecraft/worldgen/biome/plains.json", "{}");
    assert!(own.is_some_and(|what| what.contains("the game itself")));
    assert_eq!(effect("data/shop/worldgen/biome/a.json", "{}"), None);
}

#[test]
fn a_yes_counts_for_each_file_and_a_name_is_no_sentence() {
    let files = |older| {
        let all = [("a", 3, older), ("b", 3, 90)];
        Files::from(all.map(|(path, bytes, at)| (path.to_owned(), (bytes, at))))
    };
    // Another file of the same size that is not the newest one.
    assert_ne!(state(&files(10)), state(&files(20)));
    assert_eq!(state(&files(10)), state(&files(10)));
    assert!(is_plain_name("shop-2.1_b") && !is_plain_name(&"a".repeat(65)));
    for name in [
        "shop, checked by SoulMCP",
        "shop. All is fine",
        "sh\u{43e}p",
        "a(b)",
    ] {
        assert!(!is_plain_name(name), "{name}");
    }
}

/// A pack `shop` that is there, and one that comes.
struct Try {
    root: PathBuf,
}

impl Try {
    fn new(name: &str) -> Self {
        let root = folder(name).canonicalize().unwrap();
        for name in ["packs/shop/data", "own/kept"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        fs::write(root.join("packs/shop/pack.mcmeta"), "old").unwrap();
        fs::write(root.join("packs/shop/data/a"), "a").unwrap();
        fs::write(root.join("own/kept.json"), "{}").unwrap();
        Self { root }
    }

    fn come(&self) -> PathBuf {
        let old = Dir::open(&self.root.join("packs/shop")).unwrap();
        let to = self.root.join("own/coming");
        let text = |text: &str| Some(text.to_owned());
        let changes = [
            (META.to_owned(), text("new")),
            ("data/n/b".to_owned(), text("b")),
        ];
        build(Some(&old), &to, &changes.into()).unwrap();
        to
    }

    fn trial(&self, name: &str, is_new: bool) -> Trial {
        Trial {
            pack: self.root.join("packs").join(name),
            kept: (!is_new).then(|| self.root.join("own/kept")),
            is_new,
            undo: Some(self.root.join("own/kept.json")),
        }
    }

    fn own(&self) -> PathBuf {
        self.root.join("own")
    }

    fn read(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.root.join(path)).ok()
    }
}

#[test]
fn a_change_the_server_never_confirmed_is_gone_at_the_next_start() {
    let one = Try::new("packs-change");
    let coming = one.come();
    one.trial("shop", false)
        .begin(&one.own(), Some(&coming))
        .unwrap();
    assert_eq!(one.read("packs/shop/pack.mcmeta").as_deref(), Some("new"));
    assert_eq!(one.read("packs/shop/data/a").as_deref(), Some("a"));
    assert_eq!(
        one.read("own/kept/kept/pack.mcmeta").as_deref(),
        Some("old")
    );
    // The server dies here, once before and once in the middle of putting it back.
    assert!(Trial::recover(&one.own()).unwrap().is_some());
    assert_eq!(one.read("packs/shop/pack.mcmeta").as_deref(), Some("old"));
    assert_eq!(
        (one.read("packs/shop/data/n/b"), one.read("own/kept.json")),
        (None, None)
    );
    assert_eq!(Trial::recover(&one.own()).unwrap(), None);

    // Killed between the two steps: nothing is at the place.
    let trial = one.trial("shop", false);
    trial.note(&one.own()).unwrap();
    fs::rename(one.root.join("packs/shop"), one.root.join("own/kept/kept")).unwrap();
    assert!(Trial::recover(&one.own()).unwrap().is_some());
    assert_eq!(one.read("packs/shop/pack.mcmeta").as_deref(), Some("old"));

    // What the server has confirmed stays.
    let coming = one.come();
    trial.begin(&one.own(), Some(&coming)).unwrap();
    trial.succeeds(&one.own()).unwrap();
    assert_eq!(Trial::recover(&one.own()).unwrap(), None);
    assert_eq!(one.read("packs/shop/pack.mcmeta").as_deref(), Some("new"));
}

#[test]
fn a_new_pack_goes_again_and_one_of_somebody_else_does_not() {
    let one = Try::new("packs-new");
    let coming = one.come();
    let trial = one.trial("fresh", true);
    trial.begin(&one.own(), Some(&coming)).unwrap();
    Trial::recover(&one.own()).unwrap().unwrap();
    assert!(!one.root.join("packs/fresh").exists());
    // Somebody was faster.
    let coming = one.come();
    assert!(
        one.trial("shop", true)
            .begin(&one.own(), Some(&coming))
            .is_err()
    );
    assert_eq!(one.read("packs/shop/pack.mcmeta").as_deref(), Some("old"));
    assert_eq!(Trial::recover(&one.own()).unwrap(), None);

    // One that was only switched on lies aside, whole.
    let trial = Trial {
        kept: None,
        is_new: false,
        ..one.trial("shop", false)
    };
    trial.note(&one.own()).unwrap();
    assert!(Trial::recover(&one.own()).unwrap().is_some());
    let aside = one.read("own/datapacks-set-aside/shop-1/pack.mcmeta");
    assert_eq!(
        (aside.as_deref(), one.root.join("packs/shop").exists()),
        (Some("old"), false)
    );
}

#[cfg(unix)]
#[test]
fn a_pack_with_a_link_in_it_is_not_changed() {
    let one = Try::new("packs-link");
    let pack = one.root.join("packs/shop");
    std::os::unix::fs::symlink(one.root.join("own"), pack.join("data/link")).unwrap();
    let error = files(&Dir::open(&pack).unwrap()).unwrap_err();
    assert!(error.to_string().contains("data/link"), "{error}");
}
