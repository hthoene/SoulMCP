//! The certificate and the key of the operator: read from their files, and read again when those
//! change.

use std::fmt::{self, Debug, Formatter};
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::SystemTime;

use rustls::crypto::CryptoProvider;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{ServerConfig, ServerConnection};
use webpki::EndEntityCert;

/// Bytes of a file at most; a long chain has 10 kB.
const MOST_FILE: u64 = 1024 * 1024;

/// Why a pair cannot be used. It never holds anything of what is in the files, since that may be
/// the key.
#[derive(Debug)]
pub enum TlsError {
    /// A file cannot be read.
    Unreadable(PathBuf, io::Error),
    /// There is no certificate in the file for it.
    NoCertificate(PathBuf),
    /// The certificate in this file is damaged or of a kind nobody uses any more.
    BadCertificate(PathBuf),
    /// There is no private key in the file for it.
    NoKey(PathBuf),
    /// The private key can only be read with a password.
    EncryptedKey(PathBuf),
    /// The private key is damaged or of a kind we cannot use.
    BadKey(PathBuf),
    /// The key belongs to another certificate than the first one.
    Mismatch(PathBuf, PathBuf),
}

/// Where the operator keeps the pair, in PEM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Files {
    /// The certificate of the server, and then its chain.
    pub certificate: PathBuf,
    /// The private key.
    pub key: PathBuf,
}

/// A pair, ready for use. New sessions belong to it, so none outlives its certificate.
struct Pair {
    config: Arc<ServerConfig>,
    certificate: CertificateDer<'static>,
}

/// What tells a changed file: when it was written, and its size. `None` if it is not there.
type Stamp = Option<(SystemTime, u64)>;

struct Seen {
    /// Of the files that were read last.
    stamps: [Stamp; 2],
    /// Of files that have changed since. Whoever writes them may not be done yet.
    next: Option<[Stamp; 2]>,
    /// Permissions can change without the files.
    is_unreadable: bool,
}

/// The pair that is in use. Connections keep the one they began with.
pub struct Tls {
    files: Files,
    pair: RwLock<Pair>,
    seen: Mutex<Seen>,
}

impl Debug for Tls {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tls")
            .field("files", &self.files)
            .finish_non_exhaustive()
    }
}

impl Tls {
    /// Reads the pair.
    pub fn open(files: Files) -> Result<Self, TlsError> {
        let stamps = files.stamps();
        let pair = RwLock::new(files.load()?);
        let seen = Mutex::new(Seen {
            stamps,
            next: None,
            is_unreadable: false,
        });
        Ok(Self { files, pair, seen })
    }

    /// Where the pair comes from.
    pub const fn files(&self) -> &Files {
        &self.files
    }

    /// Takes a new pair if the files have changed and are the same as at the last look; to be
    /// called about once a second. `None` if there is nothing to say. After an error the old pair
    /// stays in use.
    pub fn look(&self) -> Option<Result<(), TlsError>> {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let stamps = self.files.stamps();
        let is_new = stamps != seen.stamps;
        if is_new && seen.next != Some(stamps) {
            seen.next = Some(stamps);
            return None;
        }
        seen.next = None;
        if !is_new && !seen.is_unreadable {
            return None;
        }
        seen.stamps = stamps;
        let loaded = self.files.load();
        let was_unreadable = seen.is_unreadable;
        seen.is_unreadable = matches!(loaded, Err(TlsError::Unreadable(..)));
        if !is_new && was_unreadable && seen.is_unreadable {
            return None;
        }
        Some(loaded.map(|pair| {
            *self.pair.write().unwrap_or_else(PoisonError::into_inner) = pair;
        }))
    }

    /// Whether the certificate is for this name or address.
    pub fn is_for(&self, name: &str) -> bool {
        let pair = self.pair.read().unwrap_or_else(PoisonError::into_inner);
        let certificate = EndEntityCert::try_from(&pair.certificate);
        let name = ServerName::try_from(name);
        let (Ok(certificate), Ok(name)) = (certificate, name) else {
            return false;
        };
        certificate.verify_is_valid_for_subject_name(&name).is_ok()
    }

    /// How agents have to call a server that listens at this address, so that they trust the
    /// certificate: the address itself, or else a name, which may begin with `*`.
    pub fn host(&self, address: IpAddr) -> Option<String> {
        let address = address.to_string();
        if self.is_for(&address) {
            return Some(address);
        }
        let pair = self.pair.read().unwrap_or_else(PoisonError::into_inner);
        let certificate = EndEntityCert::try_from(&pair.certificate).ok()?;
        let names = || certificate.valid_dns_names();
        let whole = names().find(|name| !name.starts_with('*'));
        whole.or_else(|| names().next()).map(str::to_owned)
    }

    /// The beginning of a connection.
    pub(crate) fn connection(&self) -> Result<ServerConnection, rustls::Error> {
        let pair = self.pair.read().unwrap_or_else(PoisonError::into_inner);
        ServerConnection::new(Arc::clone(&pair.config))
    }
}

impl Files {
    fn stamps(&self) -> [Stamp; 2] {
        [&self.certificate, &self.key].map(|path| {
            let data = fs::metadata(path).ok()?;
            Some((data.modified().ok()?, data.len()))
        })
    }

    fn load(&self) -> Result<Pair, TlsError> {
        let Self { certificate, key } = self;
        // What the parsers say of a mistake may hold a line of the file, so it goes no further.
        let text = read(certificate)?;
        let chain = CertificateDer::pem_slice_iter(&text).collect::<Result<Vec<_>, _>>();
        let chain = chain.unwrap_or_default();
        let first = chain.first().cloned();
        let first = first.ok_or_else(|| TlsError::NoCertificate(certificate.clone()))?;
        let text = read(key)?;
        if is_encrypted(&text) {
            return Err(TlsError::EncryptedKey(key.clone()));
        }
        let secret = PrivateKeyDer::from_pem_slice(&text);
        let secret = secret.map_err(|_| TlsError::NoKey(key.clone()))?;
        let config = ServerConfig::builder_with_provider(Arc::new(provider()))
            .with_safe_default_protocol_versions()
            .and_then(|builder| {
                builder
                    .with_no_client_auth()
                    .with_single_cert(chain, secret)
            });
        let mut config = config.map_err(|error| match error {
            rustls::Error::InconsistentKeys(_) => {
                TlsError::Mismatch(key.clone(), certificate.clone())
            }
            rustls::Error::InvalidCertificate(_) => TlsError::BadCertificate(certificate.clone()),
            _ => TlsError::BadKey(key.clone()),
        })?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Pair {
            config: Arc::new(config),
            certificate: first,
        })
    }
}

#[allow(
    deprecated,
    reason = "it lacks key exchange that withstands quantum computers, for which a recorded key \
              of an agent is worthless once it is renewed; what has it brings a large build in C \
              along"
)]
pub(crate) fn provider() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}

fn read(path: &Path) -> Result<Vec<u8>, TlsError> {
    let read = || {
        // Opening a pipe would wait for somebody to write into it.
        if !fs::metadata(path)?.is_file() {
            return Err(io::Error::other("it is no file"));
        }
        let mut bytes = Vec::new();
        File::open(path)?.take(MOST_FILE).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    read().map_err(|error| TlsError::Unreadable(path.to_owned(), error))
}

/// Whether a key needs a password, in the form of today or that of old `OpenSSL`.
fn is_encrypted(text: &[u8]) -> bool {
    let text = String::from_utf8_lossy(text);
    text.contains("BEGIN ENCRYPTED PRIVATE KEY") || text.contains("Proc-Type: 4,ENCRYPTED")
}
