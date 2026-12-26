//! From what an agent wants to what a plugin is asked, and the way back.

use std::collections::{BTreeMap, BTreeSet};

use soulkit_api::panel::{Change, Changed, Mark, Reader, Shape, Stamped, Values, Verb};
use soulkit_api::sdk::calls::Data;
use soulkit_api::{Version, record};

use super::{Eyes, Place, Site, To, describe, node, worlds};
use crate::view::View;

record! {
    /// Another value.
    pub struct NewValue {
        /// The value as pages.read has shown it, or the one in the file if its note names another; left
        /// out if there was none.
        from: Option<Data>,
        /// The new one.
        to: Data,
    }
}

record! {
    /// One change: other values (`set`, `unset`, `add`, `take`), or `make`, or `remove`.
    pub struct Edit {
        /// The page.
        page: String,
        /// The object, on a page that has some. A new one gets this name: it stands beside `make`, not
        /// in it.
        object: Option<String>,
        /// Other values by their paths.
        set: Option<BTreeMap<String, NewValue>>,
        /// Values to take away, by their paths, each with the value you have seen.
        unset: Option<BTreeMap<String, Data>>,
        /// What comes into a list, by its path. For lists of members and the like better than `set`.
        add: Option<BTreeMap<String, Vec<Data>>>,
        /// What goes out of a list.
        take: Option<BTreeMap<String, Vec<Data>>>,
        /// The values of a new object by their paths.
        make: Option<BTreeMap<String, Data>>,
        /// Removes the object: its `version` from pages.read.
        remove: Option<String>,
    }
}

/// Whether two values are the same. `5` and `5.0` are.
pub fn is_same(one: &Data, other: &Data) -> bool {
    match (one, other) {
        (Data::List(one), Data::List(other)) => {
            one.len() == other.len()
                && one
                    .iter()
                    .zip(other)
                    .all(|(one, other)| is_same(one, other))
        }
        (Data::Fields(one), Data::Fields(other)) => {
            let is_there = |(name, one): (&String, &Data)| {
                other.get(name).is_some_and(|other| is_same(one, other))
            };
            one.len() == other.len() && one.iter().all(is_there)
        }
        (Data::Int(_) | Data::Float(_), Data::Int(_) | Data::Float(_)) => {
            one == other || one.to::<f64>().ok() == other.to::<f64>().ok()
        }
        _ => one == other,
    }
}

/// A value in one line, for sentences.
pub(super) fn short(value: &Data) -> String {
    let text = soulkit_api::tools::json::from_data(value.clone()).to_string();
    crate::hide::line(&text, 200)
}

/// A place in words: `items "bread"`.
pub fn whole(page: &str, object: Option<&str>) -> String {
    object.map_or_else(
        || page.to_owned(),
        |object| format!("{page} {}", short(&object.into())),
    )
}

