use std::fmt::Write as _;
use std::io::{self, Read as _};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::plugins;
use soulkit_web::Address;
use soulmcp_core::files::options::{self, File, all};
use soulmcp_core::files::package::{Form, Package, look, sum_of};
use soulmcp_core::files::place::is_name;
use soulmcp_core::files::{Kind, Place, Rules};
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::toml::{Table, Value};

use super::super::files::change::{Change, Staged, change};
use super::super::files::{content, rules, wrong};
use super::super::tick::failed;
use super::super::undo::room::{Room, day, until};
use super::super::{Own, Reply};
use super::fetch::{allowed, fetch};
use super::{off, on_disk, word};

record! {
    /// Which plugin. Either `address` or `file`.
    pub struct Input {
        /// Where to fetch it from: the address of the file itself, with https, on a site the owner has
        /// allowed.
        address: Option<String>,
        /// A file that is on the server already, by its path: `uploads/Shop.jar`. It stays there.
        file: Option<String>,
    }
}

record! {
    /// What has happened, or would happen.
    pub struct Answer {
        /// The id or name of the plugin.
        id: String,
        /// Its version.
        version: String,
        /// What it is made for: `native` for Soulshale, `java` for Paper and Spigot, or `wasm`.
        kind: String,
        /// Where its file is.
        file: String,
        /// The version it takes the place of. That is kept for undo.run.
        replaces: Option<String>,
        /// What it uses or may do, by its own words.
        uses: Vec<String> = Vec::new(),
        /// Plugins it needs that are not there. Without them it will not run.
        missing: Vec<String> = Vec::new(),
        /// The SHA-256 of the file.
        sha256: String,
        /// Always true: it counts from the next restart of the server on. A new one for Paper or
        /// Spigot can be loaded before with plugins.load.
        needs_restart: bool,
        /// Until when undo.run can bring the old version back.
        kept_until: Option<String>,
        /// What was kept until now and goes for good, since its room is needed.
        gone_for_good: Vec<String> = Vec::new(),
        /// What else you should know.
        note: Option<String>,
        /// The number for undo.run.
        undo: Option<u64>,
    }
}

pub struct Install;

/// A file that was looked at, and where it is from.
#[derive(Clone, Debug)]
struct Looked {
    from: String,
    staged: Arc<Staged>,
    at: Instant,
}

/// How long a file counts that was fetched, and how long once a person has said yes to it.
const FRESH: [Duration; 2] = [Duration::from_secs(60), Duration::from_hours(6)];

/// The last file that was fetched. A person says yes much later than it was looked at, and gets what
/// was looked at then.
static FETCHED: Mutex<Option<Looked>> = Mutex::new(None);

/// What installing means.
struct Plan {
    staged: Arc<Staged>,
    package: Package,
    sha256: String,
    /// Where it is from, for a person: the site, or the file.
    from: String,
    /// The whole address, which the agent has written.
    address: Option<String>,
    to: Place,
    /// The file of the version before, and that version.
    old: Option<(Place, String)>,
    missing: Vec<String>,
    is_off: bool,
    room: Room,
}

/// The file with a name for it, and where it is from.
fn stage(call: &Call<'_>, rules: &Rules, input: &Input) -> Result<(Looked, String), Stop> {
    match (&input.address, &input.file) {
        (Some(address), None) => {
            let address =
                allowed(&call.settings().plugins.sites, address).map_err(Stop::Refused)?;
            let (from, name) = (address.to_string(), address.file_name().to_owned());
            let last = || FETCHED.lock().unwrap_or_else(PoisonError::into_inner);
            let fresh = FRESH[usize::from(call.is_confirmed)];
            let known = last().take_if(|last| last.from == from && last.at.elapsed() < fresh);
            let looked = if let Some(known) = known {
                known
            } else {
                let staged = Arc::new(fetch(call, &address)?);
                let at = Instant::now();
                Looked { from, staged, at }
            };
            *last() = Some(looked.clone());
            Ok((looked, name))
        }
        (None, Some(path)) => {
            let place = rules.there(path, true).map_err(wrong)?;
            rules.may_read(&place).map_err(wrong)?;
            let broken = |error: io::Error| Stop::Failed(format!("{}: {error}.", place.shown));
            if !place.is(Kind::File) {
                return Err(Stop::Refused(format!("{} is no file.", place.shown)));
            }
            let (file, _) = place.folder.file(&place.name).map_err(broken)?;
            let size = call.settings().plugins.size_mb;
            let most = size * 1_000_000;
            // What was looked at is what comes, whatever happens to the file meanwhile.
            let staged = Staged::new(|into| {
                if io::copy(&mut file.take(most + 1), into).map_err(broken)? > most {
                    return Err(Stop::Refused(format!(
                        "{} has more than {size} MB (plugins.size-mb in the settings of SoulMCP).",
                        place.shown
                    )));
                }
                Ok(())
            })?;
            let (from, name) = (place.shown.clone(), place.name.clone());
            let staged = Arc::new(staged);
            let at = Instant::now();
            Ok((Looked { from, staged, at }, name))
        }
        _ => Err(Stop::refused(
            "Give either address or file: a file that is on the server already.",
        )),
    }
}

