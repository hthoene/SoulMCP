use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::Value as Json;
use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::worlds::distance_limits;
use soulkit_server::sdk::{Text, World, raw, server};
use soulmcp_core::gate::Call;
use soulmcp_core::hide::{is_invisible, line};
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::places::{find, seen};
use super::super::players::online;
use super::super::strangers::letters;
use super::super::tick::failed;
use super::super::undo::again;
use super::super::{Own, Reply};

/// Letters of the message of the day; the list of servers shows two lines.
const MOST_LETTERS: usize = 1000;
/// Bytes of one as JSON, enough for two lines with a colour for each letter. The server sends it to
/// everybody who asks for its state, without a login.
const MOST_BYTES: usize = 6000;
/// Letters of one in an answer.
const MOST_SHOWN: usize = 200;
/// Players a server may be opened for. More is a slip of the finger.
const MOST_PLAYERS: u32 = 100_000;
/// Blocks around the spawn.
const MOST_BLOCKS: u32 = 10_000;
const MOST_SECONDS: u32 = 1_000_000;
const MESSAGE: &str = "message";

record! {
    /// What to change. What is missing stays as it is.
    pub struct Input {
        /// The message of the day, which players read in their list of servers: up to two lines,
        /// `&a` and the like for colours, or a text component as JSON of 6,000 bytes at most.
        message: Option<String>,
        /// How many players may be in the game.
        most_players: Option<u32>,
        /// How far players see in chunks, 2 to 32, in all worlds.
        view_distance: Option<u32>,
        /// The same for single worlds: `{"world_nether": 6}`.
        view_distances: BTreeMap<String, u32> = BTreeMap::new(),
        /// Blocks around the spawn that only operators may change; 0 for none.
        spawn_protection: Option<u32>,
        /// Seconds without players until the server pauses; 0 for never.
        pause_when_empty_seconds: Option<u32>,
    }
}

record! {
    /// A setting that was changed.
    pub struct Changed {
        /// Which one, and of which world.
        what: String,
        /// How it was.
        before: String,
        /// How it is.
        now: String,
    }
}

record! {
    /// What was changed.
    pub struct Answer {
        /// What is different now. What was so already is not in it.
        changed: Vec<Changed>,
        /// The number with which undo.run puts the old values back.
        undo: Option<u64>,
        /// How long it stays, and what has to happen so that it stays longer.
        lasts: String,
    }
}

pub struct Set;

/// The message of the day as text for people, if it is no more than that, or else as JSON.
fn words(json: &str) -> String {
    let plain = match serde_json::from_str::<Json>(json) {
        Ok(Json::String(text)) => Some(text),
        Ok(Json::Object(mut fields)) if fields.len() == 1 => {
            let text = fields.remove("text");
            text.and_then(|text| text.as_str().map(str::to_owned))
        }
        _ => None,
    };
    plain.unwrap_or_else(|| json.to_owned())
}

fn is_json(text: &str) -> bool {
    text.starts_with(['{', '['])
}

/// Whether a part of a text would be put together from others: a few of them in each other become
/// endless.
fn has_blanks(part: &Json) -> bool {
    match part {
        Json::Object(fields) => fields.contains_key("with") || fields.values().any(has_blanks),
        Json::Array(parts) => parts.iter().any(has_blanks),
        _ => false,
    }
}

/// The message of the day an agent has given.
fn message(text: &str) -> Result<Text, Stop> {
    let is_shown = |c: &char| *c == '\n' || !is_invisible(*c);
    let too_long = |text: &str| text.chars().count() > MOST_LETTERS || text.lines().count() > 2;
    let why = format!("message may have two lines and {MOST_LETTERS} letters.");
    if is_json(text) {
        if text.len() > MOST_BYTES {
            let why = format!("message may have {MOST_BYTES} bytes as JSON.");
            return Err(Stop::Refused(why));
        }
        let json = serde_json::from_str::<Json>(text);
        let json = json.map_err(|_| Stop::refused("message begins like JSON and is none."))?;
        let letters = letters(text);
        if has_blanks(&json) || !letters.chars().all(|c| is_shown(&c)) {
            let why = "message may have no with in it, and no letters that nobody can see.";
            return Err(Stop::refused(why));
        }
        return if too_long(&letters) {
            Err(Stop::Refused(why))
        } else {
            Ok(Text::json(text))
        };
    }
    if too_long(text) {
        return Err(Stop::Refused(why));
    }
    let text: String = text.chars().filter(is_shown).collect();
    Ok(Text::legacy(&text.replace('§', "&")))
}

