//! What a plugin says of itself: a package of Soulshale (`.soul`), a jar for Paper and Spigot, or a
//! component of WebAssembly. Nothing of it runs here, and each length in it is checked.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};

use flate2::read::DeflateDecoder;
use sha2::{Digest as _, Sha256};

use crate::key::hex;

/// Files in a package.
const MOST_FILES: usize = 65_535;
/// Bytes of the list of its files.
const MOST_LIST: u32 = 32 << 20;
/// Bytes of a description.
const MOST_TEXT: u64 = 1 << 20;
/// Bytes of an unpacked library.
const MOST_LIBRARY: u64 = 1 << 30;

/// What a plugin is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Soulshale itself.
    Native,
    /// Its layer for Paper and Spigot.
    Java,
    /// Its layer for WebAssembly.
    Wasm,
}

impl Form {
    /// The form a file has by its name.
    pub fn of(name: &str) -> Option<Self> {
        let end = name.rsplit_once('.')?.1.to_ascii_lowercase();
        match end.as_str() {
            "soul" => Some(Self::Native),
            "jar" => Some(Self::Java),
            "wasm" => Some(Self::Wasm),
            _ => None,
        }
    }

    /// The end of the name of such a file.
    pub const fn end(self) -> &'static str {
        match self {
            Self::Native => "soul",
            Self::Java => "jar",
            Self::Wasm => "wasm",
        }
    }

    /// The folder it belongs in, below that of the server.
    pub const fn folder(self) -> &'static str {
        match self {
            Self::Native | Self::Java => "plugins",
            Self::Wasm => "plugins/wasm",
        }
    }
}

/// What a plugin says of itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    /// What it is made for.
    pub form: Form,
    /// Its id, or the name of one for Paper.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its version.
    pub version: String,
    /// Plugins that have to be there.
    pub needs: Vec<String>,
    /// What it uses or may do, by its own words.
    pub uses: Vec<String>,
    /// The systems it has a library for; empty if it runs on all.
    pub systems: Vec<String>,
    /// The file with its library for this system.
    library: Option<Inside>,
}

/// Why something is no plugin.
#[derive(Debug)]
pub enum NoPlugin {
    /// What is wrong with it.
    Wrong(String),
    /// The system.
    Failed(io::Error),
}

impl NoPlugin {
    /// Why, for the agent.
    pub fn why(self) -> String {
        match self {
            Self::Wrong(why) => why,
            Self::Failed(error) => error.to_string(),
        }
    }
}

impl From<io::Error> for NoPlugin {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidInput => {
                wrong("it ends too early")
            }
            io::ErrorKind::InvalidData => wrong("it is damaged"),
            _ => Self::Failed(error),
        }
    }
}

fn wrong(why: &str) -> NoPlugin {
    NoPlugin::Wrong(why.to_owned())
}

/// A file in a zip file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Inside {
    name: String,
    is_packed: bool,
    bytes: u32,
    at: u32,
}

fn number<const N: usize>(bytes: &[u8], at: usize) -> Option<u32> {
    let own = bytes.get(at..at + N)?;
    Some(
        own.iter()
            .rev()
            .fold(0, |all, byte| all << 8 | u32::from(*byte)),
    )
}

