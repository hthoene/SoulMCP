use std::io::{Read, Write};
use std::net::UdpSocket;
use std::sync::atomic::AtomicUsize;
use std::time::Instant;

use soulkit::testing::Rng;

use super::*;

/// Lets in whoever has the key `k`, and answers with what came. Only 3 at the same time may ask for
/// `/few`.
#[derive(Default)]
pub(super) struct Echo {
    there: Arc<()>,
    /// The lines of those who ask for `/later`.
    kept: Mutex<Vec<Line>>,
}

impl Service for Echo {
    type Pass = (IpAddr, Arc<()>);

    fn admit(&self, head: &Head, from: IpAddr) -> Result<Self::Pass, Answer> {
        if head.bearer() != Some("k") {
            return Err(Answer::empty(401));
        }
        let there = Arc::clone(&self.there);
        if head.path == "/few" && Arc::strong_count(&there) > 4 {
            return Err(Answer::empty(429));
        }
        Ok((from, there))
    }

    fn answer(
        &self,
        (from, _): &Self::Pass,
        head: &Head,
        body: &[u8],
        line: &mut Line,
    ) -> Option<Answer> {
        if head.path == "/stream" {
            while !line.is_gone() {
                line.event(b"{}").ok()?;
                thread::sleep(Duration::from_millis(5));
            }
            return None;
        }
        if head.path == "/later" {
            locked(&self.kept).push(line.keep());
            // Nobody hears that any more.
            return Some(Answer::empty(500));
        }
        let from = from.to_string().into_bytes();
        Some(Answer::json(200, [&from, &b" "[..], body].concat()))
    }
}

pub(super) fn server(change: impl FnOnce(&mut Options)) -> Server<Echo> {
    let address = SocketAddr::from(([127, 0, 0, 1], 0));
    let mut options = Options::new(address, 8, Vec::new());
    options.head_time = Duration::from_millis(300);
    options.body_time = Duration::from_millis(300);
    options.most_body = 2000;
    change(&mut options);
    Server::start(options, Arc::new(Echo::default())).unwrap()
}

pub(super) fn connect(server: &Server<Echo>) -> TcpStream {
    let stream = TcpStream::connect(server.address()).unwrap();
    let time = Some(Duration::from_secs(5));
    stream.set_read_timeout(time).unwrap();
    stream
}

/// Sends bytes and answers all that comes back.
pub(super) fn ask(server: &Server<Echo>, bytes: &[u8]) -> String {
    let mut stream = connect(server);
    let _ = stream.write_all(bytes);
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer);
    String::from_utf8_lossy(&answer).into_owned()
}

pub(super) fn status(answer: &str) -> &str {
    answer.split(' ').nth(1).unwrap_or("none")
}

pub(super) const HEAD: &str = "POST /mcp HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer k\r\n";

#[test]
fn requests_are_answered() {
    let server = server(|_| ());
    let body = ask(
        &server,
        format!("{HEAD}Content-Length: 5\r\n\r\nhello").as_bytes(),
    );
    assert!(
        body.starts_with("HTTP/1.1 200 OK\r\n") && body.ends_with("127.0.0.1 hello"),
        "{body}"
    );
    let pieces = "Transfer-Encoding: chunked\r\n\r\n3;a=b\r\nhel\r\n02\r\nlo\r\n0\r\n\r\n";
    assert!(ask(&server, format!("{HEAD}{pieces}").as_bytes()).ends_with(" hello"));
    let asks = format!("{HEAD}Expect: 100-continue\r\nContent-Length: 0\r\n\r\n");
    assert!(ask(&server, asks.as_bytes()).starts_with("HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200"));
    // The second one would be that of somebody else behind a proxy.
    let two = format!("{HEAD}Content-Length: 1\r\n\r\na{HEAD}\r\n");
    assert_eq!(ask(&server, two.as_bytes()).matches("HTTP/1.1").count(), 1);
}

