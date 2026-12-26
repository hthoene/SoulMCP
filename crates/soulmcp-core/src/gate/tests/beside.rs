//! Resources, prompts and events: all of them lean on the functions of the key.

use soulkit_api::tools::{Kind, Prompt, Resource};

use super::*;
use crate::events::{Event, JOBS};
use crate::register::More;

/// Our kinds, and a plugin with something of each.
fn stocked(name: &str) -> Server {
    let server = server(name);
    let tools = [
        Tool::read("events.wait", "It waits."),
        Tool::read("jobs.wait", "It waits for a job."),
        Tool::danger("sample.destroys", "It destroys a number.").of::<Input, Input>(),
    ];
    let ours = Source {
        more: Arc::new(More {
            kinds: vec![Kind::new(
                JOBS,
                "A job of yours goes on or ends.",
                "jobs.wait",
            )],
            ..More::default()
        }),
        ..Source::new(None, tools)
    };
    let tools = [
        Tool::read("prices", "All prices.").of::<Input, Input>(),
        Tool::change("sell", "Sells."),
    ];
    let shop = Source {
        guide: Some("Ask first.".to_owned()),
        more: Arc::new(More {
            resources: vec![
                Resource::new("list", "All prices.", "prices").with(Input { number: Some(3) }),
            ],
            prompts: vec![
                Prompt::new("offer", "Sells something.", "Sell {item}.")
                    .blank("item", "What.")
                    .needs("sell"),
            ],
            kinds: vec![Kind::new("sold", "Something is sold.", "prices").foreign()],
        }),
        ..Source::new(Some("shop"), tools)
    };
    server.core.offer(vec![ours, shop]);
    for right in ["events.wait", "jobs.wait", "shop.*"] {
        server.change(Change::Right(Entry::parse(right).unwrap()));
    }
    server
}

fn sold(text: &str) -> Event {
    Event {
        kind: "shop.sold".to_owned(),
        at: 86_400,
        fields: json!({ "by": text }),
        ..Event::default()
    }
}

impl Server {
    fn right(&self, right: &str) {
        self.change(Change::Right(Entry::parse(right).unwrap()));
    }

    /// Asks as the newest version does.
    fn modern(&self, method: &str, name: &str, params: &Value) -> Value {
        let mut params = params.clone();
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": modern::VERSION,
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let head = |header: &str| match header {
            "mcp-protocol-version" => Some(modern::VERSION),
            "mcp-method" => Some(method),
            "mcp-name" => Some(name),
            _ => None,
        };
        let (core, visitor, (kept, _)) = (&self.core, self.visitor(), mpsc::channel());
        let body = body.to_string();
        let way = &mut Kept(kept);
        let answer = self
            .gate
            .answer(core, &self.runner, &visitor, head, body.as_bytes(), way);
        answer.unwrap().message.unwrap()
    }

    fn poll(&self, name: &str, cursor: &Value) -> Value {
        self.modern(
            "events/poll",
            name,
            &json!({ "name": name, "cursor": cursor }),
        )
    }
}

#[test]
fn a_resource_is_read_with_the_right_of_its_function() {
    let server = stocked("resources");
    let list = server.ask("resources/list", &json!({}));
    let list = &list["result"]["resources"];
    assert_eq!(list[0]["uri"], "soulmcp://shop/list");
    assert_eq!(list[1]["uri"], "soulmcp://guide/shop");
    let read = |uri: &str| server.ask("resources/read", &json!({ "uri": uri }));
    let one = &read("soulmcp://shop/list")["result"]["contents"][0];
    assert_eq!(one["text"], "{\"number\":3}");
    assert_eq!(
        server.journal(),
        [("done".to_owned(), "shop.prices".to_owned())]
    );
    let guide = &read("soulmcp://guide/shop")["result"]["contents"][0];
    assert_eq!(guide["text"], "Ask first.");
    let modern = server.modern(
        "resources/read",
        "soulmcp://shop/list",
        &json!({ "uri": "soulmcp://shop/list" }),
    );
    assert_eq!(modern["result"]["ttlMs"], 0);

    server.right("-shop.prices");
    for uri in ["soulmcp://shop/list", "soulmcp://shop/nothing", "x"] {
        let error = &read(uri)["error"];
        assert_eq!(
            (&error["code"], &error["data"]["uri"]),
            (&json!(-32602), &json!(uri))
        );
    }
    let list = server.ask("resources/list", &json!({}));
    assert_eq!(list["result"]["resources"].as_array().unwrap().len(), 1);
    let none = server.ask("resources/templates/list", &json!({}));
    assert_eq!(none["result"]["resourceTemplates"], json!([]));
}

