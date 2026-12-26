use std::fs;
use std::sync::mpsc;
use std::thread;

use soulkit::testing::folder;
use soulkit_api::record;
use soulkit_api::sdk::data;
use soulkit_api::tools::Tool;

use super::*;
use crate::core::{By, Change};
use crate::key::{Hash, Listing, OwnLimits};
use crate::node::Entry;
use crate::protocol::{List, modern};
use crate::register::Source;
use crate::undo::How;

mod behalf;
mod beside;
mod program;

const HERE: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
const AWAY: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(9, 9, 9, 9));

record! {
    /// What the functions of the tests take.
    struct Input {
        /// A number.
        number: Option<u32>,
    }
}

/// Answers what it was given, and keeps what it was asked and told.
#[derive(Default)]
struct Echo {
    asked: Mutex<Vec<u64>>,
    /// Questions that were answered in a program, and whether with a yes.
    settled: Mutex<Vec<(u64, bool)>>,
    begun: Mutex<Vec<(Job, Option<String>)>>,
    /// Long work ends when this is set, or when it shall not go on.
    is_over: AtomicBool,
    log: Mutex<Vec<String>>,
    /// Who has to leave if number 8 is destroyed.
    leaving: Mutex<Vec<&'static str>>,
}

impl Echo {
    fn eight(&self) -> Question {
        let leaving = self.leaving.lock().unwrap();
        let facts = leaving.iter().map(|&who| who.to_owned());
        Question::from(format!("Destroy 8. Has to leave: {}.", leaving.join(", ")))
            .with_facts(facts)
    }
}

impl Runner for Echo {
    fn run(&self, call: Call<'_>) -> Result<Done, Stop> {
        match call.function.name.as_str() {
            "edit.build" => behalf::build(self, &call),
            "events.wait" => {
                let kinds = ["shop.sold".to_owned(), "jobs.changed".to_owned()];
                let heard = call.wait_events(&kinds, None, 10, Duration::from_secs(20))?;
                let events = heard.events.into_iter().map(|event| event.fields);
                Ok(json!({ "events": events.collect::<Vec<_>>() }).into())
            }
            "sample.asks" if !call.is_confirmed => Err(Stop::Ask("The place is Anna's.".into())),
            "sample.breaks" => panic!("on purpose"),
            "sample.destroys" if call.input == data!({ "number": 8 }) => {
                call.still_fits(&self.eight())?;
                Ok(json!({ "number": 8 }).into())
            }
            "sample.digs" => {
                call.is_at(Some(0.5), "half way down");
                while !self.is_over.load(Ordering::Acquire) {
                    call.go_on()?;
                    thread::yield_now();
                }
                Ok(json!({ "number": 1 }).into())
            }
            "sample.unclear" => Err(Stop::Unclear("Gone.".into())),
            "sample.changes" if call.input != Data::Fields(BTreeMap::new()) => {
                let how = How {
                    kind: "call".to_owned(),
                    data: json!({}),
                };
                let kept = call.can_undo(New {
                    about: "The number is changed.".to_owned(),
                    how,
                    kept_bytes: None,
                })?;
                if call.input == data!({ "number": 13 }) {
                    return Err(Stop::refused("No such number."));
                }
                let number = kept.has_happened();
                if call.input == data!({ "number": 14 }) {
                    return Ok(json!({ "text": "x".repeat(30_000) }).into());
                }
                Ok(json!({ "number": number }).into())
            }
            _ => Ok(Done {
                data: data::from_data(call.input),
                picture: None,
            }),
        }
    }

    fn check(&self, call: Call<'_>) -> Result<Option<Question>, Stop> {
        let Data::Fields(fields) = &call.input else {
            return Ok(None);
        };
        match (call.function.name.as_str(), fields.get("number")) {
            ("sample.destroys", Some(Data::Int(0))) => Err(Stop::refused("There is no 0.")),
            ("sample.destroys", Some(Data::Int(8))) => Ok(Some(self.eight())),
            ("sample.destroys", Some(Data::Int(9))) => Ok(Some("Destroy 9 of 10.".into())),
            _ => Ok(None),
        }
    }

    fn beside(&self, job: &Job, person: Option<&str>) -> io::Result<()> {
        let person = person.map(str::to_owned);
        self.begun.lock().unwrap().push((job.clone(), person));
        Ok(())
    }

    fn asked(&self, job: &Job) {
        self.asked.lock().unwrap().push(job.number);
    }

    fn settled(&self, job: &Job, agrees: bool) {
        self.settled.lock().unwrap().push((job.number, agrees));
    }

    fn follows(&self) {}

    fn log(&self, line: &str) {
        self.log.lock().unwrap().push(line.to_owned());
    }
}

const HEARS: [List; 2] = [List::Functions, List::Prompts];

/// A way that keeps what goes through it.
struct Kept(mpsc::Sender<Value>);

impl Way for Kept {
    fn send(&mut self, message: &Value) -> io::Result<()> {
        self.0.send(message.clone()).map_err(io::Error::other)
    }

