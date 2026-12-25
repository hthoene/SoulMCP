//! Questions in the program of the agent, in both forms of the protocol.

use super::*;

/// A program of an agent. Its streams stay open until it is gone.
struct Program<'a> {
    server: &'a Server,
    /// The name it was given. `None` for one of the newer protocol.
    session: Option<String>,
    told: mpsc::Receiver<Value>,
    way: Stays,
}

#[derive(Clone)]
struct Stays {
    said: mpsc::Sender<Value>,
    is_gone: Arc<AtomicBool>,
}

impl Way for Stays {
    fn send(&mut self, message: &Value) -> io::Result<()> {
        self.said.send(message.clone()).map_err(io::Error::other)
    }

    fn keep_alive(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn is_gone(&self) -> bool {
        self.is_gone.load(Ordering::Acquire)
    }

    fn keep(&mut self) -> Option<Box<dyn Way + Send>> {
        Some(Box::new(self.clone()))
    }

    fn end(&mut self) {}
}

const SHOWS: &str = "io.modelcontextprotocol/clientCapabilities";

impl<'a> Program<'a> {
    fn new(server: &'a Server) -> Self {
        let (said, told) = mpsc::channel();
        let is_gone = Arc::default();
        Self {
            server,
            session: None,
            told,
            way: Stays { said, is_gone },
        }
    }

    /// One that speaks an older version and shows questions, or not.
    fn older(server: &'a Server, capabilities: &Value) -> Self {
        let mut program = Self::new(server);
        let params = json!({ "capabilities": capabilities, "clientInfo": { "name": "old" } });
        let body = json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": params });
        program.session = program.send(&body, &[]).unwrap().session;
        program
    }

    fn send(&mut self, body: &Value, headers: &[(&str, &str)]) -> Option<Answer> {
        let session = self.session.clone();
        let head = |name: &str| {
            let found = headers.iter().find(|(known, _)| *known == name);
            let found = found.map(|(_, value)| *value);
            found.or_else(|| session.as_deref().filter(|_| name == "mcp-session-id"))
        };
        let Server {
            gate, core, runner, ..
        } = self.server;
        let (visitor, body) = (self.server.visitor(), body.to_string());
        gate.answer(core, runner, &visitor, head, body.as_bytes(), &mut self.way)
    }

    /// Calls a function in the newer protocol, with these further parameters.
    fn calls(&mut self, name: &str, input: &Value, more: &Value) -> Value {
        let mut params = json!({ "name": name, "arguments": input, "_meta": {
            "io.modelcontextprotocol/protocolVersion": modern::VERSION,
            "io.modelcontextprotocol/clientInfo": { "name": "new", "version": "1" },
            (SHOWS): { "elicitation": { "form": {} } },
        } });
        for (name, value) in more.as_object().unwrap() {
            params[name] = value.clone();
        }
        let body = json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": params });
        let headers = [
            ("mcp-protocol-version", modern::VERSION),
            ("mcp-method", "tools/call"),
            ("mcp-name", name),
        ];
        let answer = self.send(&body, &headers).unwrap();
        answer.message.unwrap()["result"].clone()
    }

    /// Calls a function in an older one. What comes back at once, or `None` if it waits.
    fn waits_for(&mut self, id: u64, input: &Value) -> Option<Value> {
        let params = json!({ "name": "sample_destroys", "arguments": input });
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params });
        Some(self.send(&body, &[])?.message.unwrap()["result"].clone())
    }

    fn next(&self) -> Value {
        self.told.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    /// Answers a question in the older way.
    fn replies(&mut self, asked: &Value, result: &Value) {
        let body = json!({ "jsonrpc": "2.0", "id": asked["id"], "result": result });
        assert_eq!(self.send(&body, &[]).unwrap().status, 202);
    }
}

fn yes() -> Value {
    json!({ "action": "accept", "content": { "agree": "yes" } })
}

/// The parameters of a call that comes once more with an answer.
fn again(asked: &Value, reply: &Value) -> Value {
    json!({ "requestState": asked["requestState"], "inputResponses": { "question": reply } })
}

fn both() -> Value {
    json!({ "elicitation": { "form": {}, "url": {} } })
}

fn switched_on(name: &str) -> Server {
    let mut server = server(name);
    server.gate.quick = Duration::from_millis(300);
    server.change(Change::AskProgram(true));
    server
}