#[test]
fn a_prompt_is_filled_in_and_goes_with_what_it_needs() {
    let server = stocked("prompts");
    let list = server.ask("prompts/list", &json!({}));
    let prompt = &list["result"]["prompts"][0];
    assert_eq!(
        (&prompt["name"], &prompt["arguments"][0]["required"]),
        (&json!("shop_offer"), &json!(true))
    );
    let get = |given: Value| {
        server.ask(
            "prompts/get",
            &json!({ "name": "shop_offer", "arguments": given }),
        )
    };
    let filled = get(json!({ "item": "dirt" }));
    assert_eq!(
        filled["result"]["messages"][0]["content"]["text"],
        "Sell dirt."
    );
    for wrong in [
        json!({}),
        json!({ "item": "a", "x": "b" }),
        json!({ "item": 1 }),
    ] {
        assert_eq!(get(wrong)["error"]["code"], -32602);
    }
    server.right("-shop.sell");
    let list = server.ask("prompts/list", &json!({}));
    assert_eq!(list["result"]["prompts"], json!([]));
    assert_eq!(get(json!({ "item": "dirt" }))["error"]["code"], -32602);
}

#[test]
fn an_agent_that_waits_is_told_at_once_and_only_what_it_may_hear() {
    let server = stocked("waits");
    server.gate.events.tell(sold("nobody listens"));
    let heard = thread::scope(|scope| {
        let waits = scope.spawn(|| server.call("events_wait", &json!({})));
        while !server.gate.events.is_followed("shop.sold") {
            thread::yield_now();
        }
        server
            .gate
            .events
            .tell(sold("Bob\u{202e} from 198.51.100.7"));
        waits.join().unwrap()
    });
    let heard = &heard["result"]["structuredContent"];
    assert_eq!(heard["events"][0], json!({ "by": "Bob from <address 1>" }));
    assert!(server.usage().is_under_influence(Instant::now()));

    // Whoever loses the right hears nothing more, though it waits already.
    let begun = Instant::now();
    let refused = thread::scope(|scope| {
        let waits = scope.spawn(|| server.says("events_wait", &json!({})));
        thread::sleep(Duration::from_millis(50));
        server.right("-shop.prices");
        server.right("-jobs.wait");
        server.gate.events.tell(sold("too late"));
        waits.join().unwrap()
    });
    assert!(refused.contains("may not hear"), "{refused}");
    assert!(begun.elapsed() < Duration::from_secs(5));
    // And nobody follows it then.
    server.gate.tidy(&server.core, &server.runner);
    assert_eq!(server.gate.events.followed(), [""; 0]);
}

#[test]
fn whoever_shows_an_old_secret_waits_no_longer() {
    let server = stocked("renewed");
    let answer = thread::scope(|scope| {
        let waits = scope.spawn(|| server.says("events_wait", &json!({})));
        while !server.gate.events.is_followed("shop.sold") {
            thread::yield_now();
        }
        server.change(Change::Secret(hash("another"), None));
        server.gate.events.tell(sold("Bob"));
        waits.join().unwrap()
    });
    assert!(!answer.contains("Bob"), "{answer}");
}

#[test]
fn events_can_be_polled_as_mcp_describes_it() {
    let server = stocked("polled");
    let found = server.modern("server/discover", "", &json!({}));
    let more = &found["result"]["capabilities"]["extensions"];
    assert_eq!(more["io.modelcontextprotocol/events"]["listChanged"], true);
    let list = server.modern("events/list", "", &json!({}));
    let kinds = list["result"]["events"].as_array().unwrap();
    let names: Vec<_> = kinds.iter().map(|kind| &kind["name"]).collect();
    assert_eq!(names, ["jobs.changed", "shop.sold"]);

    let first = server.poll("shop.sold", &Value::Null);
    let cursor = &first["result"]["cursor"];
    assert_eq!(first["result"]["events"], json!([]));
    server.gate.events.tell(sold("Bob"));
    let next = server.poll("shop.sold", cursor);
    let next = &next["result"];
    assert_eq!(next["events"][0]["data"], json!({ "by": "Bob" }));
    assert_eq!(next["events"][0]["timestamp"], "1970-01-02T00:00:00Z");
    assert_eq!(
        (&next["truncated"], &next["hasMore"]),
        (&json!(false), &json!(false))
    );
    assert_eq!(
        server.poll("shop.sold", &json!("1"))["result"]["truncated"],
        true
    );
    assert_eq!(
        server.poll("shop.sold", &json!("x"))["error"]["code"],
        -32602
    );
    assert_eq!(server.poll("shop.gone", cursor)["error"]["code"], -32023);
    // Old ones are left out if the program wants that.
    let old = json!({ "name": "shop.sold", "cursor": cursor, "maxAgeMs": 1000 });
    let old = server.modern("events/poll", "shop.sold", &old);
    assert_eq!(
        (&old["result"]["events"], &old["result"]["truncated"]),
        (&json!([]), &json!(true))
    );

    server.right("-shop.prices");
    assert_eq!(server.poll("shop.sold", cursor)["error"]["code"], -32023);
    server.right("-events.wait");
    let list = server.modern("events/list", "", &json!({}));
    assert_eq!(list["result"]["events"], json!([]));
}