/// What the plugin is asked for this wish: with ids of worlds in place of their names, and the
/// versions of the values the agent has seen. `now` are the present ones. Refused if one of them is
/// not what the agent says it was: the error then tells what it is.
pub fn wanted(
    site: &Site,
    now: Option<&Values>,
    edit: Edit,
    eyes: &mut Eyes<'_>,
) -> Result<Change, String> {
    let none = BTreeMap::new();
    let present = now.map_or(&none, |now| &now.values);
    let place = whole(&edit.page, edit.object.as_deref());
    let mut change = Change::on(&*edit.page, edit.object.as_deref());
    let mut others = Vec::new();
    let mut version = |path: &str, from: Option<&Data>, eyes: &mut Eyes<'_>| {
        let field = site.known(path)?;
        let missing = Stamped::missing();
        let stamped = present.get(path).unwrap_or(&missing);
        // Nobody can have seen a secret, and it is no loss to say so.
        if field.is_secret() {
            return Ok(stamped.version.clone());
        }
        let seen = eyes.see(field, stamped, true).unwrap_or_default();
        if stamped.is_known() && (seen.is_whole || seen.value.is_none() && seen.note.is_none()) {
            // A value that waits in the file is the one that is replaced, so that nobody writes over
            // it who knows only what is in force.
            let stored = seen.stored.as_ref();
            let is_seen = match (from, stored.or(seen.value.as_ref())) {
                (None, None) => true,
                (Some(from), Some(value)) => is_same(from, value),
                _ => false,
            };
            if !is_seen {
                others.push(match (stored, &seen.value) {
                    (Some(stored), _) => {
                        format!(
                            "{path} is {} in the file, which does not count yet",
                            short(stored)
                        )
                    }
                    (None, Some(now)) => format!("{path} is {}", short(now)),
                    (None, None) => format!("{path} is not set"),
                });
            }
            return Ok(stamped.version.clone());
        }
        let why = seen.note.unwrap_or_else(|| "it is not known".to_owned());
        Err(format!("{place}: {path} cannot be changed: {why}."))
    };
    if let Some(set) = edit.set {
        let mut all = BTreeMap::new();
        for (path, NewValue { from, to }) in set {
            let from = from.filter(|from| *from != Data::Null);
            let version = version(&path, from.as_ref(), eyes)?;
            let value = with_ids(site, &path, to, eyes)?;
            all.insert(path, soulkit_api::panel::Set { value, version });
        }
        change.set = Some(all);
    }
    if let Some(unset) = edit.unset {
        let mut all = BTreeMap::new();
        for (path, from) in unset {
            let version = version(&path, Some(&from), eyes)?;
            all.insert(path, version);
        }
        change.unset = Some(all);
    }
    for (from, to) in [(edit.add, &mut change.add), (edit.take, &mut change.take)] {
        let Some(from) = from else { continue };
        let mut all = BTreeMap::new();
        for (path, entries) in from {
            match with_ids(site, &path, Data::List(entries), eyes)? {
                Data::List(entries) => all.insert(path, entries),
                _ => None,
            };
        }
        *to = Some(all);
    }
    if let Some(make) = edit.make {
        let mut all = BTreeMap::new();
        for (path, value) in make {
            let value = with_ids(site, &path, value, eyes)?;
            all.insert(path, value);
        }
        change.make = Some(all);
    }
    if let Some(seen) = edit.remove {
        let version = now.and_then(|now| now.version.clone());
        if version.is_none_or(|version| version.as_str() != seen) {
            others.push(
                "it is not as you have seen it. Read it again and name its version".to_owned(),
            );
        }
        change.remove = Some(
            seen.parse()
                .map_err(|_| "remove takes the version of the object.".to_owned())?,
        );
    }
    if !others.is_empty() {
        return Err(format!(
            "Nothing has happened, since {place} is not as you say it was: {}. If your change still \
             makes sense, call again with that as from.",
            others.join("; ")
        ));
    }
    Ok(change)
}

fn with_ids(site: &Site, path: &str, value: Data, eyes: &Eyes<'_>) -> Result<Data, String> {
    let field = site.known(path)?;
    let Some(shape) = field.block.shape() else {
        return Ok(value);
    };
    worlds::by_id(&shape, value, eyes.world).map_err(|why| format!("{path}: {why}"))
}

/// A value that becomes another one, for people.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The page and the object.
    pub place: String,
    /// The path; `None` for the whole object.
    pub path: Option<String>,
    /// What it was.
    pub old: Option<Data>,
    /// What it will be.
    pub new: Option<Data>,
    /// What is done: `set`, `add`, `take`, `make`, `remove`.
    pub what: &'static str,
}

/// Changes that nothing speaks against, as far as we know, and what they mean.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// As the plugin gets them.
    pub changes: Vec<Change>,
    /// What becomes another one, without secrets.
    pub lines: Vec<Line>,
    /// What can give power over the server.
    pub power: Vec<String>,
    /// What else needs a person, each as a sentence.
    pub asks: Vec<String>,
    /// What the plugin says of it, such as what a removal means.
    pub by_plugin: Vec<String>,
    /// What cannot be taken back.
    pub lost: Vec<String>,
    /// The versions a yes counts for.
    pub facts: Vec<String>,
    /// The new secrets, to keep them out of everything that is said.
    pub secrets: Vec<String>,
}

/// Looks whether a key may do all of this, and whether it fits the page. `now` are the present values
/// of each place.
pub fn plan(
    view: &View,
    eyes: &mut Eyes<'_>,
    changes: Vec<(&Site, Option<&Values>, Change)>,
) -> Result<Plan, String> {
    let mut plan = Plan::default();
    let mut places = BTreeSet::new();
    for (site, now, change) in changes {
        let place = whole(&change.page, change.object.as_deref());
        if !places.insert((change.page.clone(), change.object.clone())) && change.make.is_none() {
            return Err(format!("Put all you want of {place} into one change."));
        }
        plan.add(view, eyes, (site, now), &place, &change)
            .map_err(|why| format!("Nothing has happened. {place}: {why}"))?;
        plan.changes.push(change);
    }
    Ok(plan)
}