#[test]
fn what_is_wrong_too_large_or_too_slow_is_refused() {
    // All cases at the same time.
    let server = server(|options| options.connections = 32);
    let long = "a".repeat(20_000);
    let cases: [(&str, String); 11] = [
        (
            "401",
            "POST /mcp HTTP/1.1\r\nHost: a\r\nContent-Length: 900000\r\n\r\n".into(),
        ),
        ("413", format!("{HEAD}Content-Length: 2001\r\n\r\n")),
        (
            "413",
            format!("{HEAD}Transfer-Encoding: chunked\r\n\r\nfff\r\n"),
        ),
        (
            "400",
            format!("{HEAD}Transfer-Encoding: chunked\r\n\r\n-1\r\n"),
        ),
        (
            "400",
            format!("{HEAD}Transfer-Encoding: chunked\r\n\r\n1\r\nab\r\n"),
        ),
        (
            "400",
            format!("{HEAD}Transfer-Encoding: chunked\r\n\r\n1\na\n0\n\n"),
        ),
        (
            "400",
            format!("{HEAD}Transfer-Encoding: chunked\r\n\r\n0\r\nHost: b\r\n\r\n"),
        ),
        ("431", format!("{HEAD}X-A: {long}\r\n\r\n")),
        ("408", format!("{HEAD}Content-Length: 5\r\n\r\nhe")),
        ("408", "POST /mcp HT".into()),
        ("400", "\u{16}\u{3}\u{1}\r\n\r\n".into()),
    ];
    thread::scope(|scope| {
        for (expected, text) in &cases {
            let server = &server;
            scope.spawn(move || {
                let answer = ask(server, text.as_bytes());
                let text: String = text.chars().take(90).collect();
                assert_eq!(status(&answer), *expected, "{text:?}");
            });
        }
    });
}

#[test]
fn only_known_proxies_say_whom_they_speak_for() {
    let forwarded = "X-Forwarded-For: 9.9.9.9, 10.1.1.1\r\nX-Forwarded-For: 10.0.0.2\r\n\r\n";
    let request = format!("{HEAD}{forwarded}");
    let from = |proxies: &[&str]| {
        let proxies = proxies.iter().map(|ip| ip.parse().unwrap()).collect();
        let answer = ask(
            &server(|options| options.proxies = proxies),
            request.as_bytes(),
        );
        answer.rsplit("\r\n").next().unwrap().trim().to_owned()
    };
    assert_eq!(from(&[]), "127.0.0.1");
    assert_eq!(from(&["10.0.0.2"]), "127.0.0.1");
    assert_eq!(from(&["127.0.0.1"]), "10.0.0.2");
    assert_eq!(from(&["127.0.0.1", "10.0.0.2"]), "10.1.1.1");
}

#[test]
fn the_end_cuts_all_connections() {
    let mut server = server(|options| options.head_time = Duration::from_secs(60));
    let quiet = connect(&server);
    let mut stream = connect(&server);
    write!(
        stream,
        "POST /stream HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer k\r\n\r\n"
    )
    .unwrap();
    let mut some = [0; 300];
    stream.read_exact(&mut some).unwrap();
    assert!(String::from_utf8_lossy(&some).contains("data: {}\n\n"));
    assert_eq!(server.connections(), 2);
    let start = Instant::now();
    server.stop();
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(server.connections(), 0);
    assert!(TcpStream::connect(server.address()).is_err());
    drop(quiet);
}

#[test]
fn an_agent_that_hangs_up_is_noticed() {
    let server = server(|_| ());
    let mut stream = connect(&server);
    write!(
        stream,
        "POST /stream HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer k\r\n\r\n"
    )
    .unwrap();
    stream.read_exact(&mut [0; 100]).unwrap();
    drop(stream);
    let start = Instant::now();
    while server.connections() > 0 {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(5));
    }
}

/// An address of this machine that is not only for itself, since strangers have no limit there;
/// `None` without a network. Nothing is sent.
fn own_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let address = socket.local_addr().ok()?.ip();
    (!address.is_loopback()).then_some(address)
}

