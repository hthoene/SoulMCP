//! What a key sees of the values of a page.

use std::collections::BTreeMap;

use soulkit_api::panel::{Kind, Origin, Stamped, State};
use soulkit_api::sdk::calls::Data;

use super::{Place, Site, describe, worlds};
use crate::hide::{HIDDEN, Hide, clean};
use crate::view::View;

/// Letters of a text that was not asked for by its path.
const MOST_LETTERS: usize = 1000;

/// What a key may see.
pub struct Eyes<'a> {
    hide: Hide,
    /// Whether it sees what is about people.
    pub sees_private: bool,
    /// The id of a world by its id or name, if the key may touch it.
    pub world: &'a dyn Fn(&str) -> Option<String>,
}

impl std::fmt::Debug for Eyes<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Eyes").finish_non_exhaustive()
    }
}

/// A value as an agent gets it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// The value; `None` if it is not shown.
    pub value: Option<Data>,
    /// What waits in the file in its place, if that is another one.
    pub stored: Option<Data>,
    /// What has to be known about it.
    pub note: Option<String>,
    /// Whether it is a text somebody can have written.
    pub is_foreign: bool,
    /// Whether all of it is shown, so that a new one can stand in its place.
    pub is_whole: bool,
}

impl<'a> Eyes<'a> {
    /// Those of a key.
    pub fn new(view: &View, world: &'a dyn Fn(&str) -> Option<String>) -> Self {
        Self {
            hide: view.hide(),
            sees_private: view.rights.sees_private(),
            world,
        }
    }

    /// Whether something with these values exists for the key: it is in no world that it may not
    /// touch.
    pub fn finds(&self, site: &Site, values: &BTreeMap<String, Stamped>) -> bool {
        values.iter().all(|(path, stamped)| {
            let shape = site.field(path).and_then(|field| field.block.shape());
            shape.is_none_or(|shape| {
                let all = [&stamped.value, &stamped.stored];
                let mut named = all
                    .into_iter()
                    .flatten()
                    .flat_map(|value| worlds::named(&shape, value));
                named.all(|world| (self.world)(&world).is_some())
            })
        })
    }

    /// A value without colours, invisible signs, secrets and addresses, and whether something is
    /// hidden in it.
    fn cleaned(&mut self, name: &str, value: &Data) -> (Data, bool) {
        match value {
            Data::Text(text) => {
                let clean = clean(text);
                // A secret is known by its name, as in a file.
                let line = self.hide.text(&format!("{name}: {clean}"));
                let shown = line
                    .strip_prefix(name)
                    .and_then(|line| line.strip_prefix(": "));
                let shown = match shown {
                    Some(shown) if shown.starts_with(HIDDEN) => HIDDEN.to_owned(),
                    Some(shown) => shown.to_owned(),
                    None => HIDDEN.to_owned(),
                };
                let is_hidden = shown != clean;
                (Data::Text(shown), is_hidden)
            }
            Data::List(all) => {
                let all: Vec<_> = all.iter().map(|one| self.cleaned(name, one)).collect();
                let is_hidden = all.iter().any(|(_, is_hidden)| *is_hidden);
                let all = all.into_iter().map(|(one, _)| one).collect();
                (Data::List(all), is_hidden)
            }
            Data::Fields(all) => {
                let mut is_any = false;
                let mut fields = BTreeMap::new();
                for (own, one) in all {
                    let (one, is_hidden) = self.cleaned(own, one);
                    is_any |= is_hidden;
                    fields.insert(clean(own), one);
                }
                (Data::Fields(fields), is_any)
            }
            other => (other.clone(), false),
        }
    }

    /// A text about something, such as the title of an object.
    pub fn text(&mut self, text: &str) -> String {
        crate::hide::line(&self.hide.text(text), 256)
    }