impl Plan {
    fn add(
        &mut self,
        view: &View,
        eyes: &mut Eyes<'_>,
        (site, now): (&Site, Option<&Values>),
        place: &str,
        change: &Change,
    ) -> Result<(), String> {
        let needs = |to| {
            let node = node(to, &site.plugin, &site.info.id);
            let lacks = || format!("your key does not have the right {node}.");
            view.rights.may_page(&node).then_some(()).ok_or_else(lacks)
        };
        needs(To::Read)?;
        needs(To::Change)?;
        change
            .verify()
            .map_err(|_| "a change has other values, or make, or remove.".to_owned())?;
        let (verb, word) = if change.make.is_some() {
            (Verb::Make, "made")
        } else if change.remove.is_some() {
            (Verb::Remove, "removed")
        } else {
            (Verb::Change, "changed")
        };
        if !site.allows(&verb) {
            return Err(format!("nothing can be {word} on this page."));
        }
        let none = BTreeMap::new();
        let present = now.map_or(&none, |now| &now.values);
        for path in touched(change) {
            let field = site.known(path)?;
            if let Some(why) = describe::closed(field) {
                return Err(format!("{path} cannot be changed: {why}."));
            }
            if field.is_private() && !eyes.sees_private {
                return Err(format!(
                    "{path} is about people, for which your key needs soulmcp.see.private."
                ));
            }
            if field.is_secret() {
                needs(To::Secret)?;
            }
            if field.block.power() == Mark::Power {
                self.power.push(path.clone());
            }
        }
        let fields = site.fields.iter();
        let fields =
            fields.filter_map(|field| Some((field.block.path()?.to_owned(), field.block.clone())));
        // The error can have the new value in it, which may be a secret.
        self.secrets.extend(secrets(site, change));
        Reader::verify(change, &fields.collect(), present)
            .map_err(|wrong| super::without(&format!("{wrong}."), &self.secrets))?;
        self.lines_of(site, place, change, present);
        if verb == Verb::Change {
            let versions = touched(change).filter_map(|path| Some((path, present.get(path)?)));
            let versions = versions.map(|(path, now)| format!("{place} {path} {}", now.version));
            self.facts.extend(versions);
        } else if site.info.mark.clone().known() == Mark::Power {
            self.power
                .push(format!("{} {word} there", short(&place.into())));
        } else if site.info.mark == Mark::Locked {
            return Err(format!("nothing can be {word} here, only in the game."));
        }
        if let Some(seen) = &change.remove {
            self.facts.push(format!("{place} {seen}"));
            if !site.allows(&Verb::Make) {
                self.lost.push(format!("{place} does not come back"));
            }
            if site.info.mark != Mark::Normal || !site.allows(&Verb::Make) {
                self.asks.push(format!("{place} goes."));
            }
            self.by_plugin.extend(site.text.removal.clone());
            let is_set = |field: &&Place| {
                let path = field.block.path().unwrap_or_default();
                let is_there = |now: &Stamped| now.set == Some(true) || now.value.is_some();
                field.is_secret() && present.get(path).is_some_and(is_there)
            };
            if let Some(secret) = site.fields.iter().find(is_set) {
                let path = secret.block.path().unwrap_or_default();
                self.asks
                    .push(format!("Its {path} is a secret nobody can bring back."));
                self.lost.push(format!("{path} of {place}"));
            }
        } else if change.make.is_none() {
            let secret = touched(change).filter(|path| site.is_secret(path));
            self.lost
                .extend(secret.map(|path| format!("the old {path} of {place}")));
        }
        Ok(())
    }

    fn lines_of(
        &mut self,
        site: &Site,
        place: &str,
        change: &Change,
        now: &BTreeMap<String, Stamped>,
    ) {
        let hidden = |path: &str, value: Option<Data>| {
            value.map(|value| {
                if site.is_secret(path) {
                    Data::from("a secret")
                } else {
                    value
                }
            })
        };
        let old = |path: &str| {
            let now = now.get(path)?;
            now.stored.clone().or_else(|| now.value.clone())
        };
        let mut line = |what, path: Option<&String>, old: Option<Data>, new: Option<Data>| {
            let hide = |value| path.and_then(|path| hidden(path, value));
            self.lines.push(Line {
                place: place.to_owned(),
                path: path.cloned(),
                old: hide(old),
                new: hide(new),
                what,
            });
        };
        if change.make.is_some() {
            line("make", None, None, None);
        }
        if change.remove.is_some() {
            line("remove", None, None, None);
        }
        for (path, set) in change.set.iter().flatten() {
            line("set", Some(path), old(path), Some(set.value.clone()));
        }
        for (path, _) in change.unset.iter().flatten() {
            line("set", Some(path), old(path), None);
        }
        for (path, value) in change.make.iter().flatten() {
            line("set", Some(path), None, Some(value.clone()));
        }
        for (path, all) in change.add.iter().flatten() {
            line("add", Some(path), None, Some(Data::List(all.clone())));
        }
        for (path, all) in change.take.iter().flatten() {
            line("take", Some(path), None, Some(Data::List(all.clone())));
        }
    }
}