#[test]
fn a_key_hears_how_its_job_goes_on() {
    let server = stocked("jobs");
    let first = server.poll(JOBS, &Value::Null)["result"]["cursor"].clone();
    server.call("sample_destroys", &json!({ "number": 9 }));
    let job = server.gate.jobs.take(1, Instant::now()).unwrap();
    server
        .gate
        .work(&server.core, &server.runner, &job, Some("Ann"));
    let news = server.poll(JOBS, &first);
    let events = news["result"]["events"].as_array().unwrap();
    let states: Vec<_> = events.iter().map(|event| &event["data"]["state"]).collect();
    assert_eq!(states, ["running", "done"]);
    // Another key hears of none of it.
    let id = server
        .core
        .create("other", "none", secret(), 0, By::Console)
        .unwrap();
    let other = Server { id, ..server };
    let news = other.poll(JOBS, &first);
    assert_eq!(news["result"]["events"], json!([]));
}

impl Server {
    /// Asks as a program that knows tasks.
    fn with_tasks(&self, visitor: &Visitor, method: &str, name: &str, params: &Value) -> Value {
        let mut params = params.clone();
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": modern::VERSION,
            "io.modelcontextprotocol/clientCapabilities": { "extensions": { modern::TASKS: {} } },
        });
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let head = |header: &str| match header {
            "mcp-protocol-version" => Some(modern::VERSION),
            "mcp-method" => Some(method),
            "mcp-name" => Some(name),
            _ => None,
        };
        let (kept, _) = mpsc::channel();
        let body = body.to_string();
        let way = &mut Kept(kept);
        let answer = self.gate.answer(
            &self.core,
            &self.runner,
            visitor,
            head,
            body.as_bytes(),
            way,
        );
        answer.unwrap().message.unwrap()
    }
}

#[test]
fn a_long_call_goes_on_as_a_task_of_its_key() {
    let mut server = server("tasks");
    for right in ["jobs.wait", "jobs.cancel"] {
        server.right(right);
    }
    server.gate.quick = Duration::from_millis(300);
    while_working(&server, || {
        let own = server.visitor();
        let call = json!({ "name": "sample_digs", "arguments": { "number": 3 } });
        let begun = server.with_tasks(&own, "tools/call", "sample_digs", &call);
        let task = &begun["result"];
        assert_eq!(
            (&task["resultType"], &task["status"]),
            (&json!("task"), &json!("working"))
        );
        let id = task["taskId"].as_str().unwrap();
        let about = json!({ "taskId": id });
        let get = |visitor: &Visitor| server.with_tasks(visitor, "tasks/get", id, &about);
        let now = get(&own);
        assert_eq!(now["result"]["statusMessage"], "half way down, 50 %");
        // Another key has nothing of it, and a program that does not know tasks is sent none.
        let hash = crate::key::hash("another");
        let other = server.core.create("other", "full", hash, 0, By::Console);
        let id_of_other = other.unwrap();
        let other = Visitor {
            id: id_of_other,
            hash,
            ..server.visitor()
        };
        assert_eq!(get(&other)["error"]["code"], code::PARAMS);
        let plain = server.modern("tasks/get", id, &about);
        assert_eq!(plain["error"]["code"], code::CANNOT);
        let plain = server.modern("tools/call", "sample_digs", &call);
        assert_eq!(plain["result"]["structuredContent"]["job"], 1);

        server.with_tasks(&own, "tasks/cancel", id, &about);
        server.end_of(1);
        let end = get(&own);
        assert_eq!(end["result"]["status"], "cancelled");
        assert!(
            end["result"]["ttlMs"].as_u64().unwrap() >= 3_600_000,
            "{end}"
        );
        // One that is quick is no task, and one that ends has the answer of the call.
        let call = json!({ "name": "sample_digs", "arguments": { "number": 4 } });
        let begun = server.with_tasks(&own, "tools/call", "sample_digs", &call);
        let id = begun["result"]["taskId"].as_str().unwrap();
        server.runner.is_over.store(true, Ordering::Release);
        server.end_of(2);
        let end = server.with_tasks(&own, "tasks/get", id, &json!({ "taskId": id }));
        assert_eq!(end["result"]["status"], "completed");
        assert_eq!(end["result"]["result"]["structuredContent"]["number"], 1);
    });
}