    fn keep_alive(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn is_gone(&self) -> bool {
        false
    }

    fn keep(&mut self) -> Option<Box<dyn Way + Send>> {
        None
    }

    fn end(&mut self) {}
}

struct Server {
    core: Core,
    gate: Gate,
    runner: Echo,
    id: String,
}

const SECRET: &str = "s";

fn secret() -> Hash {
    hash(SECRET)
}

fn server(name: &str) -> Server {
    let folder = folder(&format!("gate-{name}"));
    let (core, problems) = Core::open(&folder);
    assert_eq!(problems, []);
    let tools = vec![
        Tool::read("sample.reads", "It reads a number.").of::<Input, Input>(),
        Tool::change("sample.changes", "It changes a number.").of::<Input, Input>(),
        Tool::danger("sample.destroys", "It destroys a number.").of::<Input, Input>(),
        Tool::danger("sample.previews", "It says what it would destroy.")
            .title("Destroy")
            .preview()
            .of::<Input, Input>(),
        Tool::change("sample.digs", "It digs for long.")
            .title("Dig")
            .long()
            .of::<Input, Input>(),
        Tool::read("sample.asks", "It asks.").of::<Input, Input>(),
        Tool::read("sample.breaks", "It breaks.").of::<Input, Input>(),
        Tool::change("sample.unclear", "It is unclear.").of::<Input, Input>(),
        Tool::read("sample.chat", "What players say.")
            .foreign()
            .of::<Input, Input>(),
        Tool::read("sample.addresses", "Addresses.")
            .private()
            .of::<Input, Input>(),
        Tool::read("hidden.reads", "Nobody may see this.").of::<Input, Input>(),
        Tool::read("jobs.wait", "It waits for a job."),
        Tool::change("jobs.cancel", "It ends a job."),
    ];
    core.offer(vec![Source::new(None, tools)]);
    let id = core
        .create("helper", "none", secret(), 0, By::Console)
        .unwrap();
    let server = Server {
        gate: Gate {
            quick: Duration::from_millis(20),
            ..Gate::new(&folder, "0")
        },
        core,
        runner: Echo::default(),
        id,
    };
    server.change(Change::Right(Entry::parse("sample.*").unwrap()));
    server
}

impl Server {
    fn change(&self, change: Change) {
        self.core.change(&self.id, change, By::Console).unwrap();
    }

    fn admit(&self, headers: &[(&str, &str)], bearer: &str, from: IpAddr) -> Result<Visitor, u16> {
        let head = |name: &str| {
            let mut headers = headers.iter();
            headers
                .find(|(known, _)| *known == name)
                .map(|(_, value)| *value)
        };
        let is_certified = |name: &str| name == "mc.example.com";
        let gate = &self.gate;
        let admitted = gate.admit(&self.core, head, Some(bearer), from, is_certified);
        admitted.map_err(|closed| closed.status)
    }

    fn bearer(&self) -> String {
        crate::key::whole(&self.id, SECRET)
    }

    fn visitor(&self) -> Visitor {
        let id = self.id.clone();
        let hash = secret();
        Visitor {
            id,
            from: HERE,
            hash,
        }
    }

    /// Sends a request of the older kind, which needs no headers.
    fn ask(&self, method: &str, params: &Value) -> Value {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let (kept, _) = mpsc::channel();
        let answer = self.gate.answer(
            &self.core,
            &self.runner,
            &self.visitor(),
            |_| None,
            body.to_string().as_bytes(),
            &mut Kept(kept),
        );
        let answer = answer.unwrap();
        assert_eq!(answer.status, 200);
        answer.message.unwrap()
    }

    fn call(&self, name: &str, input: &Value) -> Value {
        self.ask("tools/call", &json!({ "name": name, "arguments": input }))
    }

    /// What the agent reads.
    fn says(&self, name: &str, input: &Value) -> String {
        let answer = self.call(name, input);
        let text = answer["result"]["content"][0]["text"].as_str();
        text.or(answer["error"]["message"].as_str())
            .unwrap()
            .to_owned()
    }

    fn journal(&self) -> Vec<(String, String)> {
        let files = fs::read_dir(self.core.folder().join("log"))
            .unwrap()
            .flatten();
        let text: String = files
            .map(|file| fs::read_to_string(file.path()).unwrap())
            .collect();
        let lines = text
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap());
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        lines
            .map(|line| (text(&line["what"]), text(&line["function"])))
            .collect()
    }

    fn names(&self) -> Vec<String> {
        let list = self.ask("tools/list", &json!({}));
        let tools = list["result"]["tools"].as_array().unwrap();
        tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    }
}

#[test]
fn only_a_key_opens() {
    let server = server("opens");
    let (here, key) = (("host", "localhost:25590"), server.bearer());
    assert_eq!(server.admit(&[here], &key, HERE), Ok(server.visitor()));
    assert_eq!(server.admit(&[here], "", HERE), Err(401));
    assert_eq!(server.admit(&[here], &format!("{key}x"), HERE), Err(401));
    assert_eq!(server.admit(&[here], "soulmcp_nobody00_s", HERE), Err(401));
    // Web pages: one that calls us, and one that has given itself our address.
    let page = ("origin", "https://example.com");
    assert_eq!(server.admit(&[here, page], &key, HERE), Err(403));
    let own = ("origin", "http://localhost:3000");
    assert!(server.admit(&[here, own], &key, HERE).is_ok());
    assert_eq!(server.admit(&[here, own], &key, AWAY), Err(403));
    assert_eq!(
        server.admit(&[("host", "example.com")], &key, HERE),
        Err(403)
    );
    for host in ["127.0.0.1:1", "[::1]:1", "LOCALHOST"] {
        assert!(
            server.admit(&[("host", host)], &key, HERE).is_ok(),
            "{host}"
        );
    }
    assert!(server.admit(&[("host", "example.com")], &key, AWAY).is_ok());
    // The name in our certificate, unless a proxy stands in between that nobody has told us of.
    let certified = ("host", "mc.example.com:25590");
    assert!(server.admit(&[certified], &key, HERE).is_ok());
    let proxy = ("x-forwarded-for", "9.9.9.9");
    assert_eq!(server.admit(&[certified, proxy], &key, HERE), Err(403));

    server.change(Change::Pause);
    assert_eq!(server.admit(&[here], &key, HERE), Err(403));
    server.change(Change::Resume);
    server.gate.set_over(&server.core, true);
    assert_eq!(server.admit(&[here], &key, HERE), Err(503));
    server.gate.set_over(&server.core, false);
    server.core.remove(&server.id).unwrap();
    assert_eq!(server.admit(&[here], &key, HERE), Err(401));
}

