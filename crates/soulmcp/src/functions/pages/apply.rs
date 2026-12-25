//! Changes on pages, by an agent or to take something back: looked at, asked about, done, and
//! written down so that they can be taken back.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::json;
use soulkit_api::panel::{Apply, Change, Changed, Checked, Outcome, Stamped, Values};
use soulkit_api::sdk::calls::Data;
use soulkit_api::tools::json as data;
use soulkit_api::{Fault, Refused, Unknown, Value as _};
use soulmcp_core::core::random;
use soulmcp_core::gate::Call;
use soulmcp_core::hide::line;
use soulmcp_core::key::hex;
use soulmcp_core::pages::{
    Edit, Plan, Site, back, plan, question, sentence, touched, wanted, whole, without,
};
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::{How, New};

use super::follow::{Came, Not, Way, unclear};
use super::{Desk, stop, told, why};

/// The kind of these entries among those of undo.
pub const KIND: &str = "pages";
/// Changes in one request: every plugin takes as many.
const MOST: usize = 100;
/// Bytes of a request that every plugin takes, without what we add.
const MOST_BYTES: usize = 250 << 10;
/// Bytes of what is written down to take it back.
const MOST_BACK: usize = 48 << 10;

/// What is wanted.
pub enum Wish {
    /// By an agent, with the values it has seen.
    Edit(Edit),
    /// By us, with the versions of the values there were.
    Change(Change),
}

impl Wish {
    fn place(&self) -> (&str, Option<&str>) {
        match self {
            Self::Edit(edit) => (&edit.page, edit.object.as_deref()),
            Self::Change(change) => (&change.page, change.object.as_deref()),
        }
    }

    const fn is_new(&self) -> bool {
        match self {
            Self::Edit(edit) => edit.make.is_some(),
            Self::Change(change) => change.make.is_some(),
        }
    }

    /// The values that have to be known; `None` for all.
    fn paths(&self) -> Option<Vec<String>> {
        match self {
            Self::Edit(edit) if edit.remove.is_some() => None,
            Self::Change(change) if change.remove.is_some() => None,
            Self::Edit(edit) => {
                let set = edit.set.iter().flatten().map(|(path, _)| path);
                let unset = edit.unset.iter().flatten().map(|(path, _)| path);
                let lists = edit.add.iter().chain(&edit.take).flatten();
                let lists = lists.map(|(path, _)| path);
                Some(set.chain(unset).chain(lists).cloned().collect())
            }
            Self::Change(change) => Some(touched(change).cloned().collect()),
        }
    }
}

/// Changes that can be done, as far as anybody knows.
pub struct Ready {
    plugin: String,
    sites: BTreeMap<String, Site>,
    /// The values of each place from before.
    now: Vec<Option<Values>>,
    plan: Plan,
    /// What the plugin wants a person to agree to.
    danger: Option<String>,
}

/// What was done.
pub struct Done {
    pub changed: Vec<Changed>,
    pub sites: BTreeMap<String, Site>,
    pub saved: bool,
    /// What the request is called.
    pub id: String,
    pub notes: Vec<String>,
}

/// A name for a request that nobody has used before. It begins with the id of the key, so that no
/// other asks what became of it.
pub fn new_id(call: &Call<'_>) -> Result<String, Stop> {
    let random = random::<12>().map_err(|_| Stop::Failed("There is no randomness.".to_owned()))?;
    Ok(format!("{}{}", prefix(call), hex(&random)))
}

/// What the names of all requests of a key begin with.
pub fn prefix(call: &Call<'_>) -> String {
    let id = if call.is_by_person() {
        "person"
    } else {
        call.id
    };
    format!("{id}-")
}

