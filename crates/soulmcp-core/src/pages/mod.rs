//! Pages of plugins, `<plugin>:panel` (`docs/panel.md` of `SoulKit`), as an agent sees and changes
//! them. Nothing here asks a plugin: what it has said comes in, and what it shall be asked goes out.

mod describe;
mod eyes;
mod plan;
mod question;
#[cfg(test)]
mod tests;
mod worlds;

use soulkit_api::panel::{Block, Kind, Mark, PageInfo, PageText, Verb};
use soulkit_api::sdk::calls::Data;

pub use describe::{closed, later, words};
pub use eyes::{Eyes, Seen, is_word};
pub use plan::{Edit, NewValue, Plan, back, is_same, plan, touched, wanted, whole, worldly};
pub use question::{question, sentence};
pub use worlds::{by_id, named};

/// Plugins whose pages no key ever sees: what decides about agents and people is not theirs.
pub const OWN: [&str; 2] = ["soulmcp", "soulpanel"];

/// The kinds of blocks we know.
const KNOWN: [&str; 13] = [
    "field",
    "long-text",
    "code",
    "slider",
    "three-way",
    "section",
    "flags",
    "table",
    "button",
    "text",
    "notice",
    "facts",
    "link",
];

/// What somebody does with a page. Each has a right of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// See what is there.
    Read,
    /// Change something.
    Change,
    /// Set a new password or the like.
    Secret,
}

/// The right to a page of a plugin.
pub fn node(to: To, plugin: &str, page: &str) -> String {
    let word = match to {
        To::Read => "read",
        To::Change => "change",
        To::Secret => "secret",
    };
    format!("{}{word}.{plugin}.{page}", crate::node::PAGE)
}

/// A block of a page with what those around it say.
#[derive(Clone, Debug)]
pub struct Place {
    /// The block, in the form we know.
    pub block: Block,
    /// The title of the section it is in.
    pub section: Option<String>,
    /// Whether it may be changed, as far as the page says.
    is_open: bool,
}

impl Place {
    /// Whether its value is a secret: the plugin says so, or its name.
    pub fn is_secret(&self) -> bool {
        let shape = self.block.shape().and_then(|shape| shape.usable());
        let is_text = || shape.is_some_and(|shape| matches!(shape.kind(), Kind::Text { .. }));
        self.block.is_secret() || crate::hide::is_secret(self.name()) && is_text()
    }

    /// The last word of its path.
    pub fn name(&self) -> &str {
        let path = self.block.path().unwrap_or_default();
        path.rsplit(['.', '/']).next().unwrap_or_default()
    }

    /// Whether it tells something about people.
    pub fn is_private(&self) -> bool {
        self.block.power() == Mark::Private
    }

    /// Its title.
    pub fn title(&self) -> String {
        let title = self.block.get::<String>("title");
        title.unwrap_or_else(|| self.block.id().to_owned())
    }
}

/// A page as its plugin describes it, without what nobody but the plugin's own friends may see.
#[derive(Clone, Debug)]
pub struct Site {
    /// The plugin.
    pub plugin: String,
    /// The page in the list.
    pub info: PageInfo,
    /// What it is made of.
    pub text: PageText,
    /// The values of the page or of an object, in their order.
    pub fields: Vec<Place>,
    /// The other blocks, such as a table and buttons.
    pub others: Vec<Place>,
}

impl Site {
    /// Puts together what a plugin has said.
    pub fn new(plugin: &str, info: PageInfo, text: PageText) -> Self {
        let is_open = info.needs_to_change.is_empty();
        let (mut fields, mut others) = (Vec::new(), Vec::new());
        let around = Around {
            section: None,
            is_open,
        };
        if let Some(object) = &text.object {
            walk(&text.blocks, &around, &mut Vec::new(), &mut others);
            walk(object, &around, &mut fields, &mut others);
        } else {
            walk(&text.blocks, &around, &mut fields, &mut others);
        }
        Self {
            plugin: plugin.to_owned(),
            info,
            text,
            fields,
            others,
        }
    }