#[test]
fn a_proxy_on_this_machine_says_for_whom_it_asks() {
    let server = server("proxy");
    let why = |header: (&str, &str), from: &str| {
        let headers = [("host", "127.0.0.1:25590"), header];
        let head = |name: &str| {
            headers
                .iter()
                .find(|(own, _)| *own == name)
                .map(|own| own.1)
        };
        let key = server.bearer();
        let from = from.parse().unwrap();
        let admitted = server
            .gate
            .admit(&server.core, head, Some(&key), from, |_| false);
        let closed = admitted.err()?;
        assert_eq!(closed.status, 403);
        closed.why
    };
    let (named, other) = (("x-forwarded-for", "9.9.9.9"), ("forwarded", "for=9.9.9.9"));
    for from in ["127.0.0.1", "::1"] {
        for header in [named, other] {
            let why = why(header, from).unwrap();
            assert!(
                why.contains(&format!("trusted-proxies = [\"{from}\"]")),
                "{why}"
            );
        }
        assert_eq!(why(("accept", "*/*"), from), None);
    }
    // Whatever others say of themselves does not count anyway.
    assert_eq!(why(named, "9.9.9.9"), None);

    let settings = "[listen]\ntrusted-proxies = [\"127.0.0.1\"]\n";
    fs::write(server.core.folder().join("config.toml"), settings).unwrap();
    assert_eq!(server.core.reload(), []);
    // An agent of this machine that takes the way through the proxy.
    assert_eq!(why(("x-forwarded-for", "127.0.0.1"), "127.0.0.1"), None);
    assert!(why(other, "127.0.0.1").unwrap().contains("X-Forwarded-For"));
    assert!(why(named, "::1").is_some());
}

#[test]
fn a_call_that_was_let_in_is_looked_at_again_when_it_is_whole() {
    let server = server("halfway");
    let visitor = server.admit(&[("host", "localhost")], &server.bearer(), HERE);
    let visitor = visitor.unwrap();
    let ends = || {
        let params = json!({ "name": "sample_changes", "arguments": { "number": 5 } });
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params });
        let (kept, _) = mpsc::channel();
        let (core, body) = (&server.core, body.to_string());
        let way = &mut Kept(kept);
        let answer = server.gate.answer(
            core,
            &server.runner,
            &visitor,
            |_| None,
            body.as_bytes(),
            way,
        );
        answer.unwrap().status
    };
    assert_eq!(ends(), 200);
    server.change(Change::Pause);
    assert_eq!(ends(), 403);
    server.change(Change::Resume);
    server.gate.set_over(&server.core, true);
    assert_eq!(ends(), 503);
    server.gate.set_over(&server.core, false);
    // The secret before counts for as long as it was said to.
    server.change(Change::Secret(hash("new"), Some(now() + 60)));
    assert_eq!(ends(), 200);
    server.change(Change::Secret(hash("newer"), None));
    assert_eq!(ends(), 401);
    server.core.remove(&server.id).unwrap();
    assert_eq!(ends(), 401);
    let count = server.journal().len();
    assert_eq!(count, 4);
}

#[test]
fn calls_over_the_limit_share_a_line() {
    let server = server("flood");
    let large = json!({ "text": "x".repeat(100_000) });
    let start = Instant::now();
    // An invented name takes from the same limit.
    for name in ["sample_reads", "nobody"].iter().cycle().take(100) {
        server.call(name, &large);
    }
    let lines = server.journal();
    // Two more are free with each second it takes.
    let most = 22 + usize::try_from(2 * start.elapsed().as_secs()).unwrap() + 2;
    assert!((21..=most).contains(&lines.len()), "{}", lines.len());
    let (gate, start) = (&server.gate, Instant::now());
    let minute = |number: u64| {
        gate.write_refused(
            &server.core,
            &server.runner,
            start + Duration::from_secs(61 * number),
        );
    };
    minute(0);
    assert_eq!(server.journal().len(), lines.len());
    minute(1);
    minute(2);
    assert_eq!(server.journal().len(), lines.len() + 1);
    let why = gate.journal.last(None, 1)[0]["why"].to_string();
    assert!(why.contains("calls more over the limit"), "{why}");
}

#[test]
fn an_agent_cannot_show_people_one_question_after_the_other() {
    let server = server("many-questions");
    let mut asked = 0;
    for number in 10..20 {
        let answer = server.call("sample_destroys", &json!({ "number": number }));
        if let Some(job) = answer["result"]["structuredContent"]["job"].as_u64() {
            server.gate.jobs.cancel(job, &server.id, Instant::now());
            asked += 1;
        } else {
            let text = answer["result"]["content"][0]["text"].to_string();
            assert!(text.contains("Too many questions to people."), "{text}");
        }
    }
    assert_eq!((asked, server.runner.asked.lock().unwrap().len()), (6, 6));
}

#[test]
fn what_is_no_call_has_a_limit_too() {
    let server = server("others");
    let is_full = |answer: &Value| {
        let text = answer["error"]["message"].as_str();
        text.is_some_and(|text| text.starts_with("Too many requests."))
    };
    let methods = ["tools/list", "ping", "initialize"];
    for number in 0..60 {
        let answer = server.ask(
            methods[number % 3],
            &json!({ "protocolVersion": "2025-11-25" }),
        );
        assert!(!is_full(&answer), "{number}: {answer}");
    }
    for method in methods {
        let answer = server.ask(method, &json!({ "protocolVersion": "2025-11-25" }));
        assert!(is_full(&answer), "{method}: {answer}");
    }
    assert!(
        server
            .says(FIND, &json!({ "what": "number" }))
            .starts_with("Too many requests.")
    );
    // The work itself goes on.
    assert!(!is_full(&server.call("sample_reads", &json!({}))));
}

