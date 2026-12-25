//! The settings of the server, as its two files have them: `soulshale.toml`, which explains each in the
//! lines above it, and `server.properties`.
//!
//! A setting that is not set stands there as a comment with its default (`#compute = 0`). So the file
//! is read as text, and only the one line is changed.

use std::collections::BTreeMap;

use toml::Value;

/// The settings that lock out plugins and commands. Agents change them only with the lock
/// `server-settings` lifted.
pub const GUARDED: [&str; 3] = [
    "commands.blocked",
    "plugins.pins",
    "plugins.openbukkit.pins",
];
/// Parts of names of settings that open another way to the console, or let somebody in who only says
/// who they are.
const DOORS: [&str; 10] = [
    "rcon",
    "control",
    "management",
    "admin.",
    "remote",
    "online-mode",
    "proxy.",
    "proxy-command",
    "permission-level",
    "backup.directory",
];
/// Lines of an explanation that are told.
const MOST_LINES: usize = 12;

/// One of the two files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    /// `soulshale.toml`
    Soulshale,
    /// `server.properties`
    Properties,
}

impl File {
    /// Both.
    pub const ALL: [Self; 2] = [Self::Soulshale, Self::Properties];

    /// Its name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Soulshale => super::rules::SETTINGS,
            Self::Properties => "server.properties",
        }
    }
}

/// A setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    /// Its name with its section: `plugins.openbukkit.pins`.
    pub name: String,
    /// What it is set to, as it stands there.
    pub value: String,
    /// Whether that is the default, since nobody has set it.
    pub is_default: bool,
    /// What the file says of it.
    pub about: String,
    /// The number of its line, from 0.
    line: usize,
}

fn is_key(name: &str) -> bool {
    let is_fine = |c: char| c.is_ascii_alphanumeric() || "-_.\"':".contains(c);
    !name.is_empty() && name.chars().all(is_fine)
}

/// All settings of a file.
pub fn all(file: File, text: &str) -> Vec<Setting> {
    let (mut found, mut about, mut section) = (Vec::new(), Vec::new(), String::new());
    let mut lines = text.lines().enumerate().peekable();
    while let Some((line, own)) = lines.next() {
        let own = own.trim_end();
        if file == File::Soulshale
            && let Some(name) = own.strip_prefix('[').and_then(|own| own.split(']').next())
        {
            section = format!("{}.", name.trim_matches('['));
            about.clear();
            continue;
        }
        let is_default = own.starts_with('#');
        let bare = own.strip_prefix('#').unwrap_or(own);
        let pair = bare.split_once('=').filter(|(name, _)| {
            // An explanation has a space behind the sign.
            is_key(name.trim())
                && !bare.starts_with(' ')
                && (!is_default || file == File::Soulshale)
        });
        if let Some((name, value)) = pair {
            let mut value = value.trim().to_owned();
            // A list over several lines.
            while file == File::Soulshale
                && value.starts_with('[')
                && format!("x = {value}").parse::<toml::Table>().is_err()
                && let Some((_, more)) =
                    lines.next_if(|(_, more)| !more.contains('=') && !more.is_empty())
            {
                value.push(' ');
                value.push_str(more.trim_start_matches('#').trim());
            }
            let lines = about.len().saturating_sub(MOST_LINES);
            let _ = about.drain(..lines);
            found.push(Setting {
                name: format!("{section}{}", name.trim()),
                value,
                is_default,
                about: about.join(" "),
                line,
            });
            about.clear();
        } else if is_default {
            about.push(bare.trim());
        } else {
            about.clear();
        }
    }
    found
}

/// Whether a setting is one that opens a way around what is kept from agents.
pub fn is_guarded(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    GUARDED.contains(&name.as_str()) || DOORS.iter().any(|door| name.contains(door))
}

/// Why a setting is not changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoChange {
    /// It is another kind of value: what it is, by the name TOML has for it.
    Kind(&'static str),
    /// It cannot be written there.
    Value,
    /// It has more than one line, or the file is odd. The file itself has to be changed.
    Odd,
}

