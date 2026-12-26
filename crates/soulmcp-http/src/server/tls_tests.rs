//! The encrypted port, with certificates made here.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::PathBuf;
use std::time::Instant;

use rcgen::{CertificateParams, KeyPair};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::version::{TLS12, TLS13};
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, StreamOwned, SupportedProtocolVersion,
};
use soulkit::testing::{Rng, folder};

use super::tests::{Echo, HEAD, LONG, SHORT, ask, connect, server, status, strangers, until};
use super::*;
use crate::tls::{Files, TlsError};

type Client = StreamOwned<ClientConnection, TcpStream>;

/// A certificate that trusts itself, for these names, and its key.
fn pair(names: &[&str]) -> (String, String) {
    let key = KeyPair::generate().unwrap();
    let names: Vec<_> = names.iter().map(|name| (*name).to_owned()).collect();
    let params = CertificateParams::new(names).unwrap();
    (params.self_signed(&key).unwrap().pem(), key.serialize_pem())
}

fn files(name: &str) -> Files {
    let folder: PathBuf = folder(name);
    Files {
        certificate: folder.join("fullchain.pem"),
        key: folder.join("privkey.pem"),
    }
}

fn write(files: &Files, (certificate, key): &(String, String)) {
    fs::write(&files.certificate, certificate).unwrap();
    fs::write(&files.key, key).unwrap();
}

/// A server that encrypts with this pair.
fn encrypted(
    name: &str,
    pair: &(String, String),
    change: impl FnOnce(&mut Options),
) -> (Server<Echo>, Arc<Tls>) {
    let files = files(name);
    write(&files, pair);
    let tls = Arc::new(Tls::open(files).unwrap());
    let own = Arc::clone(&tls);
    let server = server(|options| {
        options.tls = Some(own);
        change(options);
    });
    (server, tls)
}

/// Somebody who trusts only this certificate.
fn client(certificate: &str, version: &'static SupportedProtocolVersion) -> ClientConnection {
    let mut roots = RootCertStore::empty();
    let certificate = CertificateDer::from_pem_slice(certificate.as_bytes());
    roots.add(certificate.unwrap()).unwrap();
    let config = ClientConfig::builder_with_provider(Arc::new(crate::tls::provider()))
        .with_protocol_versions(&[version])
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from("localhost").unwrap();
    ClientConnection::new(Arc::new(config), name).unwrap()
}

/// Connects as somebody who trusts only this certificate.
fn trusting(
    server: &Server<Echo>,
    certificate: &str,
    version: &'static SupportedProtocolVersion,
) -> Client {
    StreamOwned::new(client(certificate, version), connect(server))
}

fn asks(client: &mut Client, bytes: &[u8]) -> io::Result<String> {
    client.write_all(bytes)?;
    let mut answer = String::new();
    client.read_to_string(&mut answer)?;
    Ok(answer)
}

#[test]
fn both_versions_are_spoken_and_large_bodies_arrive() {
    let pair = pair(&["localhost"]);
    let (server, _) = encrypted("versions", &pair, |options| options.most_body = 300_000);
    let body = "a".repeat(200_000);
    let request = format!("{HEAD}Content-Length: {}\r\n\r\n{body}", body.len());
    for version in [&TLS13, &TLS12] {
        let mut client = trusting(&server, &pair.0, version);
        // Reading to the end only works if the server has said that it is one.
        let answer = asks(&mut client, request.as_bytes()).unwrap();
        assert_eq!(status(&answer), "200");
        assert!(answer.ends_with(&body));
        assert_eq!(client.conn.protocol_version(), Some(version.version));
        let asks_first = format!("{HEAD}Expect: 100-continue\r\nContent-Length: 0\r\n\r\n");
        let mut client = trusting(&server, &pair.0, version);
        let answer = asks(&mut client, asks_first.as_bytes()).unwrap();
        assert!(answer.starts_with("HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200"));
    }
}

#[test]
fn an_encrypted_agent_that_hangs_up_is_noticed() {
    let pair = pair(&["localhost"]);
    let (server, _) = encrypted("hangs-up", &pair, |_| ());
    let request = b"POST /stream HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer k\r\n\r\n";
    for says_so in [true, false] {
        let mut client = trusting(&server, &pair.0, &TLS13);
        client.write_all(request).unwrap();
        client.read_exact(&mut [0; 300]).unwrap();
        assert_eq!(server.connections(), 1);
        if says_so {
            client.conn.send_close_notify();
            client.conn.complete_io(&mut client.sock).unwrap();
        } else {
            drop(client);
        }
        until(|| server.connections() == 0);
    }
}