fn number(number: u64) -> Value {
    json!({ "number": number })
}

fn state(server: &Server, job: u64) -> &'static str {
    Far::of(&server.gate.jobs.get(job).unwrap()).state
}

const DESTROYS: &str = "sample_destroys";

#[test]
fn only_a_program_that_can_and_shall_shows_a_question() {
    let server = server("program-off");
    let is_as_always = |result: &Value| {
        assert_eq!(result["structuredContent"]["state"], "waiting for a person");
        assert!(result.get("inputRequests").is_none());
    };
    is_as_always(&Program::new(&server).calls(DESTROYS, &number(1), &json!({})));
    is_as_always(
        &Program::older(&server, &both())
            .waits_for(1, &number(2))
            .unwrap(),
    );
    server.change(Change::AskProgram(true));
    // Neither says that it can.
    let mut older = Program::older(&server, &json!({}));
    assert_eq!(older.session, None);
    is_as_always(&older.waits_for(1, &number(3)).unwrap());
    assert_eq!(server.usage().shows_questions(), Some(false));
    let none = json!({ "_meta": {
        "io.modelcontextprotocol/protocolVersion": modern::VERSION, (SHOWS): {},
    } });
    is_as_always(&Program::new(&server).calls(DESTROYS, &number(4), &none));
    assert_eq!(server.runner.asked.lock().unwrap().len(), 4);
    // What cannot be shown whole is only asked where there are details.
    let mut job = server.gate.jobs.get(1).unwrap();
    assert!(crate::gate::program::text(&job).is_some());
    job.asked.input = data::to_data(json!({ "text": "x".repeat(5000) })).unwrap();
    assert_eq!(crate::gate::program::text(&job), None);
}

#[test]
fn a_newer_program_answers_with_the_same_call() {
    let server = switched_on("program-new");
    let mut program = Program::new(&server);
    while_working(&server, || {
        let asked = program.calls(DESTROYS, &number(9), &json!({}));
        assert_eq!(asked["resultType"], "input_required");
        let form = &asked["inputRequests"]["question"];
        assert_eq!(form["method"], "elicitation/create");
        let text = form["params"]["message"].as_str().unwrap();
        assert!(
            text.starts_with("Destroy 9 of 10.\nWith: {\"number\":9}\n"),
            "{text}"
        );
        // The game and the console are asked, too.
        assert_eq!(*server.runner.asked.lock().unwrap(), [1]);

        // An answer for something else, a made-up one, and one that a model can write.
        let result = program.calls(DESTROYS, &number(8), &again(&asked, &yes()));
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("another call")
        );
        let forged = json!({ "requestState": format!("1.{}", "0".repeat(32)) });
        let result = program.calls(DESTROYS, &number(9), &again(&forged, &yes()));
        assert_eq!(result["resultType"], "input_required");
        let mut written = number(9);
        written["requestState"] = asked["requestState"].clone();
        written["inputResponses"] = json!({ "question": yes() });
        let result = program.calls(DESTROYS, &written, &json!({}));
        assert_eq!(result["isError"], true);
        assert_eq!(state(&server, 1), "waiting for a person");

        let result = program.calls(DESTROYS, &number(9), &again(&asked, &yes()));
        assert_eq!(result["structuredContent"], number(9));
        assert_eq!(*server.runner.settled.lock().unwrap(), [(1, true)]);
        let line = &server.gate.journal.last(None, 1)[0];
        assert_eq!(line["person"], "the program, new 1");
        // Once: the same answer tells how it has ended and does nothing more.
        let result = program.calls(DESTROYS, &number(9), &again(&asked, &yes()));
        assert_eq!(result["structuredContent"], number(9));
        assert_eq!(server.runner.settled.lock().unwrap().len(), 1);
        let lines = server.gate.journal.last(None, 50);
        let count = lines.iter().filter(|line| line["what"] == "begins").count();
        assert_eq!(count, 1);

        let asked = program.calls(DESTROYS, &number(7), &json!({}));
        let result = program.calls(
            DESTROYS,
            &number(7),
            &again(&asked, &json!({ "action": "decline" })),
        );
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("has said no")
        );
    });
}