#[test]
fn an_address_with_many_wrong_keys_is_shut_out() {
    let server = server("shut-out");
    let host = ("host", "example.com");
    let wrong = || server.admit(&[host], "soulmcp_a_b", AWAY);
    assert!((0..10).all(|_| wrong() == Err(401)));
    assert_eq!(wrong(), Err(429));
    assert_eq!(server.admit(&[host], "", AWAY), Err(429));
    // The owner may have an old key in another program beside this one.
    assert!(server.admit(&[host], &server.bearer(), AWAY).is_ok());
    assert!(
        server
            .admit(&[host], &server.bearer(), [8, 8, 8, 8].into())
            .is_ok()
    );
}

#[test]
fn many_wrong_keys_from_this_machine_hold_no_place() {
    let server = server("no-wait");
    let (host, start) = (("host", "localhost"), Instant::now());
    let answers: Vec<_> = (0..30)
        .map(|_| server.admit(&[host], "soulmcp_a_b", HERE).unwrap_err())
        .collect();
    assert_eq!((answers[0], answers[29]), (401, 429));
    assert!(start.elapsed() < Duration::from_millis(900));
    assert!(server.admit(&[host], &server.bearer(), HERE).is_ok());
}

/// Whatever way an agent takes, a function it may not have is as unknown as one that is not there.
#[test]
fn what_a_key_may_not_have_does_not_exist_for_it() {
    let server = server("hidden");
    assert!(!server.names().contains(&"hidden_reads".to_owned()));
    let input = json!({ "what": "reads number nobody", "group": "hidden" });
    assert!(!server.says(FIND, &input).contains("hidden"));
    let same = |name: &str| {
        let direct = server.call(name, &json!({})).to_string();
        let door = server
            .call("read_function", &json!({ "name": name }))
            .to_string();
        (direct.replace(name, "?"), door.replace(name, "?"))
    };
    assert_eq!(same("hidden_reads"), same("hiddex_reads"));
    assert_eq!(
        server.call("hidden_reads", &json!({}))["error"]["code"],
        code::PARAMS
    );
}

#[test]
fn calls_are_checked_run_and_written_down() {
    let server = server("calls");
    let answer = server.call("sample_reads", &json!({ "number": 5 }));
    assert_eq!(
        answer["result"]["structuredContent"],
        json!({ "number": 5 })
    );
    assert_eq!(answer["result"]["isError"], false);
    server.call("sample_changes", &json!({}));
    assert!(
        server
            .says("sample_reads", &json!({ "numbr": 5 }))
            .contains("Its fields are number.")
    );
    assert!(
        server
            .says("sample_breaks", &json!({}))
            .contains("is broken")
    );
    assert!(
        server
            .says("sample_unclear", &json!({}))
            .contains("may have happened or not")
    );
    assert!(
        server
            .says("sample_addresses", &json!({}))
            .contains("soulmcp.see.private")
    );
    let through = json!({ "name": "sample.reads", "input": { "number": 6 } });
    assert_eq!(server.says("read_function", &through), "{\"number\":6}");
    let wrong = json!({ "name": "sample_changes" });
    assert!(
        server
            .says("read_function", &wrong)
            .contains("with change_function")
    );
    let written: Vec<_> = server.journal();
    let written: Vec<_> = written
        .iter()
        .map(|(what, f)| format!("{what} {f}"))
        .collect();
    assert_eq!(
        written,
        [
            "done sample.reads",
            "begins sample.changes",
            "done sample.changes",
            "refused sample.reads",
            "failed sample.breaks",
            "begins sample.unclear",
            "failed sample.unclear",
            "refused sample.addresses",
            "done sample.reads",
        ]
    );
}

#[test]
fn nothing_changes_without_a_log() {
    let server = server("no-log");
    fs::write(server.core.folder().join("log"), "in the way").unwrap();
    assert!(
        server
            .says("sample_changes", &json!({}))
            .starts_with("Nothing has happened")
    );
    assert_eq!(server.says("sample_reads", &json!({})), "{}");
}

#[test]
fn what_a_plugin_would_do_stands_apart_from_our_words() {
    let server = server("words-of-plugin");
    let tool = Tool::danger("price", "Changes a price.").title("Change a price");
    let tool = tool.preview().of::<Input, Input>();
    server.core.offer(vec![Source::new(Some("shop"), [tool])]);
    server.change(Change::Right(Entry::parse("shop.*").unwrap()));
    server.says("shop_price", &json!({ "number": 5 }));
    let question = server.gate.jobs.get(1).unwrap().asked.question;
    assert_eq!(question.text, "Change a price, in the plugin shop");
    assert_eq!(question.by_plugin.as_deref(), Some("number 5"));
}

#[test]
fn a_new_secret_ends_what_was_begun_with_the_old_one() {
    let server = server("renewed-work");
    server.says("sample_digs", &json!({ "number": 1 }));
    server.says("sample_destroys", &json!({ "number": 9 }));
    let usage = server.gate.usage(&server.id);
    usage.agree("sample.destroys", Instant::now() + KEEP_ALIVE);
    assert_eq!(server.gate.jobs.of(&server.id).len(), 2);
    server.change(Change::Secret(hash("other"), None));
    server
        .gate
        .renewed(&server.core, &server.runner, &server.id);
    // The work stops at its next step, and nobody can agree any more.
    assert_eq!(server.gate.jobs.of(&server.id), []);
    assert!(server.gate.jobs.is_cancelled(1));
    assert!(server.gate.jobs.take(2, Instant::now()).is_none());
    assert!(!usage.is_agreed("sample.destroys", Instant::now()));
    let line = &server.gate.journal.last(None, 1)[0];
    assert_eq!(
        (&line["job"], &line["what"]),
        (&2.into(), &"declined".into())
    );
}