    /// What the key sees of a value; `None` if it is not there. `is_asked` if it was asked for by its
    /// path: then it comes whole.
    pub fn see(&mut self, field: &Place, stamped: &Stamped, is_asked: bool) -> Option<Seen> {
        let note = |note: &str| Seen {
            note: Some(note.to_owned()),
            ..Seen::default()
        };
        if field.is_private() && !self.sees_private {
            return Some(note(
                "hidden: it is about people, for which your key needs soulmcp.see.private",
            ));
        }
        if field.is_secret() || stamped.set.is_some() {
            let is_text = |value: &Data| *value != Data::Text(String::new());
            let is_set = stamped
                .set
                .unwrap_or(stamped.value.as_ref().is_some_and(is_text));
            return Some(note(if is_set {
                "a secret, which is set"
            } else {
                "a secret, which is not set"
            }));
        }
        if let Some(bytes) = stamped.long {
            return Some(note(&format!(
                "too long to be shown or changed here: {bytes} bytes"
            )));
        }
        let Some(value) = &stamped.value else {
            let is_gone = stamped.version == soulkit_api::Version::none();
            return (!is_gone).then(|| note("not known"));
        };
        let shape = field.block.shape();
        let named = |value| shape.as_ref().map(|shape| worlds::named(shape, value));
        let mut named = named(value).into_iter().flatten();
        if named.any(|world| (self.world)(&world).is_none()) {
            return Some(note("hidden: it is about a world your key may not touch"));
        }
        let name = field.name();
        let (shown, mut is_hidden) = self.cleaned(name, value);
        let stored = stamped.stored.as_ref();
        let stored = stored.map(|stored| self.cleaned(name, stored));
        let stored = stored.map(|(stored, hides)| {
            is_hidden |= hides;
            stored
        });
        let mut notes = Vec::new();
        if is_hidden {
            notes.push("a part is hidden from you, so you cannot change it".to_owned());
        } else if shown != *value {
            let note = "it has colours written with § or invisible signs that you do not see, and \
                        which are lost if you change it";
            notes.push(note.to_owned());
        }
        if let Some(stored) = &stored {
            let when = stamped.counts.as_ref().and_then(describe::later);
            let stored = soulkit_api::tools::json::from_data(stored.clone());
            notes.push(format!(
                "the file has {stored} already, which counts {}",
                when.unwrap_or("later")
            ));
        }
        match &stamped.from {
            Some(Origin::Default) => notes.push("nobody has set it".to_owned()),
            Some(Origin::Above) => notes.push("it comes from what this falls back on".to_owned()),
            _ => {}
        }
        match &stamped.state {
            Some(State::Saving) => notes.push("it is being saved".to_owned()),
            Some(State::NotSaved) => {
                let why = stamped.text.as_deref().unwrap_or("nobody says why");
                notes.push(format!("it could not be saved: {}", self.text(why)));
            }
            _ => {}
        }
        let mut seen = Seen {
            is_foreign: is_written(shape.as_ref(), &shown),
            value: Some(shown),
            stored,
            note: None,
            is_whole: !is_hidden,
        };
        let mut texts = Vec::new();
        super::texts(value, &mut texts);
        let letters: usize = texts.iter().map(|text| text.chars().count()).sum();
        if letters > MOST_LETTERS && !is_asked {
            seen.value = None;
            notes.push(format!(
                "{letters} letters: ask for it with paths to read it"
            ));
        }
        seen.note = (!notes.is_empty()).then(|| notes.join("; "));
        Some(seen)
    }
}

/// Whether a text is one short word or id, in which nobody can write an order.
pub fn is_word(text: &str) -> bool {
    let is_letter = |c: char| c.is_ascii_alphanumeric() || "_-.:/".contains(c);
    text.len() <= 40 && text.chars().all(is_letter)
}

/// Whether somebody can have written a text of their own into it.
fn is_written(shape: Option<&soulkit_api::panel::Shape>, value: &Data) -> bool {
    let shape = shape.and_then(soulkit_api::panel::Shape::usable);
    let Some(shape) = shape else {
        return true;
    };
    match (shape.kind(), value) {
        (Kind::Text { .. } | Kind::Checked, Data::Text(text)) => !is_word(text),
        (Kind::List { of, .. }, Data::List(all)) => {
            all.iter().any(|one| is_written(Some(&of), one))
        }
        // Its names are texts, too.
        (Kind::Map { .. }, Data::Fields(all)) => !all.is_empty(),
        (Kind::Record { fields, .. }, Data::Fields(all)) => fields.iter().any(|part| {
            let own = all.get(&part.name);
            own.is_some_and(|one| is_written(Some(&part.shape), one))
        }),
        _ => false,
    }
}
