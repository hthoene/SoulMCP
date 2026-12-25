use soulkit::testing::folder;

use super::*;
use crate::key::hash;
use soulkit_api::tools::Tool;

const FUNCTIONS: [&str; 5] = [
    "me",
    "players.list",
    "players.kick",
    "worlds.get",
    "files.read",
];

fn ours() -> Source {
    let tool = |name: &str| Tool::read(name, "It reads.");
    Source::new(None, FUNCTIONS.map(tool))
}

fn shop(tools: &[&str]) -> Source {
    let tool = |name: &&str| Tool::read(*name, "It reads.");
    Source {
        guide: Some("Buy low.".to_owned()),
        ..Source::new(Some("shop"), tools.iter().map(tool))
    }
}

fn open(test: &str) -> Core {
    let (core, problems) = Core::open(&folder(test));
    assert_eq!(problems, []);
    assert_eq!(core.offer(vec![ours()]), []);
    core
}

fn names(core: &Core, id: &str) -> Vec<String> {
    let view = core.view(id).unwrap();
    view.functions()
        .map(|function| function.name.clone())
        .collect()
}

fn right(text: &str) -> Change {
    Change::Right(Entry::parse(text).unwrap())
}

#[test]
fn what_is_forbidden_is_as_unknown_as_what_does_not_exist() {
    let core = open("core-forbidden");
    let id = core.create("a", "full", hash("x"), 0, By::Console).unwrap();
    core.change(&id, right("-players.*"), By::Console).unwrap();
    let view = core.view(&id).unwrap();
    for function in core.register().functions() {
        let is_listed = view.functions().any(|one| one.name == function.name);
        let is_allowed = core.explain(&id, &function.name).unwrap().is_yes();
        assert_eq!(view.find(&function.called).is_some(), is_listed);
        assert_eq!(
            (is_listed, is_allowed),
            (function.group() != "players", is_listed)
        );
    }
    assert!(view.find("players_ban").is_none() && view.find("players_kick").is_none());
}

#[test]
fn each_change_counts_at_once() {
    let core = open("core-at-once");
    let id = core.create("a", "look", hash("x"), 0, By::Console).unwrap();
    assert_eq!(names(&core, &id), ["me", "players.list", "worlds.get"]);
    core.change(&id, right("-me"), By::Console).unwrap();
    assert_eq!(names(&core, &id), ["players.list", "worlds.get"]);
    core.change(&id, Change::Reset(Entry::parse("me").unwrap()), By::Console)
        .unwrap();
    core.change(&id, right("shop.*"), By::Console).unwrap();
    core.offer(vec![ours(), shop(&["price"])]);
    assert_eq!(
        names(&core, &id),
        ["me", "players.list", "shop.price", "worlds.get"]
    );
    assert_eq!(core.view(&id).unwrap().guide("shop"), Some("Buy low."));
    core.offer(vec![ours()]);
    let settings = "[functions]\noff = ['worlds.*']\n[levels.few]\nrights = ['me', 'worlds.*']";
    std::fs::write(core.folder().join("config.toml"), settings).unwrap();
    assert_eq!(core.reload(), []);
    assert_eq!(names(&core, &id), ["me", "players.list"]);
    assert!(matches!(
        core.explain(&id, "worlds.get"),
        Some(Answer::Off(_))
    ));
    core.change(&id, Change::Level("few".to_owned()), By::Console)
        .unwrap();
    assert_eq!(names(&core, &id), ["me"]);
    core.remove(&id).unwrap();
    assert!(core.view(&id).is_none());
}

#[test]
fn a_player_gives_only_what_they_may_do_themself() {
    let core = open("core-player");
    let may = |node: &str| ["soulmcp.fn.me", "soulmcp.fn.players.kick"].contains(&node);
    let ann = By::Player {
        id: "ann",
        may: &may,
    };
    let key = |change, by| core.change("nobody", change, by).unwrap_err().key;
    assert_eq!(key(Change::Pause, ann), "key.unknown");
    let refused = core.create("a", "full", hash("x"), 0, ann).unwrap_err();
    assert_eq!(refused.key, "key.only-console");
    let id = core.create("a", "look", hash("x"), 0, ann).unwrap();
    assert_eq!(names(&core, &id), ["me"]);
    core.change(&id, right("*"), ann).unwrap();
    assert_eq!(names(&core, &id), ["me", "players.kick"]);
    // Ann could do that, but had no say in it.
    core.offer(vec![ours(), shop(&["price"])]);
    assert_eq!(names(&core, &id), ["me", "players.kick"]);
    let refused = |change, by| core.change(&id, change, by).unwrap_err().key;
    assert_eq!(refused(right("soulmcp.see.private"), ann), "key.not-held");
    assert_eq!(refused(right("soulmcp.command.*"), ann), "key.not-held");
    assert_eq!(
        refused(Change::Confirm(Confirm::Never), ann),
        "key.only-console"
    );
    // Somebody who may do less gets no secret of this key.
    let nothing = By::Player {
        id: "ben",
        may: &|_| false,
    };
    assert_eq!(
        refused(Change::Secret(hash("y"), None), nothing),
        "key.not-held"
    );
    core.change(&id, Change::Secret(hash("y"), None), ann)
        .unwrap();
    assert_eq!(core.keys().get(&id).unwrap().rights.len(), 1);

    let strong = core.create("b", "full", hash("x"), 0, By::Console).unwrap();
    for change in [
        right("me"),
        Change::Secret(hash("y"), None),
        Change::Level("look".to_owned()),
    ] {
        assert_eq!(
            core.change(&strong, change, ann).unwrap_err().key,
            "key.of-console"
        );
    }
    core.change(&strong, right("-files.*"), ann).unwrap();
    // Tighter is always possible, looser again only on the console.
    let limits = |calls| {
        Change::Limits(key::OwnLimits {
            calls_a_minute: calls,
            ..key::OwnLimits::default()
        })
    };
    let steps = [
        (Change::Pause, Change::Resume),
        (
            Change::Confirm(Confirm::All),
            Change::Confirm(Confirm::Danger),
        ),
        (limits(Some(5)), limits(Some(0))),
        (limits(Some(5)), limits(None)),
    ];
    for (tighter, looser) in steps {
        core.change(&strong, tighter, ann).unwrap();
        let refused = core.change(&strong, looser.clone(), ann).unwrap_err();
        assert_eq!(refused.key, "key.of-console");
        core.change(&strong, looser.clone(), By::Console).unwrap();
        // A key of their own they may loosen.
        core.change(&id, looser, ann).unwrap();
    }
    assert!(!names(&core, &strong).contains(&"files.read".to_owned()));
}