/// The files of a zip file.
fn files(file: &mut File) -> Result<Vec<Inside>, NoPlugin> {
    const END: usize = 22;
    let length = file.seek(SeekFrom::End(0))?;
    let tail = length.min(END as u64 + 65_535);
    file.seek(SeekFrom::End(-i64::try_from(tail).unwrap_or(i64::MAX)))?;
    let mut end = Vec::new();
    file.take(tail).read_to_end(&mut end)?;
    let at = end.windows(4).rposition(|sign| sign == b"PK\x05\x06");
    // Something behind it could be a second list, which others would read instead of this one.
    let is_last = |end: &&[u8]| {
        let comment = number::<2>(end, 20).map(|length| length as usize);
        comment.is_some_and(|length| end.len() == END + length)
    };
    let end = at.and_then(|at| end.get(at..)).filter(is_last);
    let end = end.ok_or_else(|| wrong("it is no package"))?;
    let fields = || {
        Some((
            number::<2>(end, 10)?,
            number::<4>(end, 12)?,
            number::<4>(end, 16)?,
        ))
    };
    let (count, size, start) = fields().ok_or_else(|| wrong("it is no package"))?;
    if size > MOST_LIST || count as usize >= MOST_FILES || start == u32::MAX {
        return Err(wrong("it has too many files"));
    }
    file.seek(SeekFrom::Start(start.into()))?;
    let mut list = Vec::new();
    file.take(size.into()).read_to_end(&mut list)?;
    let (mut files, mut rest) = (Vec::new(), list.as_slice());
    while rest.starts_with(b"PK\x01\x02") {
        let entry = || {
            let name = number::<2>(rest, 28)? as usize;
            let more = (number::<2>(rest, 30)? + number::<2>(rest, 32)?) as usize;
            let packing = number::<2>(rest, 10)?;
            let is_locked = number::<2>(rest, 8)? & 1 == 1;
            let inside = Inside {
                name: String::from_utf8_lossy(rest.get(46..46 + name)?).into_owned(),
                is_packed: packing == 8,
                bytes: number::<4>(rest, 20)?,
                at: number::<4>(rest, 42)?,
            };
            let is_known = !is_locked && (packing == 0 || packing == 8);
            Some((inside, is_known, rest.get(46 + name + more..)?))
        };
        let (inside, is_known, next) =
            entry().ok_or_else(|| wrong("the list of its files is damaged"))?;
        if is_known {
            files.push(inside);
        }
        rest = next;
    }
    Ok(files)
}

/// The file with this name. With two of them the server could read the other one.
fn only<'a>(files: &'a [Inside], name: &str) -> Result<Option<&'a Inside>, NoPlugin> {
    let mut all = files.iter().filter(|inside| inside.name == name);
    match (all.next(), all.next()) {
        (_, Some(_)) => Err(NoPlugin::Wrong(format!("it has {name} in it twice"))),
        (own, None) => Ok(own),
    }
}

/// What is in a file of a zip file, up to `most` bytes.
fn unpacked<'a>(
    file: &'a mut File,
    inside: &Inside,
    most: u64,
) -> Result<Box<dyn Read + 'a>, NoPlugin> {
    file.seek(SeekFrom::Start(inside.at.into()))?;
    let mut head = [0; 30];
    file.read_exact(&mut head)?;
    let more = number::<2>(&head, 26).zip(number::<2>(&head, 28));
    let (name, extra) = more
        .filter(|_| head.starts_with(b"PK\x03\x04"))
        .ok_or_else(|| wrong("it is damaged"))?;
    file.seek(SeekFrom::Current(i64::from(name + extra)))?;
    let own = BufReader::new(file.take(inside.bytes.into()));
    Ok(if inside.is_packed {
        Box::new(DeflateDecoder::new(own).take(most))
    } else {
        Box::new(own.take(most))
    })
}

fn text(file: &mut File, inside: &Inside) -> Result<String, NoPlugin> {
    let mut text = String::new();
    unpacked(file, inside, MOST_TEXT)?.read_to_string(&mut text)?;
    Ok(text)
}

/// Whether a name can be that of a plugin and of a file.
fn is_id(id: &str) -> bool {
    let is_fine = |c: char| c.is_ascii_alphanumeric() || "-_. ".contains(c);
    (1..=64).contains(&id.len())
        && id.chars().all(is_fine)
        && !id.starts_with(['.', ' ', '-'])
        && !id.ends_with(['.', ' '])
}