impl Ready {
    /// Looks whether all of it fits what there is now.
    pub fn new(desk: &Desk<'_>, plugin: &str, wishes: Vec<Wish>) -> Result<Self, Stop> {
        if wishes.is_empty() || wishes.len() > MOST {
            return Err(Stop::Refused(format!(
                "One call takes 1 to {MOST} changes."
            )));
        }
        let world = |name: &str| desk.world(name);
        let mut eyes = desk.eyes(&world);
        let mut sites = BTreeMap::new();
        for wish in &wishes {
            let (page, _) = wish.place();
            if !sites.contains_key(page) {
                sites.insert(page.to_owned(), desk.site(plugin, page)?);
            }
        }
        let site = |page: &str| {
            let site = sites.get(page);
            site.ok_or_else(|| Stop::Failed("The page is gone.".to_owned()))
        };
        let (mut now, mut changes) = (Vec::new(), Vec::new());
        for wish in wishes {
            let (page, object) = wish.place();
            let site = site(page)?;
            let paths = wish.paths();
            for path in paths.iter().flatten() {
                site.known(path).map_err(Stop::Refused)?;
            }
            let values = if wish.is_new() {
                None
            } else {
                Some(desk.values(site, object, paths)?)
            };
            let change = match wish {
                Wish::Change(change) => change,
                Wish::Edit(edit) => {
                    wanted(site, values.as_ref(), edit, &mut eyes).map_err(Stop::Refused)?
                }
            };
            now.push(values);
            changes.push(change);
        }
        let mut all = Vec::new();
        for (now, change) in now.iter().zip(changes) {
            all.push((site(&change.page)?, now.as_ref(), change));
        }
        let plan = plan(desk.call.view, &mut eyes, all).map_err(Stop::Refused)?;
        let mut ready = Self {
            plugin: plugin.to_owned(),
            sites,
            now,
            plan,
            danger: None,
        };
        let request = Apply::new("", ready.plan.changes.clone()).into_data();
        if data::from_data(request).to_string().len() > MOST_BYTES {
            return Err(Stop::refused(
                "Nothing has happened: it is too much for one call.",
            ));
        }
        if desk.offer(plugin)?.has("check") {
            match desk.reader(plugin).check(ready.plan.changes.clone()) {
                Ok(Checked::Ask(text)) => ready.danger = Some(text),
                Ok(_) => {}
                Err(Fault::Refused(refused)) => return Err(ready.refused(desk, &refused)),
                // It would not answer the change either.
                Err(fault) => return Err(stop(plugin, &fault)),
            }
        }
        Ok(ready)
    }

    /// What a person reads.
    pub fn question(&self) -> Question {
        question(&self.plugin, &self.plan, self.danger.as_deref())
    }

    /// The question, as an error if a person has to agree whatever the key says.
    pub fn asks(&self) -> Result<Option<Question>, Stop> {
        let question = self.question();
        let must =
            self.danger.is_some() || !self.plan.power.is_empty() || !self.plan.asks.is_empty();
        if must {
            Err(Stop::Ask(question))
        } else {
            Ok(Some(question))
        }
    }

    fn site(&self, page: &str) -> Option<&Site> {
        self.sites.get(page)
    }

    /// What the plugin has against it, with the present values if they are others by now.
    fn refused(&self, desk: &Desk<'_>, refused: &Refused) -> Stop {
        let world = |name: &str| desk.world(name);
        let mut eyes = desk.eyes(&world);
        let mut parts = Vec::new();
        for at in refused.places().into_iter().take(10) {
            let Some(change) = self.plan.changes.get(at.change as usize) else {
                continue;
            };
            let mut part = whole(&change.page, change.object.as_deref());
            if let Some(path) = &at.path {
                let _ = write!(part, ", {path}");
            }
            if let Some(text) = &at.text {
                let _ = write!(part, ": {}", line(text, 200));
            }
            let field = at.path.as_deref();
            let field = field.and_then(|path| self.site(&change.page)?.field(path));
            if let (Some(field), Some(version)) = (field, at.version) {
                let now = match at.value {
                    Some(value) => Stamped::new(value, version),
                    None => Stamped::missing(),
                };
                let seen = eyes.see(field, &now, true).and_then(|seen| seen.value);
                part.push_str(&seen.map_or_else(
                    || ", which is another one by now".to_owned(),
                    |seen| format!(", which is {} by now", told(&seen)),
                ));
            }
            parts.push(part);
        }
        let mut text = format!(
            "Nothing has happened. {}",
            why(&self.plugin, &refused.clone().into())
        );
        if !parts.is_empty() {
            text = format!(
                "{}. It is about {}.",
                text.trim_end_matches('.'),
                parts.join("; ")
            );
        }
        Stop::Refused(without(&text, &self.plan.secrets))
    }

    fn places(&self) -> Vec<(&Site, Option<&Values>, &Change)> {
        let all = self.now.iter().zip(&self.plan.changes);
        let all =
            all.filter_map(|(now, change)| Some((self.site(&change.page)?, now.as_ref(), change)));
        all.collect()
    }