#[test]
fn a_person_agrees_to_exactly_what_was_asked() {
    let server = server("person");
    let (gate, core, runner) = (&server.gate, &server.core, &server.runner);
    let answer = server.call("sample_destroys", &json!({ "number": 5 }));
    let fields = &answer["result"]["structuredContent"];
    assert_eq!(
        (&fields["job"], &fields["state"]),
        (&json!(1), &json!("waiting for a person"))
    );
    assert!((590..=600).contains(&fields["seconds-left"].as_u64().unwrap()));
    assert!(fields["hint"].as_str().unwrap().contains("/soulmcp yes 1"));
    server.call("sample_destroys", &json!({ "number": 5 }));
    server.call("sample_destroys", &json!({ "number": 6 }));
    assert_eq!(*runner.asked.lock().unwrap(), [1, 2]);

    let job = gate.jobs.take(1, Instant::now()).unwrap();
    gate.work(core, runner, &job, Some("Anna"));
    let ended = |number| Far::of(&gate.jobs.get(number).unwrap()).fields();
    assert_eq!(ended(1)["answer"], json!({ "number": 5 }));
    let job = gate.jobs.take(2, Instant::now()).unwrap();
    gate.declined(core, runner, &job, "Anna", "not today");
    assert!(ended(2)["why"].as_str().unwrap().ends_with("not today"));

    // A function can ask by itself, and is asked again with the yes.
    let answer = server.call("sample_asks", &json!({ "number": 7 }));
    assert_eq!(answer["result"]["isError"], true);
    let job = gate.jobs.take(3, Instant::now()).unwrap();
    assert_eq!(job.asked.question, "The place is Anna's.".into());
    gate.work(core, runner, &job, Some("Anna"));
    assert_eq!(ended(3)["answer"], json!({ "number": 7 }));

    // The key has lost the function meanwhile.
    server.call("sample_destroys", &json!({}));
    server.change(Change::Right(Entry::parse("-sample.destroys").unwrap()));
    let job = gate.jobs.take(4, Instant::now()).unwrap();
    gate.work(core, runner, &job, Some("Anna"));
    assert!(
        ended(4)["why"]
            .as_str()
            .unwrap()
            .contains("may not do this any more")
    );
}

impl Server {
    /// Somebody agrees to a question.
    fn yes(&self, number: u64) -> Far {
        let job = self.gate.jobs.take(number, Instant::now()).unwrap();
        self.gate.work(&self.core, &self.runner, &job, Some("Anna"));
        Far::of(&self.gate.jobs.get(number).unwrap())
    }
}

#[test]
fn a_yes_counts_only_for_what_was_read() {
    let server = server("facts");
    let leave = |who: &[&'static str]| *server.runner.leaving.lock().unwrap() = who.to_vec();
    leave(&["Ben"]);
    let ask = || server.says("sample_destroys", &json!({ "number": 8 }));
    assert!(ask().contains("Has to leave: Ben."));
    leave(&["Ben", "Cem"]);
    let end = server.yes(1);
    assert_eq!(end.state, "not done");
    assert!(end.why.unwrap().contains("asked again as job 2"));
    let again = server.gate.jobs.get(2).unwrap().asked.question.text;
    assert!(again.starts_with("Something has changed") && again.contains("Ben, Cem"));
    assert_eq!(*server.runner.asked.lock().unwrap(), [1, 2]);
    // If less happens than they have read, their yes counts.
    leave(&["Cem"]);
    assert_eq!(server.yes(2).state, "done");
    // Whoever agrees to all of it for a while is not asked again.
    ask();
    leave(&["Dan"]);
    let until = Instant::now() + KEEP_ALIVE;
    server.usage().agree("sample.destroys", until);
    assert_eq!(server.yes(3).state, "done");
}

#[test]
fn a_right_that_was_lost_before_the_yes_is_missed() {
    let server = server("lost");
    let tool = Tool::danger("sample.secret", "Private.").private();
    server.core.offer(vec![Source {
        tools: vec![tool.of::<Input, Input>().into()],
        ..Source::default()
    }]);
    let right = |text: &str| server.change(Change::Right(Entry::parse(text).unwrap()));
    right("soulmcp.see.private");
    server.call("sample_secret", &json!({ "number": 5 }));
    right("-soulmcp.see.private");
    let end = server.yes(1);
    assert!(end.answer.is_none() && end.why.unwrap().contains("may not do this any more"));
}

#[test]
fn the_number_for_the_undo_gets_through_in_any_case() {
    let server = server("gate-long-answer");
    let told = server.says("sample_changes", &json!({ "number": 14 }));
    assert!(told.contains("has 31 kB"), "{told}");
    assert!(
        told.ends_with("undo.run takes it back with the number 1."),
        "{told}"
    );
}

#[test]
fn an_unknown_name_writes_no_line_of_its_own() {
    let server = server("gate-unknown-name");
    let name = "zz\n[soulmcp] §ano \u{202e}error";
    server.call(name, &json!({}));
    let last = server.gate.journal.last(None, 1);
    assert_eq!(last[0]["function"], "zz[soulmcp] ano error");
}

#[test]
fn nobody_is_asked_about_what_cannot_work() {
    let server = server("checks");
    let destroy = |number| server.says("sample_destroys", &json!({ "number": number }));
    assert_eq!(destroy(0), "There is no 0.");
    assert_eq!(server.runner.asked.lock().unwrap().len(), 0);
    assert!(destroy(9).contains("\"what\":\"Destroy 9 of 10.\""));
    let preview = server.call("sample_previews", &json!({ "number": 7 }));
    let what = &preview["result"]["structuredContent"]["what"];
    assert_eq!(what, "Destroy: number 7");
    // A key that never asks is not asked by the function either.
    server.change(Change::Confirm(Confirm::Never));
    let answer = server.call("sample_asks", &json!({ "number": 7 }));
    assert_eq!(answer["result"]["isError"], false);
}

#[test]
fn what_can_be_taken_back_is_written_down_with_the_call() {
    let server = server("undo");
    let answer = server.call("sample_changes", &json!({ "number": 5 }));
    assert_eq!(answer["result"]["structuredContent"]["number"], 1);
    server.call("sample_changes", &json!({ "number": 13 }));
    let undos = server.gate.undos.list(Some(&server.id));
    assert_eq!(undos.len(), 1);
    assert_eq!(undos[0].function, "sample.changes");
    let lines = server.gate.journal.last(None, 9);
    let numbers: Vec<_> = lines.iter().map(|line| line["undo"].as_u64()).collect();
    assert_eq!(numbers, [None, None, Some(1), None]);

    // A person has every function, and leaves a line as well.
    let input = data!({ "number": 6 });
    let (core, runner) = (&server.core, &server.runner);
    let told = server
        .gate
        .for_person(core, runner, "sample.changes", input, "Anna");
    assert!(!told.is_error);
    assert_eq!(server.gate.journal.last(Some("Anna"), 9).len(), 2);
    assert_eq!(server.gate.undos.list(Some(&server.id)).len(), 1);
}

/// Runs `test` while another thread does the work of all jobs that have begun.
fn while_working(server: &Server, test: impl FnOnce()) {
    let is_done = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            while !is_done.load(Ordering::Acquire) {
                let begun = server.runner.begun.lock().unwrap().pop();
                if let Some((job, person)) = begun {
                    let person = person.as_deref();
                    server.gate.work(&server.core, &server.runner, &job, person);
                }
                thread::yield_now();
            }
        });
        let tested = catch_unwind(AssertUnwindSafe(test));
        server.runner.is_over.store(true, Ordering::Release);
        is_done.store(true, Ordering::Release);
        tested.unwrap();
    });
}

