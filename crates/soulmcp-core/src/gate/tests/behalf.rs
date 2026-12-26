//! What an agent does for a player, in its area and with its blocks, and how it could try to get
//! more.

use soulkit_api::tools::{Bound, WorldName};

use super::*;
use crate::area::Area;
use crate::trust::Person;

record! {
    struct Build {
        world: Option<WorldName>,
        blocks: Option<u32>,
    }
}

/// Builds as another plugin does: until it has all its blocks or shall stop.
pub fn build(echo: &Echo, call: &Call<'_>) -> Result<Done, Stop> {
    let Data::Fields(fields) = &call.input else {
        return Err(Stop::refused("no fields"));
    };
    let wanted = match fields.get("blocks") {
        Some(Data::Int(blocks)) => blocks.unsigned_abs(),
        _ => 0,
    };
    let mut blocks = call.blocks()?;
    if let Some(blocks) = &mut blocks {
        let is_much = wanted > blocks.most;
        blocks.are(if is_much { 0 } else { wanted });
        if is_much {
            return Err(Stop::Refused(format!("No more than {}.", blocks.most)));
        }
    }
    while wanted == 7 && !echo.is_over.load(Ordering::Acquire) {
        call.go_on()?;
        thread::yield_now();
    }
    let player = call.player.map(|player| player.name.clone());
    Ok(json!({ "for": player, "blocks": wanted }).into())
}

/// A plugin that keeps to everything, one that knows nothing of it, and one without worlds.
fn building(name: &str) -> Server {
    let server = server(name);
    let build = |heeds: &[Bound]| {
        let tool = Tool::change("build", "It builds.")
            .long()
            .heeds(heeds.to_vec());
        tool.of::<Build, Input>()
    };
    let all = [Bound::Player, Bound::Area, Bound::Blocks];
    let offered = [("edit", build(&all)), ("old", build(&[]))];
    let offered = offered.map(|(plugin, tool)| Source::new(Some(plugin), [tool]));
    let shop = Tool::change("sell", "Sells.").of::<Input, Input>();
    let shop = Source::new(Some("shop"), [shop]);
    let ours = Source::new(None, Vec::<Tool>::new());
    server
        .core
        .offer(vec![ours, offered[0].clone(), offered[1].clone(), shop]);
    server.change(Change::Level("full".to_owned()));
    server
}

impl Server {
    fn trusted_by(&self, id: u128, name: &str) {
        let (now, code) = (Instant::now(), "code".to_owned());
        self.gate.trusts.offer(&self.id, id, code, now);
        let name = name.to_owned();
        let person = Person { id, name };
        assert!(self.gate.trusts.accept(&self.id, person, "code", now));
    }
}

#[test]
fn an_agent_builds_for_a_player_only_while_they_trust_it() {
    let mut server = building("behalf");
    // The answer itself, however busy the machine is, and not the number of a job.
    server.gate.quick = Duration::from_secs(60);
    let ask = |input: &Value| server.says("edit_build", input);
    let anna = json!({ "for": "anna" });
    while_working(&server, || {
        assert!(ask(&json!({})).contains("\"for\":null"));
        // Whoever is not there, does not trust it or does not exist: the same words for all.
        let refused = ask(&anna);
        assert!(
            refused.contains("no player anna in the game lets you")
                && refused.contains("Do not do it without `for` instead"),
            "{refused}"
        );
        server
            .gate
            .trusts
            .offer(&server.id, 1, "secret".to_owned(), Instant::now());
        assert_eq!(ask(&anna), refused);
        server.trusted_by(1, "Anna");
        assert!(ask(&anna).contains("\"for\":\"Anna\""));
        assert!(ask(&json!({ "for": "Ben" })).contains("no player Ben"));
        assert!(ask(&json!({ "for": ["Anna"] })).contains("name of a player"));
        // A function that knows no players does not take one, and never builds as if there was none.
        let old = server.says("old_build", &anna);
        assert!(old.contains("does not fit") && old.contains("for"), "{old}");
        // Another key has nothing of it.
        let gate = &server.gate;
        assert!(gate.trusts.find("other", "Anna").is_none());
        gate.trusts.left(1);
        assert_eq!(ask(&anna), refused);
    });
    let lines = server.gate.journal.last(None, 100);
    let built = lines
        .iter()
        .find(|line| line["what"] == "done" && line["for"] == "Anna");
    assert_eq!(built.unwrap()["key"], "helper");
}