#[test]
fn what_the_console_has_set_only_the_console_loosens() {
    let core = open("core-held");
    let ann = By::Player {
        id: "ann",
        may: &|_| true,
    };
    let id = core.create("a", "look", hash("x"), 0, ann).unwrap();
    let limits = |calls| {
        Change::Limits(key::OwnLimits {
            calls_a_minute: calls,
            ..key::OwnLimits::default()
        })
    };
    let steps = [
        (Change::Pause, Change::Resume),
        (
            Change::Confirm(Confirm::All),
            Change::Confirm(Confirm::Danger),
        ),
        (limits(Some(5)), limits(None)),
        (right("-me"), right("me")),
        (right("-me"), Change::Reset(Entry::parse("me").unwrap())),
        (right("-me"), Change::Level("moderate".to_owned())),
    ];
    for (bound, looser) in steps {
        // What a player has set they take back themself, whoever has made the key.
        if !matches!(bound, Change::Right(_)) {
            core.change(&id, bound.clone(), ann).unwrap();
            core.change(&id, looser.clone(), ann).unwrap();
        }
        core.change(&id, bound.clone(), By::Console).unwrap();
        // Also after a start, and if the player has set the same again.
        assert_eq!(core.reload(), []);
        core.change(&id, bound, ann).unwrap();
        let refused = core.change(&id, looser.clone(), ann).unwrap_err();
        assert_eq!(refused.key, "key.of-console", "{looser:?}");
        core.change(&id, looser, By::Console).unwrap();
    }
    core.change(&id, Change::Pause, ann).unwrap();
    core.change(&id, Change::Resume, ann).unwrap();
}

#[test]
fn a_damaged_file_is_not_written_over() {
    let core = open("core-damaged");
    core.create("a", "look", hash("x"), 0, By::Console).unwrap();
    let file = core.folder().join("keys.toml");
    std::fs::write(&file, "[keys.k1]\nname = 'a'").unwrap();
    assert_eq!(core.reload().len(), 1);
    let refused = core
        .create("b", "look", hash("x"), 0, By::Console)
        .unwrap_err();
    assert_eq!(refused.key, "keyfile.damaged");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "[keys.k1]\nname = 'a'"
    );
}

#[test]
fn worlds_need_the_rights_and_the_list_of_the_key() {
    let folder = folder("core-worlds");
    let (secret, name) = (key::hex(&hash("x")), "name = 'a'\nlevel = 'look'");
    let text = format!(
        "[keys.k1]\n{name}\nworlds = ['event_*', 'creative']\nsecret-sha256 = '{secret}'\n\
         rights = ['-soulmcp.world.event_2']\n[keys.k2]\n{name}\nsecret-sha256 = '{secret}'\n"
    );
    std::fs::write(folder.join("keys.toml"), text).unwrap();
    let (core, problems) = Core::open(&folder);
    assert_eq!(problems, []);
    let view = core.view("k1").unwrap();
    let worlds = ["creative", "creative2", "event_1", "event_2", "world"];
    assert_eq!(
        worlds.map(|w| view.rights.may_touch(w)),
        [true, false, true, false, false]
    );
    assert!(core.view("k2").unwrap().rights.may_touch("world"));
    assert!(!view.rights.sees_private());
}

#[test]
fn a_plugin_counts_only_if_somebody_lets_it() {
    let core = open("core-plugins");
    let id = core.create("a", "full", hash("x"), 0, By::Console).unwrap();
    let has_price = || names(&core, &id).contains(&"shop.price".to_owned());
    core.offer(vec![ours(), shop(&["price"])]);
    assert!(has_price() && core.waiting_plugins().is_empty());
    assert_eq!(core.allow_plugin("shop", false), []);
    assert!(!has_price() && core.waiting_plugins().is_empty());

    // The operator wants to be asked, and nobody has decided about the shop.
    core.settings.change(|settings| {
        settings.functions.new = NewPlugins::Wait;
        settings.functions.plugins.clear();
    });
    assert_eq!(core.reload(), []);
    assert!(!has_price() && core.waiting_plugins() == ["shop"]);
    assert!(names(&core, &id).contains(&"me".to_owned()));
    assert_eq!(core.allow_plugin("shop", true), []);
    assert!(has_price() && core.waiting_plugins().is_empty());
    // It is in the file, for the next start.
    assert_eq!(core.reload(), []);
    assert!(has_price());
}