impl Server {
    fn end_of(&self, number: u64) -> Far {
        let wait = Duration::from_secs(10);
        let job = self.gate.jobs.wait(number, &self.id, wait, true, &|| true);
        Far::of(&job.unwrap())
    }
}

#[test]
fn long_work_has_a_number_from_the_first_moment() {
    let mut server = server("long");
    // Enough for the other thread to begin, also on a busy machine.
    server.gate.quick = Duration::from_millis(300);
    let jobs = &server.gate.jobs;
    while_working(&server, || {
        let answer = server.call("sample_digs", &json!({ "number": 3 }));
        assert_eq!(answer["result"]["isError"], false);
        let fields = &answer["result"]["structuredContent"];
        assert_eq!(
            (&fields["job"], &fields["state"]),
            (&json!(1), &json!("running"))
        );
        assert_eq!(
            (&fields["what"], &fields["done"]),
            (&json!("Dig: number 3"), &json!(0.5))
        );
        // Called again it is the same one.
        assert!(
            server
                .says("sample_digs", &json!({ "number": 3 }))
                .contains("\"job\":1,")
        );
        // Cancelled, it stops at its next step.
        assert!(jobs.cancel(1, &server.id, Instant::now()).is_some());
        let end = server.end_of(1);
        assert_eq!((end.state, end.share), ("not done", None));
        assert!(end.why.unwrap().starts_with("It was cancelled."));
        // So does one whose key loses the right.
        server.call("sample_digs", &json!({ "number": 4 }));
        let start = Instant::now();
        while jobs.get(2).unwrap().share.is_none() {
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::yield_now();
        }
        server.change(Change::Right(Entry::parse("-sample.digs").unwrap()));
        assert!(
            server
                .end_of(2)
                .why
                .unwrap()
                .starts_with("Your key may not")
        );
        server.change(Change::Reset(Entry::parse("sample.digs").unwrap()));
        // Whoever is quick answers at once and leaves no job.
        server.runner.is_over.store(true, Ordering::Release);
        assert_eq!(
            server.says("sample_digs", &json!({ "number": 5 })),
            "{\"number\":1}"
        );
        assert_eq!(jobs.of(&server.id).len(), 2);
    });
}

#[test]
fn the_answer_of_a_job_goes_with_the_right_to_it() {
    let mut server = server("lost-answer");
    server.gate.quick = Duration::from_millis(300);
    while_working(&server, || {
        server.call("sample_digs", &json!({ "number": 3 }));
        server.runner.is_over.store(true, Ordering::Release);
        assert_eq!(server.end_of(1).answer, Some(json!({ "number": 1 })));
        let seen = || {
            let job = server.gate.jobs.get(1).unwrap();
            Far::of(&work::seen(job, &server.core.view(&server.id).unwrap()))
        };
        assert_eq!(seen().state, "done");
        server.change(Change::Right(Entry::parse("-sample.digs").unwrap()));
        let end = seen();
        assert_eq!((end.state, end.answer), ("not done", None));
        assert!(end.why.unwrap().contains("It has run"));
    });
}