#[test]
fn a_closed_question_stays_open_for_the_others() {
    let server = switched_on("program-closed");
    let mut program = Program::new(&server);
    let asked = program.calls(DESTROYS, &number(1), &json!({}));
    let closed = again(&asked, &json!({ "action": "cancel" }));
    let result = program.calls(DESTROYS, &number(1), &closed);
    assert_eq!(result["structuredContent"]["state"], "waiting for a person");
    // The program is not asked about it again, and an answer that comes later does not count.
    let result = program.calls(DESTROYS, &number(1), &json!({}));
    assert_eq!(result["resultType"], "complete");
    program.calls(DESTROYS, &number(1), &again(&asked, &yes()));
    assert_eq!(state(&server, 1), "waiting for a person");
    assert_eq!(server.yes(1).state, "done");

    // Nor does one after the console has switched it off, or after the key has a new secret.
    let asked = program.calls(DESTROYS, &number(2), &json!({}));
    server.change(Change::AskProgram(false));
    program.calls(DESTROYS, &number(2), &again(&asked, &yes()));
    assert_eq!(state(&server, 2), "waiting for a person");
    server.change(Change::AskProgram(true));
    let asked = program.calls(DESTROYS, &number(3), &json!({}));
    server
        .gate
        .renewed(&server.core, &server.runner, &server.id);
    let result = program.calls(DESTROYS, &number(3), &again(&asked, &yes()));
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("not open any more")
    );
    assert_eq!(server.runner.begun.lock().unwrap().len(), 0);
}

#[test]
fn a_right_that_is_gone_makes_a_yes_in_the_program_worth_nothing() {
    let server = switched_on("program-rights");
    let mut program = Program::older(&server, &both());
    assert!(program.waits_for(1, &number(1)).is_none());
    let asked = program.next();
    program.replies(&asked, &yes());
    // Between the yes and the work.
    server.change(Change::Right(Entry::parse("-sample.destroys").unwrap()));
    let (job, person) = server.runner.begun.lock().unwrap().pop().unwrap();
    server
        .gate
        .work(&server.core, &server.runner, &job, person.as_deref());
    let answer = program.next()["result"]["content"][0]["text"].to_string();
    assert!(answer.contains("may not do this any more"), "{answer}");
}

#[test]
fn an_older_program_answers_beside_its_call() {
    let server = switched_on("program-old");
    let (mut one, mut two) = (
        Program::older(&server, &both()),
        Program::older(&server, &both()),
    );
    assert_ne!(one.session, two.session);
    assert!(one.waits_for(1, &number(9)).is_none());
    let asked = one.next();
    assert_eq!(asked["method"], "elicitation/create");
    // The same call of another program with the same key asks there, too, but not in the game.
    assert!(two.waits_for(1, &number(9)).is_none());
    let other = two.next();
    assert_eq!(*server.runner.asked.lock().unwrap(), [1]);
    // Nobody answers for the other one.
    two.replies(&asked, &yes());
    assert_eq!(state(&server, 1), "waiting for a person");
    while_working(&server, || {
        one.replies(&asked, &yes());
        let answer = one.next();
        assert_eq!(
            (&answer["id"], &answer["result"]["structuredContent"]),
            (&json!(1), &number(9))
        );
        // The other one hears that it is settled, and what came of it.
        server.end_of(1);
        server.gate.settle(&server.core);
        let settled = two.next();
        assert_eq!(settled["method"], "notifications/cancelled");
        assert_eq!(settled["params"]["requestId"], other["id"]);
        assert_eq!(two.next()["result"]["structuredContent"], number(9));
        two.replies(&other, &json!({ "action": "decline" }));
        assert_eq!(state(&server, 1), "done");
    });

    // Somebody in the game is faster.
    assert!(one.waits_for(2, &number(1)).is_none());
    one.next();
    server.yes(2);
    assert_eq!(one.next()["method"], "notifications/cancelled");
    assert_eq!(one.next()["id"], 2);
    // Closed, not answered.
    assert!(one.waits_for(3, &number(2)).is_none());
    let asked = one.next();
    one.replies(&asked, &json!({ "action": "cancel" }));
    let answer = one.next();
    assert_eq!(
        answer["result"]["structuredContent"]["state"],
        "waiting for a person"
    );
}