fn plan(call: &Call<'_>, input: &Input) -> Result<Plan, Stop> {
    let rules = rules(call)?;
    let (Looked { from, staged, .. }, name) = stage(call, &rules, input)?;
    let no_plugin = |why: String| Stop::Refused(format!("Nothing has happened: {why}."));
    let form = Form::of(&name).ok_or_else(|| {
        no_plugin(format!(
            "{} is no plugin by its name, which ends in .soul, .jar or .wasm",
            hide::line(&name, 100)
        ))
    })?;
    let mut file = staged.open()?;
    let package = look(&mut file, form).map_err(|why| no_plugin(why.why()))?;
    if !package.runs_here() {
        return Err(no_plugin(format!(
            "{} has no library for this system, only for {}",
            package.id,
            package.systems.join(", ")
        )));
    }
    let sha256 = sum_of(&mut file).map_err(|why| no_plugin(why.why()))?;
    let pin = package.pin(&mut file).map_err(|why| no_plugin(why.why()))?;
    let server = rules.server.path().to_owned();
    let there = on_disk(&server);
    let find = |name: &str| rules.find(&format!("{}/{name}", form.folder()), false);
    let mut same = there.iter().filter(|other| {
        let id = other.package.as_ref().map(|package| &package.id);
        other.form == form && id == Ok(&package.id)
    });
    let old = match (same.next(), same.next()) {
        (Some(one), None) => {
            let version = one.package.as_ref().map(|package| package.version.clone());
            Some((find(&one.name).map_err(wrong)?, version.unwrap_or_default()))
        }
        (Some(one), Some(other)) => {
            return Err(no_plugin(format!(
                "{} is there twice, as {} and {}. files.delete deletes one of them",
                package.id, one.name, other.name
            )));
        }
        (None, _) => None,
    };
    let name = if is_name(&name) && name.is_ascii() && !name.starts_with('.') {
        name
    } else {
        format!("{}.{}", package.id, form.end())
    };
    let to = find(&name).map_err(wrong)?;
    rules.may_change(&to).map_err(wrong)?;
    let is_same = old.as_ref().is_some_and(|(old, _)| old.path() == to.path());
    if to.about.is_some() && !is_same {
        return Err(no_plugin(format!(
            "there is another plugin or file at {} already",
            to.shown
        )));
    }
    is_pinned(&rules, &package, &pin)?;
    let mut ids: Vec<String> = there
        .into_iter()
        .filter_map(|other| other.package.ok())
        .flat_map(|package| [package.id, package.name])
        .collect();
    // Some have no file in this folder, such as the layers of the server.
    ids.extend(plugins().map_err(failed)?.into_iter().map(|(id, _)| id));
    let mut missing = package.needs.clone();
    missing.retain(|need| !ids.contains(need));
    let is_off = off(&server, form).contains(&package.id);
    let bytes = |place: &Place| place.about.as_ref().map_or(0, |about| about.size);
    let room = match &old {
        Some((old, _)) => Room::new(call, &old.shown, bytes(old))?,
        None => Room::default(),
    };
    let (from, address) = match &input.address {
        Some(_) => {
            let site = Address::parse(&from).map(|address| address.host().to_owned());
            (site.unwrap_or_default(), Some(from))
        }
        None => (from, None),
    };
    Ok(Plan {
        staged,
        package,
        sha256,
        from,
        address,
        to,
        old,
        missing,
        is_off,
        room,
    })
}