#[test]
fn a_new_pair_counts_for_new_connections_only() {
    let (old, new) = (pair(&["localhost"]), pair(&["localhost"]));
    let (server, tls) = encrypted("renewed", &old, |_| ());
    let request = format!("{HEAD}\r\n");
    let trusts = |pair: &(String, String)| {
        match asks(&mut trusting(&server, &pair.0, &TLS13), request.as_bytes()) {
            Ok(answer) => {
                assert_eq!(status(&answer), "200");
                true
            }
            // Nothing else may keep them from an answer.
            Err(error) => {
                let why = error.get_ref().and_then(|why| why.downcast_ref());
                let is_other = matches!(why, Some(rustls::Error::InvalidCertificate(_)));
                assert!(is_other, "{error:?}");
                false
            }
        }
    };
    assert!(tls.look().is_none());
    let mut streaming = trusting(&server, &old.0, &TLS13);
    let stream = b"POST /stream HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer k\r\n\r\n";
    streaming.write_all(stream).unwrap();
    streaming.read_exact(&mut [0; 300]).unwrap();

    // Half of it is written, then the other half: nobody has to hear of that.
    fs::write(&tls.files().certificate, &new.0).unwrap();
    assert!(tls.look().is_none());
    fs::write(&tls.files().key, format!("{}\n", new.1)).unwrap();
    assert!(tls.look().is_none());
    assert!(trusts(&old) && !trusts(&new));
    assert!(matches!(tls.look(), Some(Ok(()))));
    assert!(trusts(&new) && !trusts(&old));
    assert!(tls.look().is_none());
    streaming.read_exact(&mut [0; 300]).unwrap();

    // The key of another certificate, and then none at all.
    fs::write(&tls.files().key, format!("{}\n\n", old.1)).unwrap();
    assert!(tls.look().is_none());
    let looked = tls.look();
    assert!(matches!(looked, Some(Err(TlsError::Mismatch(..)))));
    assert!(tls.look().is_none() && trusts(&new));
    fs::remove_file(&tls.files().key).unwrap();
    assert!(tls.look().is_none());
    let looked = tls.look();
    assert!(matches!(looked, Some(Err(TlsError::Unreadable(..)))));
    assert!(tls.look().is_none() && trusts(&new));
    fs::write(&tls.files().key, &new.1).unwrap();
    // It may be taken at once, since the last one could not be read, but not later.
    assert!((0..2).any(|_| matches!(tls.look(), Some(Ok(())))));
    assert!(trusts(&new));
}

/// What of `Tls::open` goes wrong, as text.
fn wrong(files: &Files) -> String {
    let error = Tls::open(files.clone()).unwrap_err();
    format!("{error:?}")
}

#[test]
fn what_is_wrong_with_a_pair_is_said_without_showing_the_key() {
    let (good, files) = (pair(&["localhost"]), files("wrong"));
    let secret = good.1.lines().nth(1).unwrap().to_owned();
    let same = |text: &str| text.to_owned();
    let damaged = good.1.replace(&secret, &format!("!{secret}"));
    let headless = good
        .1
        .replace("-----BEGIN PRIVATE KEY-----", "-----BEGIN PRIVATE KEY");
    let short = good.1.replace(&secret, &secret[..secret.len() - 8]);
    let no_key = good.1.replace("PRIVATE KEY", "PUBLIC KEY");
    let today = good.1.replace("PRIVATE KEY", "ENCRYPTED PRIVATE KEY");
    let title = "-----BEGIN PRIVATE KEY-----\n";
    let old = format!("{title}Proc-Type: 4,ENCRYPTED\nDEK-Info: AES-256-CBC,00\n\n");
    let old = good.1.replace(title, &old);
    let junk = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
    let cases = [
        ("Mismatch", same(&good.0), pair(&["localhost"]).1),
        ("NoCertificate", same(&good.1), same(&good.1)),
        ("NoCertificate", String::new(), same(&good.1)),
        ("BadCertificate", same(junk), same(&good.1)),
        ("NoKey", same(&good.0), same(&good.0)),
        ("NoKey", same(&good.0), damaged),
        ("NoKey", same(&good.0), headless),
        ("NoKey", same(&good.0), no_key),
        ("BadKey", same(&good.0), short),
        ("EncryptedKey", same(&good.0), today),
        ("EncryptedKey", same(&good.0), old),
    ];
    for (expected, certificate, key) in cases {
        write(&files, &(certificate, key));
        let said = wrong(&files);
        assert!(
            said.starts_with(&format!("{expected}(")),
            "{expected}: {said}"
        );
        assert!(!said.contains(&secret[..12]), "{said}");
    }
    fs::remove_file(&files.key).unwrap();
    assert!(wrong(&files).starts_with("Unreadable("));
    fs::create_dir(&files.key).unwrap();
    assert!(wrong(&files).starts_with("Unreadable("));
    // Both may be in one file, with the key in front.
    fs::write(&files.certificate, format!("{}{}", good.1, good.0)).unwrap();
    let key = files.certificate.clone();
    assert!(Tls::open(Files { key, ..files }).is_ok());
}