/// The text with another value for a setting. A word needs no quotes.
pub fn set(file: File, text: &str, setting: &Setting, value: &str) -> Result<String, NoChange> {
    if value.contains(['\n', '\r']) {
        return Err(NoChange::Value);
    }
    let written = match file {
        File::Properties => value.replace('\\', "\\\\"),
        File::Soulshale => {
            let read = |text: &str| {
                let mut table = format!("x = {text}").parse::<toml::Table>().ok()?;
                table.remove("x").filter(|_| table.is_empty())
            };
            let old = read(&setting.value).ok_or(NoChange::Odd)?;
            let new = match (&old, read(value)) {
                (Value::String(_), Some(Value::String(new))) => Value::String(new),
                (Value::String(_), _) => Value::String(value.to_owned()),
                (Value::Float(_), Some(Value::Integer(_))) => {
                    read(&format!("{value}.0")).ok_or(NoChange::Value)?
                }
                (_, Some(new)) if new.type_str() == old.type_str() => new,
                _ => return Err(NoChange::Kind(old.type_str())),
            };
            new.to_string()
        }
    };
    let own = setting
        .name
        .rsplit_once('.')
        .filter(|_| file == File::Soulshale);
    let short = own.map_or(setting.name.as_str(), |(_, own)| own);
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let line = lines.get_mut(setting.line).ok_or(NoChange::Odd)?;
    let end = if line.ends_with('\r') { "\r" } else { "" };
    *line = match file {
        File::Soulshale => format!("{short} = {written}{end}"),
        File::Properties => format!("{short}={written}{end}"),
    };
    let new = lines.join("\n");
    // It has to be what was meant, and all there is still.
    let (before, after) = (all(file, text), all(file, &new));
    let is_fine = before.len() == after.len()
        && (file == File::Properties || new.parse::<toml::Table>().is_ok())
        && after
            .iter()
            .any(|other| other.name == setting.name && other.value == written);
    if is_fine { Ok(new) } else { Err(NoChange::Odd) }
}

/// The guarded settings that differ between two versions of a file, by their names. One that cannot be
/// read sets nothing.
pub fn guarded_changes(file: File, old: &str, new: &str) -> Vec<String> {
    let (old, new) = (guarded(file, old), guarded(file, new));
    let mut all: Vec<_> = old.keys().chain(new.keys()).cloned().collect();
    all.retain(|name| old.get(name) != new.get(name));
    all.sort_unstable();
    all.dedup();
    all
}

/// The guarded settings a file sets, as the server reads it and not as people do.
fn guarded(file: File, text: &str) -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    match file {
        File::Soulshale => {
            let table = text.parse::<toml::Table>().unwrap_or_default();
            flat(&Value::Table(table), String::new(), &mut all);
        }
        File::Properties => {
            for line in text.lines().map(str::trim_start) {
                let end = line.find(['=', ':']).unwrap_or(line.len());
                let (name, value) = line.split_at(end);
                // `\u0072con` is a way to write the name, too, and a name can go on in the next line.
                let name = if name.contains('\\') && !line.starts_with(['#', '!']) {
                    format!("rcon or the like, written as {}", name.trim())
                } else {
                    name.trim().to_owned()
                };
                all.insert(name, value.to_owned());
            }
        }
    }
    all.retain(|name, _| is_guarded(name));
    all
}