/// What a description in TOML says.
fn from_toml(text: &str, form: Form, uses: &str) -> Result<Package, NoPlugin> {
    let table: toml::Table = text.parse().map_err(|error: toml::de::Error| {
        NoPlugin::Wrong(format!("its description is damaged: {}", error.message()))
    })?;
    let own = |name: &str| {
        table
            .get(name)
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let list = |name: &str| {
        let all = table
            .get(name)
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten();
        all.filter_map(|one| one.as_str().map(str::to_owned))
            .collect()
    };
    let (id, name) = (own("id"), own("name"));
    Ok(Package {
        form,
        name: if name.is_empty() { id.clone() } else { name },
        id,
        version: own("version"),
        needs: list("depends"),
        uses: list(uses),
        systems: Vec::new(),
        library: None,
    })
}

/// What the description of a plugin for Paper says. Only its simple fields are of interest, so no
/// reader of all of YAML is needed.
fn from_yaml(text: &str) -> Package {
    let plain = |text: &str| {
        let text = text.trim();
        let quoted = ['"', '\''].iter().find_map(|quote| {
            let inside = text.strip_prefix(*quote)?;
            inside.split_once(*quote).map(|(own, _)| own)
        });
        quoted
            .unwrap_or_else(|| text.split(" #").next().unwrap_or_default().trim())
            .to_owned()
    };
    let own = |wanted: &str| {
        let mut lines = text.lines().filter_map(|line| line.split_once(':'));
        // Of two the last one counts for the server.
        let found = lines.rfind(|(name, _)| *name == wanted);
        found.map(|(_, value)| plain(value)).unwrap_or_default()
    };
    let mut needs = Vec::new();
    let mut lines = text.lines().skip_while(|line| !line.starts_with("depend:"));
    if let Some((_, first)) = lines.next().and_then(|line| line.split_once(':')) {
        let first = first.trim().trim_matches(['[', ']']);
        needs.extend(first.split(',').map(plain).filter(|name| !name.is_empty()));
        let more = lines.map_while(|line| line.trim_start().strip_prefix("- "));
        needs.extend(more.map(plain));
    }
    let name = own("name");
    Package {
        form: Form::Java,
        id: name.clone(),
        name,
        version: own("version"),
        needs,
        uses: Vec::new(),
        systems: Vec::new(),
        library: None,
    }
}

/// The description in a component of WebAssembly: a section of its own.
fn from_wasm(file: &mut File) -> Result<Package, NoPlugin> {
    const NAME: &[u8] = b"soulshale:manifest";
    fn length(from: &mut impl Read) -> io::Result<(u32, u32)> {
        let (mut all, mut bytes) = (0, 0);
        loop {
            let mut byte = [0];
            from.read_exact(&mut byte)?;
            all |= u32::from(byte[0] & 0x7f) << (7 * bytes);
            bytes += 1;
            if byte[0] < 0x80 {
                return Ok((all, bytes));
            }
            if bytes == 5 {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
    }
    file.seek(SeekFrom::Start(0))?;
    let mut from = BufReader::new(file);
    let mut head = [0; 8];
    from.read_exact(&mut head)?;
    if !head.starts_with(b"\0asm") {
        return Err(wrong("it is no WebAssembly"));
    }
    loop {
        let mut kind = [0];
        if from.read(&mut kind)? == 0 {
            return Err(wrong(
                "it is no plugin for Soulshale: a description is missing in it",
            ));
        }
        let (size, _) = length(&mut from)?;
        let mut left = i64::from(size);
        if kind[0] == 0 {
            let (name, bytes) = length(&mut from)?;
            left -= i64::from(bytes);
            if name as usize == NAME.len() && left >= i64::from(name) {
                let mut own = [0; NAME.len()];
                from.read_exact(&mut own)?;
                left -= i64::from(name);
                if own == NAME {
                    let mut text = String::new();
                    let bytes = u64::try_from(left).unwrap_or_default().min(MOST_TEXT);
                    from.take(bytes).read_to_string(&mut text)?;
                    return from_toml(&text, Form::Wasm, "permissions");
                }
            }
        }
        from.seek_relative(left)?;
    }
}

/// Whether a system, as compilers call it, is this one.
fn is_here(system: &str) -> bool {
    let os = match std::env::consts::OS {
        "macos" => "apple-darwin",
        os => os,
    };
    system.starts_with(std::env::consts::ARCH) && system.contains(os)
}

/// Reads what a plugin says of itself.
pub fn look(file: &mut File, form: Form) -> Result<Package, NoPlugin> {
    let package = match form {
        Form::Wasm => from_wasm(file)?,
        Form::Java => {
            let files = files(file)?;
            let own = only(&files, "paper-plugin.yml")?.or(only(&files, "plugin.yml")?);
            let own = own.ok_or_else(|| {
                wrong("it is no plugin for Paper or Spigot: plugin.yml is missing in it")
            })?;
            from_yaml(&text(file, own)?)
        }
        Form::Native => {
            let files = files(file)?;
            let own = only(&files, "plugin.toml")?;
            let own = own.ok_or_else(|| {
                wrong("it is no plugin for Soulshale: plugin.toml is missing in it")
            })?;
            let mut package = from_toml(&text(file, own)?, form, "uses")?;
            let system = |inside: &Inside| {
                Some(
                    inside
                        .name
                        .strip_prefix("native/")?
                        .split_once('/')?
                        .0
                        .to_owned(),
                )
            };
            package.systems = files.iter().filter_map(system).collect();
            package.systems.sort();
            package.systems.dedup();
            let mut all = files.into_iter();
            package.library =
                all.find(|inside| system(inside).is_some_and(|system| is_here(&system)));
            package
        }
    };
    if !is_id(&package.id) {
        return Err(wrong("its id is missing, or is none"));
    }
    Ok(package)
}

impl Package {
    /// Whether it runs on this system.
    pub fn runs_here(&self) -> bool {
        self.form != Form::Native || self.library.is_some()
    }

    /// The SHA-256 of what the pins of the server speak of: the library of a package of Soulshale,
    /// a jar as a whole.
    pub fn pin(&self, file: &mut File) -> Result<String, NoPlugin> {
        match &self.library {
            Some(library) => sum(&mut unpacked(file, library, MOST_LIBRARY)?),
            None => sum_of(file),
        }
    }
}

fn sum(from: &mut dyn Read) -> Result<String, NoPlugin> {
    let (mut sum, mut piece) = (Sha256::new(), vec![0; 64 << 10]);
    loop {
        match from.read(&mut piece)? {
            0 => return Ok(hex(&sum.finalize())),
            read => sum.update(piece.get(..read).unwrap_or_default()),
        }
    }
}

/// The SHA-256 of a file.
pub fn sum_of(file: &mut File) -> Result<String, NoPlugin> {
    file.seek(SeekFrom::Start(0))?;
    sum(file)
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use flate2::Compression;
    use flate2::write::DeflateEncoder;
    use soulkit::testing::folder;

    use super::*;

    fn le(number: usize, bytes: usize) -> Vec<u8> {
        let mut all = number.to_le_bytes().to_vec();
        all.resize(bytes, 0);
        all
    }

    /// A zip file with these files, each packed.
    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut all, mut list) = (Vec::new(), Vec::new());
        for (name, content) in files {
            let mut packer = DeflateEncoder::new(Vec::new(), Compression::fast());
            packer.write_all(content).unwrap();
            let packed = packer.finish().unwrap();
            let at = all.len();
            let sizes = [
                le(packed.len(), 4),
                le(content.len(), 4),
                le(name.len(), 2),
                le(0, 2),
            ]
            .concat();
            let common = [le(20, 2), le(0, 2), le(8, 2), le(0, 8), sizes].concat();
            all.extend(
                [
                    b"PK\x03\x04".to_vec(),
                    common.clone(),
                    name.as_bytes().to_vec(),
                    packed,
                ]
                .concat(),
            );
            let more = [le(0, 10), le(at, 4)].concat();
            list.extend(
                [
                    b"PK\x01\x02".to_vec(),
                    le(20, 2),
                    common,
                    more,
                    name.as_bytes().to_vec(),
                ]
                .concat(),
            );
        }
        let end = [
            le(0, 4),
            le(files.len(), 2),
            le(files.len(), 2),
            le(list.len(), 4),
            le(all.len(), 4),
            le(0, 2),
        ];
        [all, list, b"PK\x05\x06".to_vec(), end.concat()].concat()
    }

    fn read(bytes: &[u8], form: Form) -> Result<Package, NoPlugin> {
        // Tests run side by side, and each has a name of its own.
        let test = std::thread::current()
            .name()
            .unwrap_or_default()
            .replace("::", "-");
        let path = folder(&format!("package-{test}")).join("file");
        std::fs::write(&path, bytes).unwrap();
        look(&mut File::open(path).unwrap(), form)
    }

    #[test]
    fn plugins_tell_who_they_are() {
        let here = format!(
            "native/{}-unknown-{}-gnu/libshop.so",
            std::env::consts::ARCH,
            std::env::consts::OS
        );
        let about =
            b"id = 'shop'\nname = 'Shop'\nversion = '1.2'\ndepends = ['bank']\nuses = ['files']\n";
        let soul = zip(&[("plugin.toml", about), (&here, b"code")]);
        let package = read(&soul, Form::Native).unwrap();
        let of = |package: &Package| {
            (
                package.id.clone(),
                package.version.clone(),
                package.needs.clone(),
            )
        };
        assert_eq!(
            of(&package),
            ("shop".into(), "1.2".into(), vec!["bank".to_owned()])
        );
        assert_eq!(package.uses, ["files"]);
        #[cfg(target_os = "linux")]
        assert!(package.runs_here());
        let other = zip(&[
            ("plugin.toml", about),
            ("native/other-system/libshop.so", b"code"),
        ]);
        assert!(!read(&other, Form::Native).unwrap().runs_here());

        let about = b"name: \"Shop\"\nversion: 1.2 # new\nmain: a.B\ndepend: [Vault, 'Bank']\n";
        let package = read(&zip(&[("plugin.yml", about)]), Form::Java).unwrap();
        assert_eq!(
            of(&package),
            (
                "Shop".into(),
                "1.2".into(),
                vec!["Vault".to_owned(), "Bank".into()]
            )
        );

        let about = b"id = 'shop'\nversion = '1.2'\npermissions = ['world']";
        let name = b"soulshale:manifest";
        let own = [&[u8::try_from(name.len()).unwrap()][..], name, about].concat();
        let sections = [
            &[1, 2, 9, 9, 0][..],
            &[u8::try_from(own.len()).unwrap()],
            &own,
        ]
        .concat();
        let package = read(
            &[b"\0asm\x0d\0\x01\0", sections.as_slice()].concat(),
            Form::Wasm,
        )
        .unwrap();
        assert_eq!(
            (package.id.as_str(), package.uses),
            ("shop", vec!["world".to_owned()])
        );
    }

    #[test]
    fn what_is_no_plugin_is_refused_and_never_a_crash() {
        assert!(read(b"", Form::Native).is_err() && read(b"hello", Form::Java).is_err());
        assert!(read(&zip(&[("a", b"b")]), Form::Java).is_err());
        let bad = zip(&[("plugin.toml", b"id = '../../evil'\nversion = '1'")]);
        assert!(matches!(read(&bad, Form::Native), Err(NoPlugin::Wrong(_))));
        let good = zip(&[("plugin.toml", b"id = 'shop'\nversion = '1'")]);
        let about = |id: &str| format!("id = '{id}'\nversion = '1'").into_bytes();
        let twice = [
            ("plugin.toml", about("shop")),
            ("plugin.toml", about("evil")),
        ];
        let twice = twice
            .each_ref()
            .map(|(name, text)| (*name, text.as_slice()));
        assert!(matches!(
            read(&zip(&twice), Form::Native),
            Err(NoPlugin::Wrong(_))
        ));
        let more = [good.as_slice(), b"more"].concat();
        assert!(matches!(read(&more, Form::Native), Err(NoPlugin::Wrong(_))));
        for at in 0..good.len() {
            let mut broken = good.clone();
            broken[at] ^= 0xff;
            let _ = read(&broken, Form::Native);
            let _ = read(&good[..at], Form::Native);
            let _ = read(&broken, Form::Wasm);
        }
    }
}