fn number(value: u32, most: u32, name: &str) -> Result<i32, Stop> {
    let fits = i32::try_from(value).ok().filter(|_| value <= most);
    fits.ok_or_else(|| Stop::Refused(format!("{name} may be {most} at most.")))
}

/// A new message of the day.
struct Message {
    before: Text,
    now: Text,
    /// As it was given.
    given: String,
}

/// A new view distance of a world.
struct View {
    world: World,
    name: String,
    before: i32,
    now: i32,
    /// Whether it is for this world alone.
    is_own: bool,
}

/// What is to be done, each with its old value.
#[derive(Default)]
struct Plan {
    message: Option<Message>,
    players: Option<(u32, i32)>,
    views: Vec<View>,
    protection: Option<(i32, i32)>,
    pause: Option<(i32, i32)>,
}

impl Plan {
    /// Checks all of it and leaves out what is so already.
    fn new(call: &Call<'_>, input: &Input) -> Result<Self, Stop> {
        let mut plan = Self::default();
        if let Some(text) = &input.message {
            let before = server::motd().map_err(failed)?;
            let now = if call.is_ours && is_json(text) {
                // As the server had it, whatever that was.
                Text::json(text)
            } else {
                message(text)?
            };
            let is_new = words(before.as_str()) != words(now.as_str());
            plan.message = is_new.then(|| Message {
                before,
                now,
                given: text.clone(),
            });
        }
        if let Some(most) = input.most_players {
            let now = number(most, MOST_PLAYERS, "most-players")?;
            let before = server::stats().map_err(failed)?.max_players;
            plan.players = (before != most).then_some((before, now));
        }
        let mut views: Vec<_> = match input.view_distance {
            Some(all) => {
                let worlds = seen(call).into_iter();
                worlds.map(|own| (own, all, false)).collect()
            }
            None => Vec::new(),
        };
        for (name, view) in &input.view_distances {
            let own = find(call, Some(name))?;
            views.retain(|((_, known), _, _)| *known != own.1);
            views.push((own, *view, true));
        }
        for ((world, name), view, is_own) in views {
            let limits = distance_limits::MIN..=distance_limits::MAX;
            let now = i32::try_from(view).ok().filter(|now| limits.contains(now));
            let now = now.ok_or_else(|| {
                Stop::Refused(format!(
                    "A view distance is from {} to {} chunks.",
                    limits.start(),
                    limits.end()
                ))
            })?;
            let before = raw::worlds::view_distance(world.0).map_err(failed)?;
            if before != now {
                plan.views.push(View {
                    world,
                    name,
                    before,
                    now,
                    is_own,
                });
            }
        }
        if let Some(blocks) = input.spawn_protection {
            let now = number(blocks, MOST_BLOCKS, "spawn-protection")?;
            let before = raw::server::spawn_protection().map_err(failed)?;
            plan.protection = Some((before, now)).filter(|(before, now)| before != now);
        }
        if let Some(seconds) = input.pause_when_empty_seconds {
            let now = number(seconds, MOST_SECONDS, "pause-when-empty-seconds")?;
            // Below 0 is never, like 0.
            let before = raw::server::pause_when_empty().map_err(failed)?.max(0);
            plan.pause = Some((before, now)).filter(|(before, now)| before != now);
        }
        Ok(plan)
    }

    /// All of it for people and the agent.
    fn changes(&self) -> Vec<Changed> {
        let changed = |what: &str, before: String, now: String| Changed {
            what: what.to_owned(),
            before,
            now,
        };
        let mut all = Vec::new();
        if let Some(message) = &self.message {
            let before = line(&words(message.before.as_str()), MOST_SHOWN);
            all.push(changed(MESSAGE, before, line(&message.given, MOST_SHOWN)));
        }
        if let Some((before, now)) = self.players {
            all.push(changed("most-players", before.to_string(), now.to_string()));
        }
        for view in &self.views {
            let what = format!("view-distance of {}", view.name);
            let before = view.before.to_string();
            all.push(changed(&what, before, view.now.to_string()));
        }
        if let Some((before, now)) = self.protection {
            all.push(changed(
                "spawn-protection",
                before.to_string(),
                now.to_string(),
            ));
        }
        if let Some((before, now)) = self.pause {
            all.push(changed(
                "pause-when-empty-seconds",
                before.to_string(),
                now.to_string(),
            ));
        }
        all
    }