#[test]
fn what_was_cut_off_is_told_after_the_next_start() {
    let server = server("cut-off");
    // As if the server had crashed: nobody does the work, and nobody answers.
    server.call("sample_digs", &json!({ "number": 3 }));
    let job = server.gate.jobs.get(1).unwrap();
    let (view, visitor) = (server.core.view(&server.id).unwrap(), server.visitor());
    let begins = Line {
        what: What::Begins,
        about: Some(&job.asked.question.text),
        job: Some(1),
        ..line(What::Begins, &view, &visitor, "sample.digs")
    };
    server
        .gate
        .write(&server.core, &server.runner, &begins)
        .unwrap();
    server.call("sample_destroys", &json!({ "number": 9 }));
    let start = || {
        let gate = Gate::new(server.core.folder(), "0");
        gate.catch_up(&server.core, &server.runner);
        gate.jobs
    };
    let jobs = start();
    let end = |number| Far::of(&jobs.get(number).unwrap());
    assert_eq!(end(1).what, "Dig: number 3");
    assert!(end(1).why.unwrap().contains("may have happened in part"));
    assert_eq!(end(2).what, "Destroy 9 of 10.");
    assert!(end(2).why.unwrap().contains("nothing has happened"));
    // It is told once, and its number does not come again.
    let jobs = start();
    assert_eq!(jobs.of(&server.id), []);
    let (job, _) = jobs.start(job.asked, 0).unwrap();
    assert_eq!(job.number, 3);
}

#[test]
fn a_key_decides_what_is_asked() {
    let server = server("asks");
    let state = |name: &str| {
        let answer = server.call(name, &json!({}));
        answer["result"]["structuredContent"]["state"] == "waiting for a person"
    };
    assert!(!state("sample_changes") && state("sample_destroys"));
    server.change(Change::Confirm(Confirm::Never));
    assert!(!state("sample_destroys"));
    server.change(Change::Confirm(Confirm::All));
    assert!(state("sample_changes") && !state("sample_reads"));
    server.change(Change::Confirm(Confirm::AfterForeignText));
    server
        .usage()
        .agree("sample.destroys", Instant::now() + KEEP_ALIVE);
    assert!(!state("sample_unclear") && !state("sample_destroys"));
    server.call("sample_chat", &json!({}));
    assert!(state("sample_unclear"));
}

impl Server {
    fn usage(&self) -> Arc<Usage> {
        self.gate.usage(&self.id)
    }
}

#[test]
fn a_stream_tells_of_changes_and_ends_with_the_key() {
    let server = server("stream");
    let ask = Ask {
        id: json!("listen-1"),
        era: Era::Modern,
        client: None,
        shows_questions: false,
        knows_tasks: false,
        given: None,
        wish: Wish::Listen(HEARS.to_vec()),
    };
    let (kept, told) = mpsc::channel();
    let next = || told.recv_timeout(Duration::from_secs(5)).unwrap();
    thread::scope(|scope| {
        let (server, ask) = (&server, &ask);
        scope.spawn(move || {
            let (core, visitor) = (&server.core, server.visitor());
            server
                .gate
                .listen(core, &visitor, ask, &HEARS, None, &mut Kept(kept))
                .unwrap();
        });
        assert_eq!(next()["method"], "notifications/subscriptions/acknowledged");
        server.change(Change::Right(Entry::parse("-sample.reads").unwrap()));
        let changed = next();
        assert_eq!(changed["method"], "notifications/tools/list_changed");
        let id = &changed["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"];
        assert_eq!(id, "listen-1");
        server.change(Change::Pause);
        assert_eq!(next()["result"]["resultType"], "complete");
    });
}

#[test]
fn many_functions_are_found_through_a_few() {
    let server = server("few");
    let tool = |number| Tool::read(format!("f{number}"), format!("Invented function {number}."));
    let mut tools: Vec<_> = (0..40).map(tool).collect();
    tools.push(Tool::change("price", "What an item costs."));
    let source = Source {
        guide: Some("Ask first.".to_owned()),
        ..Source::new(Some("shop"), tools)
    };
    server.core.offer(vec![source]);
    server.change(Change::Level("full".to_owned()));
    assert_eq!(server.names(), [FIND, DOORS[0].0, DOORS[1].0, DOORS[2].0]);
    let found = server.call(FIND, &json!({ "what": "how much does an item cost" }));
    let found = &found["result"]["structuredContent"];
    assert_eq!(found["functions"][0]["name"], "shop_price");
    assert_eq!(found["functions"][0]["call_with"], "change_function");
    assert_eq!(found["guides"]["shop"], "Ask first.");
    server.change(Change::Listing(Listing::All));
    assert_eq!(server.names().len(), 41);
}

#[test]
fn a_connected_program_keeps_the_list_it_has() {
    let server = server("around");
    let usage = Usage::default();
    let has = |count: usize| {
        let tools = (0..count).map(|at| Tool::read(format!("f{at}"), "It reads."));
        server
            .core
            .offer(vec![Source::new(Some("shop"), tools.collect::<Vec<_>>())]);
    };
    let is_short = |program: &str| {
        let view = server.core.view(&server.id).unwrap();
        is_short(&server.core, &view, &usage, Some(program))
    };
    let set = |from| {
        let problems = server
            .core
            .settings
            .change(|settings| settings.functions.short_from = from);
        assert_eq!(problems, []);
    };
    server.change(Change::Level("full".to_owned()));
    set(40);
    has(39);
    assert!(!is_short("claude-code 1") && is_short("codex"));
    has(45);
    assert!(!is_short("claude-code 1") && is_short("claude-code 2"));
    has(39);
    assert!(!is_short("claude-code 1") && is_short("claude-code 2"));
    has(80);
    assert!(is_short("claude-code 1"));
    // Whoever changes the number wants it to count.
    set(0);
    assert!(!is_short("claude-code 1") && is_short("codex"));
    server.change(Change::Listing(Listing::Short));
    assert!(is_short("claude-code 1"));
}