/// Refuses a plugin the server would not load, or that would keep all others in Java from loading.
fn is_pinned(rules: &Rules, package: &Package, pin: &str) -> Result<(), Stop> {
    let place = rules
        .find(options::File::Soulshale.name(), true)
        .map_err(wrong)?;
    if place.about.is_none() {
        return Ok(());
    }
    let (text, _) = content(&place.folder, &place.name)?;
    let name = match package.form {
        Form::Native => "plugins.pins",
        Form::Java => "plugins.openbukkit.pins",
        Form::Wasm => return Ok(()),
    };
    let setting = all(File::Soulshale, &text)
        .into_iter()
        .find(|setting| setting.name == name && !setting.is_default);
    let pins = setting.and_then(|setting| {
        let mut table = format!("x = {}", setting.value).parse::<Table>().ok()?;
        match table.remove("x")? {
            Value::String(pins) if !pins.trim().is_empty() => Some(pins),
            _ => None,
        }
    });
    let is_it = |own: &str| match own.trim().split_once('=') {
        Some((id, hash)) => {
            hash.trim().eq_ignore_ascii_case(pin)
                && (package.form == Form::Java || id.trim() == package.id)
        }
        None => package.form == Form::Java && own.trim().eq_ignore_ascii_case(pin),
    };
    if pins.is_none_or(|pins| pins.split(',').any(is_it)) {
        return Ok(());
    }
    Err(Stop::Refused(format!(
        "Nothing has happened: this server loads only plugins whose hash is in {name} of \
         soulshale.toml. A person who trusts this file adds {}={pin} there first.",
        package.id
    )))
}

impl Plan {
    /// What a person reads. They agree to this very file.
    fn question(&self, call: &Call<'_>) -> Question {
        let package = &self.package;
        let version = hide::line(&package.version, 40);
        let mut text = format!(
            "Install the plugin {} from {}. A plugin is a program: it can do everything on this server. \
             It counts from the next restart on.",
            package.id, self.from
        );
        if let Some((old, _)) = &self.old {
            let _ = write!(
                text,
                " It takes the place of {}, which is kept until {}, and can be brought back until then.",
                old.shown,
                day(call)
            );
        }
        if !self.missing.is_empty() {
            text += " Other plugins it needs are missing.";
        }
        let old = self.old.as_ref();
        let old = old.map(|(_, version)| format!(", now {}", hide::line(version, 40)));
        let mut words = format!("version {version}{}", old.unwrap_or_default());
        if !package.uses.is_empty() {
            let _ = write!(words, "; uses {}", package.uses.join(", "));
        }
        if !self.missing.is_empty() {
            let _ = write!(words, "; needs {}", self.missing.join(", "));
        }
        let question = Question::from(text).with_words_of_plugin(&words);
        let question = question.with_words(self.address.as_deref().unwrap_or_default());
        self.room
            .ask(question.with_facts([format!("sha256 {}", self.sha256)]))
    }

    fn note(&self) -> Option<String> {
        let mut notes = Vec::new();
        if self.is_off {
            notes.push(
                "It is switched off on this server; plugins.enable or a person switches it on.",
            );
        }
        if !self.missing.is_empty() {
            notes.push("Install what is missing before the restart.");
        }
        (!notes.is_empty()).then(|| notes.join(" "))
    }
}

impl Own for Install {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Puts in a plugin or a new version of one: from an address on a site the owner has \
            allowed, or from a file that is on the server already. It is checked first, and counts from \
            the next restart on: server.restart. The version before is kept for undo.run. A person has \
            to agree.";
        Tool::danger("plugins.install", text)
            .title("Install a plugin")
            .preview()
            .undo()
            .long()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        Ok(Some(plan(call, input)?.question(call)))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(call, &input)?;
        call.still_fits(&plan.question(call))?;
        let note = plan.note();
        let Plan {
            staged,
            package,
            sha256,
            to,
            old,
            missing,
            room,
            ..
        } = plan;
        let (old, replaces) = old.unzip();
        let mut answer = Answer {
            version: hide::line(&package.version, 60),
            kind: word(package.form).to_owned(),
            file: to.shown.clone(),
            replaces: replaces.map(|version| hide::line(&version, 60)),
            uses: package.uses,
            missing,
            sha256,
            needs_restart: true,
            kept_until: old.is_some().then(|| until(call)),
            gone_for_good: room.names(),
            note,
            undo: None,
            id: package.id,
        };
        if call.is_preview {
            return Ok(answer.into());
        }
        let bytes = staged.open()?.metadata().map_or(0, |about| about.len());
        call.take_bytes(bytes)?;
        let about = match &answer.replaces {
            Some(old) => format!("The plugin {} {old} became {}.", answer.id, answer.version),
            None => format!("The plugin {} {} was installed.", answer.id, answer.version),
        };
        let gone = old.as_ref();
        let number = staged.comes(|coming| {
            change(
                call,
                Change {
                    about,
                    gone,
                    bytes: gone
                        .and_then(|old| old.about.as_ref())
                        .map_or(0, |about| about.size),
                    comes: Some((coming, to)),
                    named: &room.numbers(),
                },
            )
        })?;
        *FETCHED.lock().unwrap_or_else(PoisonError::into_inner) = None;
        answer.undo = Some(number);
        Ok(answer.into())
    }
}
