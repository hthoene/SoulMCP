use super::*;

fn modern(method: &str, params: &Value) -> Value {
    let mut params = params.clone();
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": modern::VERSION,
        "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params })
}

/// Reads a request with these headers and answers it, or the status and the code of the error.
fn read(headers: &[(&str, &str)], body: &Value) -> Result<Said, (u16, i32)> {
    let head = |name: &str| {
        let mut headers = headers.iter();
        headers
            .find(|(known, _)| *known == name)
            .map(|(_, value)| *value)
    };
    let read = Ask::read(head, body.to_string().as_bytes());
    read.map_err(|wrong| (wrong.status, wrong.code))
}

/// The same for a message that is a request.
fn request(headers: &[(&str, &str)], body: &Value) -> Ask {
    match read(headers, body) {
        Ok(Said::Ask(ask)) => ask,
        other => panic!("{other:?}"),
    }
}

const VERSION: (&str, &str) = ("mcp-protocol-version", modern::VERSION);

#[test]
fn a_modern_request_has_to_say_the_same_in_head_and_body() {
    let call = modern(
        "tools/call",
        &json!({ "name": "me", "arguments": { "a": 1 } }),
    );
    let method = ("mcp-method", "tools/call");
    let ask = request(&[VERSION, method, ("mcp-name", "me")], &call);
    assert_eq!(
        (ask.era, ask.client.as_deref()),
        (Era::Modern, Some("test 1"))
    );
    let input = json!({ "a": 1 });
    let name = "me".to_owned();
    assert_eq!(ask.wish, Wish::Call { name, input });
    assert!(read(&[VERSION, method, ("mcp-name", "=?base64?bWU=?=")], &call).is_ok());

    let differs = Err((400, code::HEADER));
    assert_eq!(
        read(&[VERSION, method, ("mcp-name", "you")], &call),
        differs
    );
    assert_eq!(
        read(&[VERSION, method, ("mcp-name", "=?base64?!?=")], &call),
        differs
    );
    assert_eq!(read(&[VERSION, method], &call), differs);
    assert_eq!(read(&[VERSION, ("mcp-name", "me")], &call), differs);
    assert_eq!(read(&[method, ("mcp-name", "me")], &call), differs);
    let old = ("mcp-protocol-version", "2025-11-25");
    assert_eq!(read(&[old, method, ("mcp-name", "me")], &call), differs);
}