#[test]
fn only_what_a_program_sees_is_a_change_of_its_list() {
    let server = server("same");
    server.change(Change::Level("full".to_owned()));
    let offer = |text: &str| {
        let me = Tool::read("me", "Own rights.");
        let price = Tool::read("price", text);
        let sources = [Source::new(None, [me]), Source::new(Some("shop"), [price])];
        server.core.offer(sources.to_vec());
        server.core.view(&server.id).unwrap()
    };
    let (old, same, new) = (offer("Costs."), offer("Costs."), offer("Prices."));
    assert!(doors::is_same_list((&old, false), (&same, false)));
    assert!(!doors::is_same_list((&old, false), (&new, false)));
    assert!(doors::is_same_list((&old, true), (&new, true)));
    assert!(!doors::is_same_list((&old, true), (&old, false)));
}

#[test]
fn a_search_knows_the_forms_of_a_word() {
    let server = server("forms");
    let tools = [
        ("guard.at", "The protected regions at a place."),
        ("copies.restore", "Puts a copy back."),
        ("mobs.zombie", "A dead body."),
    ];
    let tools = tools.map(|(name, text)| Tool::read(name, text));
    server.core.offer(vec![Source::new(None, tools)]);
    server.change(Change::Level("full".to_owned()));
    let view = server.core.view(&server.id).unwrap();
    let names = |what| {
        let found = search(&view, what, None);
        found.iter().map(|f| f.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!(names("which one protects this"), ["guard.at"]);
    assert_eq!(names("position"), ["guard.at"]);
    assert_eq!(names("zombies"), ["mobs.zombie"]);
    assert_eq!(names("restart"), Vec::<String>::new());
}

#[test]
fn without_locks_nothing_is_asked_hidden_or_counted() {
    use crate::lock::LOCKS;

    let server = server("locks");
    let asks = Tool::read("asks", "It asks.").of::<Input, Input>();
    let own = [
        Tool::danger("sample.destroys", "It destroys a number.").of::<Input, Input>(),
        Tool::read("sample.asks", "It asks.").of::<Input, Input>(),
        Tool::read("sample.addresses", "Addresses.")
            .private()
            .of::<Input, Input>(),
    ];
    server.core.offer(vec![
        Source::new(None, own),
        Source::new(Some("shop"), [asks]),
    ]);
    server.change(Change::Right(Entry::parse("shop.*").unwrap()));
    server.core.settings.change(|settings| {
        settings.limits.calls_a_minute = 1;
        settings.limits.calls_in_a_row = 1;
        settings.limits.requests_a_minute = 1;
        settings.limits.questions = 1;
    });
    let nothing = json!({});
    assert!(
        server
            .says("sample_destroys", &nothing)
            .contains("waiting for a person")
    );
    assert!(
        server
            .says("sample_destroys", &nothing)
            .contains("Too many calls")
    );

    let all = LOCKS.iter().map(|about| about.lock).collect();
    server.change(Change::Lift(all));
    let find = json!({ "what": "destroy" });
    for _ in 0..50 {
        for name in ["sample_destroys", "sample_asks", "sample_addresses"] {
            assert_eq!(server.says(name, &nothing), "{}");
        }
        assert_eq!(server.names().len(), 4);
        assert!(server.says(FIND, &find).contains("sample_destroys"));
    }
    let list = server.ask("tools/list", &nothing).to_string();
    assert!(!list.contains("has to agree"));
    assert_eq!(server.gate.jobs.questions().len(), 1);
    // Each line says so.
    let last = &server.gate.journal.last(None, 1)[0];
    let names: Vec<_> = LOCKS.iter().map(|about| about.name).collect();
    assert_eq!(last["lifted"], json!(names));

    server.change(Change::PutBack(vec![Lock::Limits, Lock::Private]));
    server.says("shop_asks", &nothing);
    assert!(
        server
            .says("shop_asks", &nothing)
            .contains("Too many calls")
    );
    server.change(Change::PutBack(vec![Lock::Questions]));
    assert!(server.gate.journal.last(None, 1)[0]["lifted"].is_array());
}

#[test]
fn a_plugin_that_insists_on_a_person_is_named_and_nobody_is_asked() {
    /// A plugin that asks whatever it is told.
    struct Insists(Echo);

    impl Runner for Insists {
        fn run(&self, _: Call<'_>) -> Result<Done, Stop> {
            Err(Stop::Ask("The place is Anna's.".into()))
        }

        fn check(&self, _: Call<'_>) -> Result<Option<Question>, Stop> {
            Ok(None)
        }

        fn beside(&self, job: &Job, person: Option<&str>) -> io::Result<()> {
            self.0.beside(job, person)
        }

        fn asked(&self, job: &Job) {
            self.0.asked(job);
        }

        fn settled(&self, job: &Job, agrees: bool) {
            self.0.settled(job, agrees);
        }

        fn follows(&self) {}

        fn log(&self, line: &str) {
            self.0.log(line);
        }
    }

    let server = server("insists");
    server.change(Change::Lift(vec![Lock::Questions]));
    let (core, visitor) = (&server.core, server.visitor());
    let view = core.view(&server.id).unwrap();
    let told = server.gate.call(
        core,
        &Insists(Echo::default()),
        &view,
        &visitor,
        &server.gate.usage(&server.id),
        ("sample_asks", &json!({}), None),
        &|| false,
    );
    let told = told.unwrap();
    assert!(told.is_error && told.text.contains("the plugin of this function wants"));
    assert_eq!(server.gate.jobs.questions(), []);
}