#[test]
fn a_build_for_a_player_ends_when_they_leave_or_the_key_is_renewed() {
    let mut server = building("behalf-ends");
    server.gate.quick = Duration::ZERO;
    let input = json!({ "for": "Anna", "blocks": 7 });
    let ends: [fn(&Server); 2] = [
        |server| drop(server.gate.trusts.left(1)),
        |server| drop(server.gate.trusts.end(&server.id, None)),
    ];
    for (number, end) in (1..).zip(ends) {
        server.trusted_by(1, "Anna");
        server.runner.is_over.store(false, Ordering::Release);
        while_working(&server, || {
            server.call("edit_build", &input);
            thread::sleep(Duration::from_millis(20));
            end(&server);
            let far = server.end_of(number);
            assert!(
                far.why
                    .unwrap()
                    .contains("has left the game or does not trust")
            );
        });
    }
    server.trusted_by(1, "Anna");
    server
        .gate
        .renewed(&server.core, &server.runner, &server.id);
    assert_eq!(server.gate.trusts.all().len(), 0);
}

#[test]
fn a_yes_counts_for_the_player_it_was_asked_for() {
    let server = building("behalf-asked");
    server.change(Change::Confirm(Confirm::All));
    let ask = |name: &str| server.says("edit_build", &json!({ "for": name }));
    server.trusted_by(1, "Anna");
    server.trusted_by(2, "Ben");
    ask("Anna");
    ask("Ben");
    ask("Anna");
    // Two questions with the same input, for two players.
    assert_eq!(*server.runner.asked.lock().unwrap(), [1, 2]);
    let text = server.gate.jobs.get(1).unwrap().asked.question.text;
    assert!(text.starts_with("For the player Anna: "), "{text}");
    // Anna leaves before somebody says yes, and comes back without trusting it.
    server.gate.trusts.left(1);
    let end = server.yes(1);
    assert!(end.answer.is_none() && end.why.unwrap().contains("has left the game"));
    assert_eq!(server.yes(2).answer.unwrap()["for"], "Ben");
}

#[test]
fn a_key_with_an_area_calls_nothing_that_would_pass_over_it() {
    let mut server = building("area");
    server.gate.quick = Duration::ZERO;
    let area = |x| Change::Area(Area::new("a", [0, 60, 0], [x, 70, 9]));
    server.change(area(9));
    while_working(&server, || {
        let refused = server.says("old_build", &json!({}));
        assert!(refused.contains("0 60 0 to 9 70 9 in a"), "{refused}");
        server.call("edit_build", &json!({ "blocks": 7 }));
        thread::sleep(Duration::from_millis(20));
        // Moved while it runs: also a wider one ends it.
        server.change(area(10));
        let why = server.end_of(1).why.unwrap();
        assert!(why.contains("may not do this any more"), "{why}");
    });
    // What has no place has nothing to do with it.
    assert!(!server.says("shop_sell", &json!({})).contains("area"));
}

#[test]
fn small_builds_together_stay_within_the_hour() {
    let mut server = building("hour");
    // The answer itself, however busy the machine is, and not the number of a job.
    server.gate.quick = Duration::from_secs(60);
    let limits = |a_call, an_hour| {
        Change::Limits(OwnLimits {
            blocks_a_call: Some(a_call),
            blocks_an_hour: Some(an_hour),
            ..OwnLimits::default()
        })
    };
    server.change(limits(10, 25));
    while_working(&server, || {
        let build = |blocks: u32| server.says("edit_build", &json!({ "blocks": blocks }));
        assert!(build(11).contains("No more than 10."));
        assert!(build(10).contains("10") && build(9).contains('9'));
        // What was refused counts nothing, and the rest is the bound now.
        assert!(build(10).contains("No more than 6."));
        assert!(build(6).contains('6'));
        assert!(build(1).contains("the 25 blocks it may within an hour"));
        server.change(limits(10, 0));
        assert!(build(10).contains("10"));
    });
}