    /// Does it, once.
    pub fn run(self, desk: &Desk<'_>) -> Result<Done, Stop> {
        let call = desk.call;
        let how = |changes: Option<Vec<Change>>| {
            json!({
                "plugin": self.plugin,
                "changes": changes.map(|changes| data::from_data(changes.into_data())),
            })
        };
        let (ways, _) = back(&self.places(), None);
        let kept = if ways.is_empty() {
            None
        } else {
            if how(Some(ways)).to_string().len() > MOST_BACK {
                return Err(Stop::refused(
                    "Nothing has happened: it is too much to be kept for undo.run. Split it into \
                     several calls.",
                ));
            }
            let (about, _, _) = sentence(&self.plugin, &self.plan);
            // Nobody knows the versions yet that it needs.
            Some(call.can_undo(New {
                about,
                how: How {
                    kind: KIND.to_owned(),
                    data: how(None),
                },
                kept_bytes: None,
            })?)
        };
        let mut danger = self.danger.clone();
        let (came, id) = loop {
            let id = new_id(call)?;
            let mut apply = Apply::new(&*id, self.plan.changes.clone());
            // Only if the person has read what the plugin says.
            apply.asked = danger.is_some() && call.is_confirmed;
            let was_asked = apply.asked;
            let way = Way {
                desk,
                plugin: &self.plugin,
                id: &id,
                secrets: &self.plan.secrets,
            };
            let sent: Result<Outcome<Vec<Changed>>, _> = desk.reader(&self.plugin).apply(apply);
            match way.end(sent) {
                Ok(Came::Ask(text)) => {
                    let question = question(&self.plugin, &self.plan, Some(&text));
                    if was_asked && danger.as_ref() == Some(&text) {
                        return Err(Stop::Failed(format!(
                            "Nothing has happened: {} asks again and again.",
                            self.plugin
                        )));
                    }
                    if !call.is_confirmed {
                        return Err(Stop::Ask(question));
                    }
                    call.still_fits(&question)?;
                    danger = Some(text);
                }
                came => break (came, id),
            }
        };
        let (changed, saved, note) = match came {
            Ok(Came::Done { done, saved, note }) => (done, saved, note),
            Ok(Came::Ask(_)) => return Err(Stop::Failed("Nothing has happened.".to_owned())),
            Err(Not::Refused(refused)) => return Err(self.refused(desk, &refused)),
            Err(Not::Nothing(fault)) => {
                let text = format!("Nothing has happened. {}", why(&self.plugin, &fault));
                return Err(Stop::Failed(without(&text, &self.plan.secrets)));
            }
            Err(Not::Unclear(what)) => {
                if let Some(kept) = kept {
                    kept.has_happened();
                }
                return Err(unclear(&what));
            }
        };
        let mut notes: Vec<_> = note.into_iter().collect();
        let (ways, lost) = back(&self.places(), Some(&changed));
        if !lost.is_empty() {
            notes.push(format!("undo.run does not bring back: {}", lost.join(", ")));
        }
        if let Some(kept) = kept.filter(|_| !ways.is_empty()) {
            if kept.amend(how(Some(ways))).is_err() {
                notes.push("it could not be written down how to take it back".to_owned());
            }
            kept.has_happened();
        }
        Ok(Done {
            changed,
            sites: self.sites,
            saved,
            id,
            notes,
        })
    }
}

/// What takes back what an entry of undo was written for.
pub fn take_back(call: &Call<'_>, kept: &serde_json::Value) -> Result<Option<String>, Stop> {
    let desk = Desk::open(call)?;
    let done = ready_back(&desk, kept)?.run(&desk)?;
    let mut notes = done.notes;
    if !done.saved {
        notes.push(format!(
            "it counts, but is not on the disk yet: pages.saved tells with the id {}",
            done.id
        ));
    }
    Ok((!notes.is_empty()).then(|| notes.join("; ")))
}

/// The question of taking it back.
pub fn check_back(call: &Call<'_>, kept: &serde_json::Value) -> Result<Option<Question>, Stop> {
    let desk = Desk::open(call)?;
    ready_back(&desk, kept)?.asks()
}

fn ready_back(desk: &Desk<'_>, kept: &serde_json::Value) -> Result<Ready, Stop> {
    let changes = data::to_data(kept["changes"].clone());
    let changes = changes.map_err(|wrong| Stop::Failed(wrong.to_string()))?;
    if changes == Data::Null {
        return Err(Stop::refused(
            "Nobody knows what came of this change, so it cannot be taken back. Read with pages.read \
             what it is now.",
        ));
    }
    let changes = Vec::<Change>::read(&changes, Unknown::Refused);
    let changes = changes.map_err(|wrong| Stop::Failed(wrong.to_string()))?;
    let plugin = kept["plugin"].as_str().unwrap_or_default();
    Ready::new(
        desk,
        plugin,
        changes.into_iter().map(Wish::Change).collect(),
    )
}