/// Opens lines from one address that is a stranger's, does `speak` on each, and tells how many the
/// server had at the same time.
pub(super) fn strangers(
    change: impl FnOnce(&mut Options),
    speak: impl Fn(&mut TcpStream) + Sync,
) -> Option<usize> {
    let own = own_address()?;
    let server = server(|options| {
        options.address = SocketAddr::from(([0, 0, 0, 0], 0));
        options.connections = 32;
        change(options);
    });
    let address = SocketAddr::new(own, server.address().port());
    let (is_over, most) = (AtomicBool::new(false), AtomicUsize::new(0));
    thread::scope(|scope| {
        scope.spawn(|| {
            while !is_over.load(Ordering::Acquire) {
                most.fetch_max(server.connections(), Ordering::AcqRel);
            }
        });
        let speak = &speak;
        let lines: Vec<_> = (0..20)
            .map(|_| {
                scope.spawn(move || {
                    let mut stream = TcpStream::connect(address).unwrap();
                    let time = Some(Duration::from_secs(5));
                    stream.set_read_timeout(time).unwrap();
                    speak(&mut stream);
                    thread::sleep(Duration::from_millis(200));
                })
            })
            .collect();
        for line in lines {
            line.join().unwrap();
        }
        is_over.store(true, Ordering::Release);
    });
    Some(most.into_inner())
}

#[test]
fn a_stranger_counts_until_the_line_has_ended() {
    let refused = |stream: &mut TcpStream| {
        let _ = stream.write_all(b"POST /mcp HTTP/1.1\r\nHost: a\r\n\r\n");
    };
    let slow = |stream: &mut TcpStream| {
        let _ = stream.write_all(b"POST");
    };
    let most = [strangers(|_| (), refused), strangers(|_| (), slow)];
    assert!(most.iter().flatten().all(|most| *most <= 8), "{most:?}");
}

#[test]
fn somebody_let_in_counts_until_the_line_has_ended() {
    let long = Duration::from_secs(3);
    let server = server(|options| {
        options.head_time = long;
        options.body_time = long;
    });
    let head = "POST /few HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer k\r\n";
    let whole = format!("{head}Content-Length: 0\r\n\r\n");
    let hold = |length: &str| {
        let mut stream = connect(&server);
        write!(stream, "{head}{length}\r\n\r\n").unwrap();
        stream
    };
    // One whose body does not come, and two that are refused and do not hang up. A busy machine
    // may take so long that one of them has ended before the others are there: then once more.
    let held = (0..10).find_map(|_| {
        let held = [
            hold("Content-Length: 9"),
            hold("Content-Length: 9999"),
            hold("Content-Length: 9999"),
        ];
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            if status(&ask(&server, whole.as_bytes())) == "429" {
                return Some(held);
            }
        }
        None
    });
    assert!(held.is_some());
    // They end by themselves, and nobody has to do anything for it.
    let start = Instant::now();
    while status(&ask(&server, whole.as_bytes())) != "200" {
        assert!(start.elapsed() < Duration::from_secs(30));
    }
    drop(held);
}

#[test]
fn whoever_shows_no_key_gives_way_and_nobody_else() {
    let server = server(|options| {
        options.connections = 3;
        options.head_time = Duration::from_secs(60);
    });
    let whole = format!("{HEAD}Content-Length: 0\r\n\r\n");
    let held = |bytes: &str| -> Vec<_> {
        let lines = (0..3).map(|_| {
            let mut stream = connect(&server);
            stream.write_all(bytes.as_bytes()).unwrap();
            stream
        });
        let held = lines.collect();
        let start = Instant::now();
        while server.connections() < 3 {
            assert!(start.elapsed() < Duration::from_secs(5));
        }
        held
    };
    let slow = held("POST");
    assert_eq!(status(&ask(&server, whole.as_bytes())), "200");
    drop(slow);
    let start = Instant::now();
    while server.connections() > 0 {
        assert!(start.elapsed() < Duration::from_secs(5));
    }
    let head = "POST /stream HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer k\r\n\r\n";
    let mut streams = held(head);
    for stream in &mut streams {
        stream.read_exact(&mut [0; 200]).unwrap();
    }
    assert_eq!(status(&ask(&server, whole.as_bytes())), "none");
}