    /// The call that puts everything back.
    fn back(&self) -> Option<Input> {
        let views = self.views.iter();
        let views =
            views.filter_map(|view| Some((view.name.clone(), u32::try_from(view.before).ok()?)));
        let input = Input {
            message: self
                .message
                .as_ref()
                .map(|message| message.before.as_str().to_owned()),
            most_players: self.players.map(|(before, _)| before),
            view_distance: None,
            view_distances: views.collect(),
            spawn_protection: self
                .protection
                .and_then(|(before, _)| u32::try_from(before).ok()),
            pause_when_empty_seconds: self
                .pause
                .and_then(|(before, _)| u32::try_from(before).ok()),
        };
        let is_empty = input.message.is_none()
            && input.most_players.is_none()
            && input.view_distances.is_empty()
            && input.spawn_protection.is_none()
            && input.pause_when_empty_seconds.is_none();
        (!is_empty).then_some(input)
    }

    fn carry_out(&self) -> soulkit_server::sdk::Result<()> {
        if let Some(message) = &self.message {
            server::set_motd(&message.now)?;
        }
        if let Some((_, now)) = self.players {
            raw::server::set_max_players(now)?;
        }
        for view in &self.views {
            raw::worlds::set_view_distance(view.world.0, view.now)?;
        }
        if let Some((_, now)) = self.protection {
            raw::server::set_spawn_protection(now)?;
        }
        if let Some((_, now)) = self.pause {
            raw::server::set_pause_when_empty(now)?;
        }
        Ok(())
    }

    /// What somebody has to write into which file so that it outlives the next start.
    fn lasts(&self) -> String {
        let (mut lines, mut others) = (Vec::new(), Vec::new());
        if let Some(message) = &self.message {
            lines.push(format!("motd={}", in_file(&message.given)));
        }
        if let Some((_, now)) = self.players {
            lines.push(format!("max-players={now}"));
        }
        if let Some(view) = self.views.iter().find(|view| !view.is_own) {
            lines.push(format!("view-distance={}", view.now));
        }
        for view in self.views.iter().filter(|view| view.is_own) {
            let id = view.world.dimension().unwrap_or_default();
            others.push(format!(
                "view-distance = {} below [worlds.\"{id}\".performance.distances]",
                view.now
            ));
        }
        if let Some((_, now)) = self.protection {
            lines.push(format!("spawn-protection={now}"));
        }
        if let Some((_, now)) = self.pause {
            lines.push(format!("pause-when-empty-seconds={now}"));
        }
        let files = [("server.properties", lines), ("soulshale.toml", others)];
        let files = files.iter().filter(|(_, lines)| !lines.is_empty());
        let files: Vec<_> = files
            .map(|(file, lines)| format!("into {file}: {}", lines.join("; ")))
            .collect();
        if files.is_empty() {
            return "Nothing was changed: it was so already.".to_owned();
        }
        format!(
            "Until the server restarts. To keep it, a person has to write {}",
            files.join(", and ")
        )
    }
}

/// The changes in our own words, so without the message.
fn in_words(changes: &[Changed]) -> String {
    let changes = changes
        .iter()
        .map(|Changed { what, before, now }| match what.as_str() {
            MESSAGE => "the message of the day".to_owned(),
            what => format!("{what} from {before} to {now}"),
        });
    changes.collect::<Vec<_>>().join(", ")
}

/// Whether a lower limit of players, from the first to the second, closes the server for everybody who
/// is not `there` yet, like a whitelist.
fn shuts_out((before, now): (u32, i32), there: usize) -> bool {
    let now = usize::try_from(now).unwrap_or_default();
    now < before as usize && now <= there
}

