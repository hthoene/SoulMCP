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
    let area = |x| Change::Area(Area::new("a", [0; 3], [x, 9, 9]));
    let blocks = |most| {
        Change::Limits(key::OwnLimits {
            blocks_an_hour: most,
            ..key::OwnLimits::default()
        })
    };
    let steps = [
        (Change::Pause, Change::Resume),
        (blocks(Some(5)), blocks(Some(0))),
        (area(9), Change::Area(None)),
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
    // Another place is no part of the one before, and a smaller one is.
    core.change(&id, area(9), By::Console).unwrap();
    for other in [area(10), area(-1)] {
        let refused = core.change(&id, other, ann).unwrap_err();
        assert_eq!(refused.key, "key.of-console");
    }
    core.change(&id, area(8), ann).unwrap();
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

#[test]
fn from_afar_nobody_does_what_only_the_console_may() {
    let core = open("core-remote");
    let refuses = |id: &str, change, why| {
        let refused = core.change(id, change, By::Remote).unwrap_err();
        assert_eq!(refused.key, why);
    };
    let refused = core.create("b", "full", hash("x"), 0, By::Remote);
    assert_eq!(refused.unwrap_err().key, "key.only-console");
    let id = core.create("a", "look", hash("x"), 0, By::Remote).unwrap();
    // As on the console: a key without the bounds of a player.
    assert_eq!(core.key(&id).unwrap().ceiling, None);
    for change in [right("*"), Change::Level("operate".to_owned())] {
        core.change(&id, change, By::Remote).unwrap();
    }
    let lift = || Change::Lift(vec![crate::lock::Lock::Secrets]);
    refuses(&id, lift(), "key.only-console-lifts");
    refuses(&id, Change::Confirm(Confirm::Never), "key.only-console");
    refuses(&id, Change::Level("full".to_owned()), "key.only-console");
    // The same as lifting a lock.
    refuses(&id, right("soulmcp.see.private"), "key.only-console-lifts");
    // Nor gets anybody there the secret of a key that has more, or widens it.
    for more in [lift(), Change::Level("full".to_owned())] {
        core.change(&id, more, By::Console).unwrap();
        refuses(&id, Change::Secret(hash("y"), None), "key.of-console");
        refuses(&id, right("shop.*"), "key.of-console");
        core.change(&id, right("-shop.*"), By::Remote).unwrap();
        let back = Change::PutBack(vec![crate::lock::Lock::Secrets]);
        core.change(&id, back, By::Remote).unwrap();
    }
}

#[test]
fn only_the_console_lifts_locks_and_all_can_be_put_back() {
    use crate::lock::LOCKS;

    let core = open("core-locks");
    let ann = By::Player {
        id: "ann",
        may: &|_| true,
    };
    let all: Vec<_> = LOCKS.iter().map(|about| about.lock).collect();
    let lifted = |id: &str| -> Vec<_> {
        let view = core.view(id).unwrap();
        view.lifted().map(|about| about.name).collect()
    };
    let mine = core.create("a", "look", hash("x"), 0, ann).unwrap();
    let strong = core.create("b", "full", hash("x"), 0, By::Console).unwrap();
    for id in [&mine, &strong] {
        assert_eq!(lifted(id), [""; 0]);
        let refused = core.change(id, Change::Lift(all.clone()), ann).unwrap_err();
        assert_eq!(refused.key, "key.only-console-lifts");
        for about in LOCKS {
            core.change(id, Change::Lift(vec![about.lock]), By::Console)
                .unwrap();
            assert_eq!(core.reload(), []);
            assert_eq!(lifted(id), [about.name]);
            // A player gets neither its secret nor more for it.
            for change in [Change::Secret(hash("y"), None), right("*")] {
                let refused = core.change(id, change, ann).unwrap_err();
                assert_eq!(refused.key, "key.of-console");
            }
            core.change(id, Change::PutBack(vec![about.lock]), ann)
                .unwrap();
            assert_eq!(lifted(id), [""; 0]);
        }
    }
    // What opened the same before is closed, too.
    let open = Change::Limits(key::OwnLimits {
        jobs_at_once: Some(0),
        questions: Some(9),
        ..key::OwnLimits::default()
    });
    for change in [
        open,
        right("soulmcp.see.private"),
        Change::Confirm(Confirm::Never),
    ] {
        core.change(&strong, change, By::Console).unwrap();
    }
    assert_eq!(lifted(&strong), ["questions", "private"]);
    core.change(&strong, Change::PutBack(all.clone()), By::Console)
        .unwrap();
    let key = core.key(&strong).unwrap();
    assert_eq!(lifted(&strong), [""; 0]);
    assert_eq!(key.asks(), Confirm::Danger);
    assert_eq!(
        (key.limits().jobs_at_once, key.limits().questions),
        (None, Some(9))
    );
    // A narrower choice counts at once, or it would do nothing.
    core.change(&strong, Change::Lift(all), By::Console)
        .unwrap();
    for (change, left) in [
        (Change::Confirm(Confirm::All), LOCKS.len() - 1),
        (right("-soulmcp.see.private"), LOCKS.len() - 2),
        (Change::Limits(key::OwnLimits::default()), LOCKS.len() - 3),
    ] {
        core.change(&strong, change, ann).unwrap();
        assert_eq!(lifted(&strong).len(), left);
    }
}

#[test]
fn only_the_console_lets_the_program_be_asked() {
    let core = open("core-program");
    let ann = By::Player {
        id: "ann",
        may: &|_| true,
    };
    let mine = core.create("a", "look", hash("x"), 0, ann).unwrap();
    for by in [ann, By::Remote] {
        let refused = core.change(&mine, Change::AskProgram(true), by);
        assert_eq!(refused.unwrap_err().key, "key.only-console-asks-program");
    }
    assert!(!core.key(&mine).unwrap().asks_program);
    core.change(&mine, Change::AskProgram(true), By::Console)
        .unwrap();
    assert_eq!(core.reload(), []);
    assert!(core.key(&mine).unwrap().asks_program);
    // Whoever got its secret, or more for it, could agree to that themself.
    for by in [ann, By::Remote] {
        for change in [Change::Secret(hash("y"), None), right("shop.*")] {
            let refused = core.change(&mine, change, by).unwrap_err();
            assert_eq!(refused.key, "key.of-console");
        }
    }
    core.change(&mine, Change::AskProgram(false), ann).unwrap();
    core.change(&mine, right("shop.*"), ann).unwrap();
}

#[test]
fn a_plugin_without_its_functions_is_closed() {
    let closes = |off: &str| {
        let functions = Functions {
            off: vec![off.to_owned()],
            ..Functions::default()
        };
        is_off(&functions, "shop")
    };
    for off in ["shop.*", "soulmcp.fn.shop.*", "sh*", "*"] {
        assert!(closes(off), "{off}");
    }
    for off in ["shop.price", "shop.pr*", "shops.*", "shop"] {
        assert!(!closes(off), "{off}");
    }
}