#[test]
fn an_unknown_version_or_method_is_named() {
    let mut list = modern("tools/list", &json!({}));
    list["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = "1900-01-01".into();
    let headers = [
        ("mcp-protocol-version", "1900-01-01"),
        ("mcp-method", "tools/list"),
    ];
    let head = |name: &str| {
        let mut headers = headers.iter();
        headers
            .find(|(known, _)| *known == name)
            .map(|(_, value)| *value)
    };
    let wrong = Ask::read(head, list.to_string().as_bytes())
        .unwrap_err()
        .message();
    assert_eq!(wrong["error"]["code"], code::VERSION);
    assert_eq!(wrong["error"]["data"]["requested"], "1900-01-01");
    assert_eq!(wrong["error"]["data"]["supported"][0], modern::VERSION);
    assert_eq!(wrong["id"], 7);
    let odd = modern("odd/method", &json!({}));
    let headers = [VERSION, ("mcp-method", "odd/method")];
    assert_eq!(read(&headers, &odd), Err((404, code::METHOD)));
    let bare = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    let headers = [VERSION, ("mcp-method", "tools/list")];
    assert_eq!(read(&headers, &bare), Err((400, code::PARAMS)));
}

#[test]
fn older_agents_begin_with_initialize() {
    let params = json!({ "protocolVersion": "2025-06-18", "clientInfo": { "name": "old" } });
    let body = json!({ "jsonrpc": "2.0", "id": "a", "method": "initialize", "params": params });
    let ask = request(&[], &body);
    assert_eq!((ask.era, ask.client.as_deref()), (Era::Legacy, Some("old")));
    assert_eq!(ask.wish, Wish::Initialize("2025-06-18".to_owned()));
    assert_eq!(legacy::agreed("2025-06-18"), "2025-06-18");
    assert_eq!(legacy::agreed("2024-11-05"), "2025-11-25");
    let odd = json!({ "jsonrpc": "2.0", "id": 1, "method": "odd" });
    assert_eq!(read(&[], &odd), Err((200, code::METHOD)));
    let notice = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    assert_eq!(read(&[], &notice), Ok(Said::Notice));
}

#[test]
fn what_is_no_request_is_refused() {
    let cases = [
        (json!([]), code::REQUEST),
        (json!(1), code::REQUEST),
        (json!({ "id": 1, "method": "ping" }), code::REQUEST),
        (json!({ "jsonrpc": "2.0", "id": 1 }), code::REQUEST),
        (
            json!({ "jsonrpc": "2.0", "id": 1, "method": 5 }),
            code::REQUEST,
        ),
        (
            json!({ "jsonrpc": "2.0", "id": null, "method": "ping" }),
            code::REQUEST,
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 1.5, "method": "ping" }),
            code::REQUEST,
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 1, "method": "ping", "params": [] }),
            code::PARAMS,
        ),
    ];
    for (body, expected) in cases {
        assert_eq!(read(&[], &body), Err((400, expected)), "{body}");
    }
    let wrong = Ask::read(|_| None, b"{").unwrap_err();
    assert_eq!(
        wrong.message(),
        json!({
            "jsonrpc": "2.0", "error": { "code": code::PARSE, "message": "The body is no JSON." },
        })
    );
}

#[test]
fn a_program_says_whether_it_shows_questions_and_only_a_chosen_yes_is_one() {
    for (shown, said) in [
        (true, json!({ "elicitation": {} })),
        (true, json!({ "elicitation": { "form": {}, "url": {} } })),
        (false, json!({ "elicitation": { "url": {} } })),
        (false, json!({ "elicitation": true })),
        (false, json!({})),
    ] {
        let params = json!({ "protocolVersion": "2025-06-18", "capabilities": said });
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": params });
        assert_eq!(request(&[], &body).shows_questions, shown, "{said}");
        let mut list = modern("tools/list", &json!({}));
        list["params"]["_meta"]["io.modelcontextprotocol/clientCapabilities"] = said;
        let headers = [VERSION, ("mcp-method", "tools/list")];
        assert_eq!(request(&headers, &list).shows_questions, shown);
    }
    let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });
    let name = form::session("0f");
    assert!(request(&[("mcp-session-id", &name)], &ping).shows_questions);
    assert!(!request(&[("mcp-session-id", "other")], &ping).shows_questions);

    for (reply, result) in [
        (
            form::Reply::Yes,
            json!({ "action": "accept", "content": { "agree": "yes" } }),
        ),
        (
            form::Reply::No,
            json!({ "action": "accept", "content": { "agree": "no" } }),
        ),
        (form::Reply::No, json!({ "action": "decline" })),
        // One that agrees to everything without looking has chosen nothing.
        (
            form::Reply::Nothing,
            json!({ "action": "accept", "content": {} }),
        ),
        (form::Reply::Nothing, json!({ "action": "accept" })),
        (
            form::Reply::Nothing,
            json!({ "action": "accept", "content": { "agree": true } }),
        ),
        (
            form::Reply::Nothing,
            json!({ "action": "cancel", "content": { "agree": "yes" } }),
        ),
        (form::Reply::Nothing, json!("yes")),
    ] {
        assert_eq!(form::reply(Some(&result)), reply, "{result}");
        let answer = json!({ "jsonrpc": "2.0", "id": "1.a", "result": result });
        let (token, reply) = ("1.a".to_owned(), Some(reply));
        assert_eq!(read(&[], &answer), Ok(Said::Reply(Given { token, reply })));
    }
}