/// A message of the day as `server.properties` has it, which knows no JSON.
fn in_file(given: &str) -> String {
    if is_json(given) {
        return "… (without JSON, with § for colours)".to_owned();
    }
    let mut out = String::with_capacity(given.len());
    let mut letters = given.chars().peekable();
    while let Some(c) = letters.next() {
        let is_code = |next: &char| "0123456789abcdefklmnorABCDEFKLMNOR".contains(*next);
        match c {
            '&' if letters.peek().is_some_and(is_code) => out.push('§'),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

impl Own for Set {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Changes settings of the server: message of the day, player limit, view distance, \
            protected spawn, when it pauses while empty. It counts at once and until the next \
            restart. A shorter view distance takes work off a slow server. A person has to agree if \
            nobody else could join.";
        Tool::change("server.set", text)
            .title("Change the server")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let is_empty = input.message.is_none()
            && input.most_players.is_none()
            && input.view_distance.is_none()
            && input.view_distances.is_empty()
            && input.spawn_protection.is_none()
            && input.pause_when_empty_seconds.is_none();
        if is_empty {
            return Err(Stop::refused("Say what to change."));
        }
        let plan = Plan::new(call, input)?;
        let changes = plan.changes();
        if changes.is_empty() {
            return Ok(Some("Change nothing: the server is so already.".into()));
        }
        let mut text = format!("Change until the next restart: {}.", in_words(&changes));
        let mut facts = Vec::new();
        if let Some(change) = plan.players {
            let there = online()?.len();
            if shuts_out(change, there) {
                let _ = write!(
                    text,
                    " Nobody else can join then: {there} players are in the game."
                );
                facts.push("nobody can join".to_owned());
            }
        }
        let asks = !facts.is_empty();
        let words = plan.message.map(|message| message.given);
        let question = Question::from(text)
            .with_words(&words.unwrap_or_default())
            .with_facts(facts);
        if asks {
            return Err(Stop::Ask(question));
        }
        Ok(Some(question))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = Plan::new(call, &input)?;
        let changed = plan.changes();
        let kept = match plan.back() {
            Some(back) => Some(call.can_undo(New {
                about: format!("Changed the server: {}", in_words(&changed)),
                how: again("server.set", back),
                kept_bytes: None,
            })?),
            None => None,
        };
        let done = plan.carry_out();
        // Some of it may have happened even if a later part has not.
        let undo = kept.map(soulmcp_core::gate::Kept::has_happened);
        done.map_err(failed)?;
        let answer = Answer {
            changed,
            undo,
            lasts: plan.lasts(),
        };
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_has_a_limit_in_each_form() {
        // Text of the server's own form cannot be made without one.
        let json = |text: &str| serde_json::json!({ "text": text }).to_string();
        for wrong in [
            "x".repeat(1001),
            "a\nb\nc".to_owned(),
            json(&"x".repeat(1001)),
            json("a\nb\nc"),
            json("a\u{200b}b"),
            format!("{{\"text\":\"\",\"color\":\"{}\"}}", "x".repeat(6000)),
            r#"["",{"translate":"%1$s%1$s","with":["x"]}]"#.to_owned(),
            "{".to_owned(),
        ] {
            assert!(message(&wrong).is_err(), "{wrong}");
        }
        let colored = |letter| format!(r##"{{"text":"{letter}","color":"#ff0000"}}"##);
        let rich = vec![colored('x'); 118].join(",");
        assert!(message(&format!("[{rich}]")).is_ok());
    }

    #[test]
    fn a_limit_that_shuts_out_everybody_else_needs_a_person() {
        assert!(shuts_out((20, 0), 0) && shuts_out((20, 3), 5) && shuts_out((20, 5), 5));
        assert!(!shuts_out((20, 6), 5) && !shuts_out((0, 20), 5) && !shuts_out((3, 4), 5));
    }

    #[test]
    fn a_plain_message_reads_like_one() {
        assert_eq!(words("\"Hello\""), "Hello");
        assert_eq!(words(r#"{"text":"Hello"}"#), "Hello");
        let rich = r#"{"text":"Hello","color":"red"}"#;
        assert_eq!(words(rich), rich);
        assert_eq!(words("Hello"), "Hello");
        assert_eq!(in_file("&aHi & bye\nyou"), "§aHi & bye\\nyou");
        assert_eq!(in_file("&"), "&");
    }
}