    /// Whether its objects come and go.
    pub const fn has_objects(&self) -> bool {
        self.text.object.is_some()
    }

    /// The value with this path.
    pub fn field(&self, path: &str) -> Option<&Place> {
        let mut fields = self.fields.iter();
        fields.find(|field| field.block.path() == Some(path))
    }

    /// The same, or why there is none, in words.
    pub fn known(&self, path: &str) -> Result<&Place, String> {
        self.field(path).ok_or_else(|| {
            let was = |field: &&Place| {
                let was = field.block.get::<Vec<String>>("was").unwrap_or_default();
                was.iter().any(|old| old == path)
            };
            if let Some(now) = self.fields.iter().find(was) {
                return format!("{path} is called {} now.", now.block.path().unwrap_or(""));
            }
            if let Some(why) = self.text.gone.get(path) {
                return format!("{path} is gone: {}.", why.trim_end_matches('.'));
            }
            if path == "object" {
                return "object stands beside make and set, not in them.".to_owned();
            }
            format!("There is no value {path} on this page. pages.about finds it by a word.")
        })
    }

    /// The table of its objects.
    pub fn table(&self) -> Option<&Block> {
        let mut others = self.others.iter();
        let table = others.find(|place| place.block.kind() == "table");
        table.map(|place| &place.block)
    }

    /// The button with this name.
    pub fn button(&self, id: &str) -> Option<&Place> {
        let mut others = self.others.iter();
        others.find(|place| place.block.kind() == "button" && place.block.id() == id)
    }

    /// Whether this can be done here, as far as the page says.
    pub fn allows(&self, verb: &Verb) -> bool {
        self.info.allows(verb) && self.info.needs_to_change.is_empty()
    }

    /// Whether the value is a secret. One that is not known may be one.
    pub fn is_secret(&self, path: &str) -> bool {
        self.field(path).is_none_or(Place::is_secret)
    }
}

/// What the blocks around one say.
struct Around {
    section: Option<String>,
    is_open: bool,
}

fn walk(blocks: &[Block], around: &Around, fields: &mut Vec<Place>, others: &mut Vec<Place>) {
    for block in blocks {
        // No word of what somebody has to fulfil is known in this version.
        if !block.can_be_seen(|_| false) {
            continue;
        }
        let Some(block) = block.drawn(|kind| KNOWN.contains(&kind)) else {
            continue;
        };
        let place = Place {
            is_open: around.is_open && block.can_be_changed(|_| false),
            section: around.section.clone(),
            block: block.clone(),
        };
        let within = Around {
            section: block
                .get("title")
                .filter(|_| matches!(block.kind(), "section" | "flags"))
                .or_else(|| around.section.clone()),
            is_open: place.is_open,
        };
        let is_button = block.kind() == "button";
        if block.path().is_some() {
            fields.push(place);
        } else if !matches!(block.kind(), "section" | "flags") {
            others.push(place);
        }
        if !is_button {
            walk(&block.blocks(), &within, fields, others);
        }
    }
}

/// The fields a button asks for first.
pub fn fields_of(button: &Place) -> Vec<Place> {
    let around = Around {
        section: None,
        is_open: button.is_open,
    };
    let mut fields = Vec::new();
    walk(
        &button.block.blocks(),
        &around,
        &mut fields,
        &mut Vec::new(),
    );
    fields
}

/// All texts in a value.
pub fn texts<'a>(value: &'a Data, all: &mut Vec<&'a str>) {
    match value {
        Data::Text(text) => all.push(text),
        Data::List(entries) => entries.iter().for_each(|one| texts(one, all)),
        Data::Fields(fields) => fields.values().for_each(|one| texts(one, all)),
        _ => {}
    }
}

/// A text without these secrets, for whatever a plugin says after it was given some.
pub fn without(text: &str, secrets: &[String]) -> String {
    let mut text = text.to_owned();
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        text = text.replace(secret.as_str(), crate::hide::HIDDEN);
    }
    text
}