/// The paths a change names.
pub fn touched(change: &Change) -> impl Iterator<Item = &String> {
    let set = change.set.iter().flatten().map(|(path, _)| path);
    let unset = change.unset.iter().flatten().map(|(path, _)| path);
    let make = change.make.iter().flatten().map(|(path, _)| path);
    let lists = change.add.iter().chain(&change.take).flatten();
    set.chain(unset)
        .chain(make)
        .chain(lists.map(|(path, _)| path))
}

/// The new secrets in a change.
fn secrets(site: &Site, change: &Change) -> Vec<String> {
    let set = change.set.iter().flatten();
    let set = set.map(|(path, set)| (path, &set.value));
    let all = set.chain(change.make.iter().flatten());
    let secret = all.filter(|(path, _)| site.is_secret(path));
    let mut texts = Vec::new();
    secret.for_each(|(_, value)| super::texts(value, &mut texts));
    texts.into_iter().map(str::to_owned).collect()
}

/// What takes back what was done, the last first, and what of it cannot be. `now` are the values of
/// each place from before, `done` what the plugin says it has done; without that, versions nobody can
/// use stand in it, only to see how long it will be.
pub fn back(
    changes: &[(&Site, Option<&Values>, &Change)],
    done: Option<&[Changed]>,
) -> (Vec<Change>, Vec<String>) {
    let (mut all, mut lost) = (Vec::new(), Vec::new());
    for (index, (site, now, change)) in changes.iter().enumerate() {
        let done = done.and_then(|done| done.get(index));
        let object = done.and_then(|done| done.object.clone());
        let object = object.or_else(|| change.object.clone());
        let place = whole(&change.page, object.as_deref());
        let mut way = Change::on(&*change.page, object.as_deref());
        let none = BTreeMap::new();
        let present = now.map_or(&none, |now| &now.values);
        if change.make.is_some() {
            let version = done.map_or_else(|| Some(Version::none()), |done| done.version.clone());
            match version.filter(|_| object.is_some() || done.is_none()) {
                Some(version) if site.allows(&Verb::Remove) => all.push(way.remove(version)),
                _ => lost.push(format!("the new {place}")),
            }
            continue;
        }
        if change.remove.is_some() {
            if !site.allows(&Verb::Make) {
                lost.push(place);
                continue;
            }
            let values = site.fields.iter().filter_map(|field| {
                let path = field.block.path()?;
                let now = present.get(path)?;
                let value = now.stored.as_ref().or(now.value.as_ref())?;
                let is_own = now.from != Some(soulkit_api::panel::Origin::Above);
                let can = is_own && !field.is_secret() && describe::closed(field).is_none();
                can.then(|| (path.to_owned(), value.clone()))
            });
            all.push(way.make(values.collect()));
            continue;
        }
        let before = |path: &str| {
            let told = done.and_then(|done| done.before.get(path));
            let now = present.get(path);
            let now = now.and_then(|now| now.stored.as_ref().or(now.value.as_ref()));
            told.or(now).cloned()
        };
        let version = |path: &str| {
            let now = done.and_then(|done| done.values.get(path));
            now.map_or_else(Version::none, |now| now.version.clone())
        };
        let set = change.set.iter().flatten().map(|(path, _)| path);
        for path in set.chain(change.unset.iter().flatten().map(|(path, _)| path)) {
            let is_optional = site
                .field(path)
                .is_some_and(|field| field.block.is_optional());
            way = match before(path) {
                _ if site.is_secret(path) => {
                    lost.push(format!("the old {path} of {place}"));
                    way
                }
                Some(old) => way.set(&**path, old, version(path)),
                None if is_optional => way.unset(&**path, version(path)),
                None => {
                    lost.push(format!("{path} of {place}"));
                    way
                }
            };
        }
        let entries = |path: &str| match before(path) {
            Some(Data::List(all)) => all,
            _ => Vec::new(),
        };
        for (path, added) in change.add.iter().flatten() {
            let old = entries(path);
            let new: Vec<_> = added
                .iter()
                .filter(|one| !old.contains(one))
                .cloned()
                .collect();
            if !new.is_empty() {
                way.take.get_or_insert_default().insert(path.clone(), new);
            }
        }
        for (path, taken) in change.take.iter().flatten() {
            let old = entries(path);
            let gone: Vec<_> = taken
                .iter()
                .filter(|one| old.contains(one))
                .cloned()
                .collect();
            if !gone.is_empty() {
                way.add.get_or_insert_default().insert(path.clone(), gone);
            }
        }
        if way.verify().is_ok() {
            all.push(way);
        }
    }
    all.reverse();
    (all, lost)
}

/// Which paths of an object can name a world, so that they are asked for along with others.
pub fn worldly(site: &Site) -> Vec<String> {
    let fields = site.fields.iter().filter_map(|field| {
        let shape: Shape = field.block.shape()?;
        worlds::can_name(&shape).then(|| field.block.path().map(str::to_owned))?
    });
    fields.collect()
}