/// The settings below a value by their full names, without those that are empty.
fn flat(value: &Value, name: String, all: &mut BTreeMap<String, String>) {
    match value {
        Value::Table(table) => {
            for (own, value) in table {
                let name = if name.is_empty() {
                    own.clone()
                } else {
                    format!("{name}.{own}")
                };
                flat(value, name, all);
            }
        }
        Value::String(text) if text.is_empty() => {}
        Value::Array(list) if list.is_empty() => {}
        value => {
            all.insert(name, value.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "# Soulshale configuration.\nprofile = \"balanced\"\n\n[performance.threads]\n\
        # Worker threads. 0 = all.\n# Needs a restart.\n#compute = 0\n#nice = 1.5\n\n[commands]\n\
        # What nobody may run.\n#blocked = []\n\n[plugins]\npins = \"a=b\"\n";

    fn find(text: &str, name: &str) -> Setting {
        let mut all = all(File::Soulshale, text).into_iter();
        all.find(|setting| setting.name == name).unwrap()
    }

    #[test]
    fn settings_are_read_with_their_explanation() {
        let compute = find(TEXT, "performance.threads.compute");
        assert_eq!((compute.value.as_str(), compute.is_default), ("0", true));
        assert_eq!(compute.about, "Worker threads. 0 = all. Needs a restart.");
        assert_eq!(find(TEXT, "profile").value, "\"balanced\"");
        assert_eq!(all(File::Soulshale, TEXT).len(), 5);
        let properties = all(
            File::Properties,
            "#Minecraft\n#Fri=1\nmotd=A = b\nrcon.port=1\n",
        );
        let names: Vec<_> = properties
            .iter()
            .map(|one| (one.name.as_str(), one.value.as_str()))
            .collect();
        assert_eq!(names, [("motd", "A = b"), ("rcon.port", "1")]);
    }

    #[test]
    fn one_line_changes_and_the_kind_stays() {
        let change = |name: &str, value: &str| set(File::Soulshale, TEXT, &find(TEXT, name), value);
        let new = change("performance.threads.compute", "4").unwrap();
        assert_eq!(new, TEXT.replace("#compute = 0", "compute = 4"));
        assert_eq!(
            change("profile", "vanilla").unwrap(),
            TEXT.replace("balanced", "vanilla")
        );
        assert_eq!(
            change("performance.threads.nice", "2").unwrap(),
            TEXT.replace("#nice = 1.5", "nice = 2.0")
        );
        assert_eq!(
            change("performance.threads.compute", "many"),
            Err(NoChange::Kind("integer"))
        );
        assert_eq!(change("profile", "a\nb"), Err(NoChange::Value));
        assert!(change("profile", "a\"\n[x]").is_err());
        let setting = &all(File::Properties, "a=1\r\nb=2\r\n")[1];
        assert_eq!(
            set(File::Properties, "a=1\r\nb=2\r\n", setting, "3").unwrap(),
            "a=1\r\nb=3\r\n"
        );
    }

    #[test]
    fn guarded_settings_are_noticed_however_they_are_written() {
        assert_eq!(guarded_changes(File::Soulshale, TEXT, TEXT), [""; 0]);
        assert_eq!(
            guarded_changes(File::Soulshale, TEXT, &TEXT.replace("a=b", "")),
            ["plugins.pins"]
        );
        let other = format!(
            "commands = {{ blocked = ['op'] }}\nplugins.pins = 'a=b'\n{}",
            "x = 1"
        );
        assert_eq!(
            guarded_changes(File::Soulshale, TEXT, &other),
            ["commands.blocked"]
        );
        assert_eq!(
            guarded_changes(File::Soulshale, TEXT, "damaged = ["),
            ["plugins.pins"]
        );
        assert!(
            is_guarded("enable-rcon") && is_guarded("plugins.pins") && !is_guarded("view-distance")
        );
        assert!(is_guarded("online-mode") && is_guarded("proxy.trusted-proxies"));
        assert!(!is_guarded("prevent-proxy-connections"));
        let changes =
            |new: &str| guarded_changes(File::Properties, "motd=a\nenable-rcon=false", new);
        assert_eq!(changes("motd=b\nenable-rcon=false"), [""; 0]);
        assert_eq!(changes("motd=a\n enable-rcon : true"), ["enable-rcon"]);
        assert_eq!(
            changes("motd=a\nenable-rcon=false\n\\u0072con.port=1").len(),
            1
        );
    }
}