#[test]
fn a_certificate_says_how_agents_call_the_server() {
    let host = |name: &str, names: &[&str], address: &str| {
        let files = files(name);
        write(&files, &pair(names));
        let tls = Tls::open(files).unwrap();
        (tls.host(address.parse().unwrap()), tls)
    };
    let (name, tls) = host(
        "names",
        &["*.example.com", "mc.example.com", "10.0.0.5"],
        "0.0.0.0",
    );
    assert_eq!(name.as_deref(), Some("mc.example.com"));
    let address = tls.host("10.0.0.5".parse().unwrap());
    assert_eq!(address.as_deref(), Some("10.0.0.5"));
    assert!(tls.is_for("other.example.com") && tls.is_for("MC.example.com"));
    assert!(!tls.is_for("example.org") && !tls.is_for("") && !tls.is_for("127.0.0.1"));
    let (name, _) = host("wildcard", &["*.example.com"], "127.0.0.1");
    assert_eq!(name.as_deref(), Some("*.example.com"));
    assert_eq!(host("address", &["10.0.0.5"], "0.0.0.0").0, None);
}

/// Sends this and waits until the server ends the connection. `is_all` says that nothing more comes.
fn ended(server: &Server<Echo>, bytes: &[u8], is_all: bool) {
    let mut stream = connect(server);
    let _ = stream.write_all(bytes);
    if is_all {
        let _ = stream.shutdown(Shutdown::Write);
    }
    if let Err(error) = stream.read_to_end(&mut Vec::new()) {
        assert_eq!(error.kind(), ErrorKind::ConnectionReset, "{bytes:?}");
    }
}

#[test]
fn nobody_holds_a_thread_who_does_not_shake_hands() {
    let pair = pair(&["localhost"]);
    let (server, _) = encrypted("plain", &pair, |_| ());
    let plain = ask(&server, format!("{HEAD}\r\n").as_bytes());
    assert!(
        status(&plain) == "400" && plain.contains("https://"),
        "{plain}"
    );
    let (server, _) = encrypted("quiet", &pair, |options| options.head_time = SHORT);
    // The beginning of a handshake, of which the rest never comes.
    let half = [22, 3, 1, 2, 0, 1, 0, 1, 252, 3, 3];
    for bytes in [&b""[..], &half, &[22; 40], b"\0\0\0", b"get / "] {
        ended(&server, bytes, false);
    }
    // One byte at a time does not make it longer.
    let (start, mut slow) = (Instant::now(), connect(&server));
    let pause = Some(Duration::from_millis(20));
    slow.set_read_timeout(pause).unwrap();
    // A record that is far from whole when the time is over.
    let mut bytes = [22, 3, 1, 63, 255, 1, 0, 63, 251, 3, 3].into_iter();
    loop {
        assert!(start.elapsed() < LONG);
        let _ = slow.write_all(&[bytes.next().unwrap_or(0)]);
        match slow.read(&mut [0; 64]) {
            Ok(0) => break,
            Err(error) if error.kind() == ErrorKind::ConnectionReset => break,
            _ => {}
        }
    }

    let (server, _) = encrypted("held", &pair, |options| options.connections = 3);
    let held: Vec<_> = (0..3).map(|_| connect(&server)).collect();
    until(|| server.connections() == 3);
    let mut client = trusting(&server, &pair.0, &TLS13);
    let answer = asks(&mut client, format!("{HEAD}\r\n").as_bytes()).unwrap();
    assert_eq!(status(&answer), "200");
    drop(held);
}

#[test]
fn an_encrypted_stranger_counts_from_the_first_byte_to_the_end() {
    let pair = pair(&["localhost"]);
    let files = files("strangers");
    write(&files, &pair);
    let tls = Arc::new(Tls::open(files).unwrap());
    let encrypts = |options: &mut Options| options.tls = Some(Arc::clone(&tls));
    let quiet = strangers(encrypts, |_| ());
    let half = strangers(encrypts, |stream| {
        let _ = stream.write_all(&[22, 3, 1, 2, 0, 1]);
    });
    let refused = strangers(encrypts, |stream| {
        let mut client = client(&pair.0, &TLS13);
        let mut line = rustls::Stream::new(&mut client, stream);
        let _ = line.write_all(b"POST /mcp HTTP/1.1\r\nHost: a\r\n\r\n");
    });
    let most = [quiet, half, refused];
    assert!(most.iter().flatten().all(|most| *most <= 8), "{most:?}");
}

/// Handshakes and records with damaged bytes end the connection, and nothing else.
#[test]
fn damaged_records_do_no_harm() {
    let pair = pair(&["localhost"]);
    let (server, _) = encrypted("damaged", &pair, |options| options.connections = 32);
    let mut random = Rng::new(7);
    let end = Instant::now() + Duration::from_secs(1);
    while Instant::now() < end {
        let mut client = trusting(&server, &pair.0, &TLS13);
        let mut hello = Vec::new();
        client.conn.write_tls(&mut hello).unwrap();
        for _ in 0..=random.below(3) {
            let at = random.below(u32::try_from(hello.len()).unwrap()) as usize;
            hello[at] = u8::try_from(random.below(256)).unwrap();
        }
        // Some wait for more than was sent.
        ended(&server, &hello, true);
    }
    let mut client = trusting(&server, &pair.0, &TLS13);
    let answer = asks(&mut client, format!("{HEAD}\r\n").as_bytes()).unwrap();
    assert_eq!(status(&answer), "200");
}