#[test]
fn whoever_hangs_up_or_is_too_late_does_not_answer() {
    let server = switched_on("program-gone");
    let mut program = Program::older(&server, &both());
    assert!(program.waits_for(1, &number(1)).is_none());
    let asked = program.next();
    let cancelled = json!({
        "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 1 },
    });
    program.send(&cancelled, &[]);
    program.replies(&asked, &yes());
    assert_eq!(state(&server, 1), "waiting for a person");

    assert!(program.waits_for(2, &number(2)).is_none());
    let asked = program.next();
    program.way.is_gone.store(true, Ordering::Release);
    server.gate.tidy(&server.core, &server.runner);
    program.replies(&asked, &yes());
    assert_eq!(state(&server, 2), "waiting for a person");
    program.way.is_gone.store(false, Ordering::Release);

    // Nobody answers in time.
    assert!(program.waits_for(3, &number(3)).is_none());
    let asked = program.next();
    let later = Instant::now() + Duration::from_secs(601);
    assert_eq!(server.gate.jobs.tidy(later).len(), 3);
    server.gate.settle(&server.core);
    assert_eq!(program.next()["method"], "notifications/cancelled");
    let answer = program.next()["result"]["content"][0]["text"].to_string();
    assert!(answer.contains("Nobody has answered"), "{answer}");
    program.replies(&asked, &yes());
    assert_eq!(server.runner.begun.lock().unwrap().len(), 0);

    // The emergency stop cuts all of them off.
    assert!(program.waits_for(4, &number(4)).is_none());
    let asked = program.next();
    server.gate.set_over(&server.core, true);
    server.gate.set_over(&server.core, false);
    program.replies(&asked, &yes());
    assert_eq!(state(&server, 4), "waiting for a person");
}

#[test]
fn what_has_changed_since_the_yes_is_asked_again_in_the_program() {
    let server = switched_on("program-changed");
    let leave = |who: &[&'static str]| *server.runner.leaving.lock().unwrap() = who.to_vec();
    let mut program = Program::older(&server, &both());
    leave(&["Ben"]);
    assert!(program.waits_for(1, &number(8)).is_none());
    let asked = program.next();
    leave(&["Ben", "Cem"]);
    while_working(&server, || {
        program.replies(&asked, &yes());
        let asked = program.next();
        let text = asked["params"]["message"].as_str().unwrap();
        assert!(
            text.starts_with("Something has changed") && text.contains("Ben, Cem"),
            "{text}"
        );
        program.replies(&asked, &yes());
        assert_eq!(program.next()["result"]["structuredContent"], number(8));
    });
    leave(&["Dan"]);
    let mut program = Program::new(&server);
    let asked = program.calls(DESTROYS, &number(8), &json!({}));
    leave(&["Eve"]);
    while_working(&server, || {
        let asked = program.calls(DESTROYS, &number(8), &again(&asked, &yes()));
        assert_eq!(asked["resultType"], "input_required");
        let result = program.calls(DESTROYS, &number(8), &again(&asked, &yes()));
        assert_eq!(result["structuredContent"], number(8));
    });
}

#[test]
fn an_agent_cannot_show_its_person_one_question_after_the_other() {
    let server = switched_on("program-limits");
    let limits = OwnLimits {
        questions: Some(1),
        questions_a_minute: Some(3),
        ..OwnLimits::default()
    };
    server.change(Change::Limits(limits));
    let mut program = Program::new(&server);
    let mut kinds = Vec::new();
    for _ in 0..5 {
        let result = program.calls(DESTROYS, &number(1), &json!({}));
        kinds.push(result["resultType"].as_str().unwrap().to_owned());
    }
    let (asks, waits) = ("input_required", "complete");
    assert_eq!(kinds, [asks, asks, asks, waits, waits]);
    let result = program.calls(DESTROYS, &number(2), &json!({}));
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("wait for a person already")
    );
}

#[test]
fn an_answer_after_a_restart_hears_that_nothing_has_happened() {
    let server = switched_on("program-restart");
    let mut program = Program::new(&server);
    let asked = program.calls(DESTROYS, &number(1), &json!({}));
    let new = Server {
        gate: Gate::new(server.core.folder(), "0"),
        core: Core::open(server.core.folder()).0,
        runner: Echo::default(),
        id: server.id.clone(),
    };
    let tool = Tool::danger("sample.destroys", "It destroys a number.").of::<Input, Input>();
    new.core.offer(vec![Source::new(None, vec![tool])]);
    new.gate.catch_up(&new.core, &new.runner);
    program.server = &new;
    let result = program.calls(DESTROYS, &number(1), &again(&asked, &yes()));
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("started anew before a person had answered"),
        "{text}"
    );
    assert_eq!(new.runner.begun.lock().unwrap().len(), 0);
}