/// Damaged requests get an answer or none, and never bring anything down. `SOULMCP_FUZZ` is for how
/// many seconds it goes on.
#[test]
fn damaged_requests_do_no_harm() {
    let seconds = std::env::var("SOULMCP_FUZZ")
        .ok()
        .and_then(|text| text.parse().ok());
    let end = Instant::now() + Duration::from_secs(seconds.unwrap_or(1));
    let server = server(|options| {
        options.connections = 32;
        options.head_time = Duration::from_millis(20);
        options.body_time = Duration::from_millis(20);
    });
    let whole = [
        format!("{HEAD}Content-Length: 5\r\n\r\nhello"),
        format!("{HEAD}Transfer-Encoding: chunked\r\n\r\n3\r\nhel\r\n2\r\nlo\r\n0\r\n\r\n"),
    ];
    let pieces: [&[u8]; 12] = [
        b"\r\n",
        b"\r",
        b"\n",
        b":",
        b" ",
        b"\0",
        b"\xff",
        b"0",
        b"ffffffff",
        b"chunked",
        b"Content-Length: 1\r\n",
        b"\r\n\r\n",
    ];
    thread::scope(|scope| {
        for seed in 0..8 {
            let (server, whole) = (&server, &whole);
            scope.spawn(move || {
                let mut random = Rng::new(seed);
                while Instant::now() < end {
                    let mut bytes = random.pick(whole).unwrap().clone().into_bytes();
                    for _ in 0..=random.below(4) {
                        let length = u32::try_from(bytes.len()).unwrap();
                        let at = random.below(length + 1) as usize;
                        let to = (at + random.below(4) as usize).min(bytes.len());
                        let piece = random.pick(&pieces).unwrap();
                        bytes.splice(at..to, piece.iter().copied());
                    }
                    let answer = ask(server, &bytes);
                    let known = [
                        "200", "400", "401", "408", "413", "431", "501", "505", "none",
                    ];
                    assert!(known.contains(&status(&answer)), "{answer}");
                }
            });
        }
    });
    let request = format!("{HEAD}\r\n");
    assert_eq!(status(&ask(&server, request.as_bytes())), "200");
}

#[test]
fn a_kept_line_needs_no_thread_and_ends_with_the_server() {
    let mut server = server(|_| ());
    let service = Arc::clone(&server.shared.service);
    let head = "POST /later HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer k\r\n\r\n";
    let mut streams = [connect(&server), connect(&server), connect(&server)];
    let until = |is_so: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !is_so() {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(2));
        }
    };
    for (count, stream) in streams.iter_mut().enumerate() {
        stream.write_all(head.as_bytes()).unwrap();
        until(&|| locked(&service.kept).len() == count + 1);
    }
    let has_threads = || {
        let connections = locked(&server.shared.connections);
        let mut threads = connections.values().filter_map(|one| one.thread.as_ref());
        threads.any(|thread| !thread.is_finished())
    };
    until(&|| !has_threads());
    assert_eq!(server.connections(), 3);
    let [first, second, third] = &mut streams;
    let mut line = locked(&service.kept).remove(0);
    assert!(!line.is_gone());
    line.event(b"{}").unwrap();
    line.end();
    drop(line);
    until(&|| server.connections() == 2);
    let mut answer = String::new();
    first.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with("data: {}\n\n"));
    second.shutdown(Shutdown::Both).unwrap();
    until(&|| locked(&service.kept)[0].is_gone());
    server.stop();
    assert!(matches!(third.read(&mut [0]), Ok(0) | Err(_)));
    assert!(locked(&service.kept)[1].is_gone());
}
