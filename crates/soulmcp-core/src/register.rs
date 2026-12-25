//! All functions there are, ours and those of other plugins, in one form, and what leans on them:
//! resources, prompts and kinds of events.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use soulkit_api::tools::{Class, Kind, Prompt, Resource, Tool};

use crate::doors::is_door;
use crate::hide::line;
use crate::node::FUNCTION;
use crate::search::Index;

/// The names of our groups. A plugin that is called like one of them gets another group.
pub const OUR_GROUPS: [&str; 26] = [
    "advancements",
    "audit",
    "backups",
    "bossbars",
    "chat",
    "command",
    "config",
    "datapacks",
    "entities",
    "events",
    "files",
    "game",
    "guide",
    "jobs",
    "log",
    "me",
    "pages",
    "players",
    "plugins",
    "rights",
    "schedule",
    "scoreboard",
    "server",
    "undo",
    "world",
    "worlds",
];

/// Letters the name of a function for agents may have. Some clients refuse longer ones.
const MOST_LETTERS: usize = 48;

/// The functions of one plugin, or ours.
#[derive(Clone, Debug, Default)]
pub struct Source {
    /// The id of the plugin; `None` for ours.
    pub plugin: Option<String>,
    /// What it offers. Shared, since each change of the register needs all of them again.
    pub tools: Vec<Arc<Tool>>,
    /// What it offers beside them.
    pub more: Arc<More>,
    /// How its functions work together.
    pub guide: Option<String>,
}

/// What leans on functions: whoever does not have those does not see it.
#[derive(Clone, Debug, Default)]
pub struct More {
    /// Things to read by an address.
    pub resources: Vec<Resource>,
    /// Ready-made tasks.
    pub prompts: Vec<Prompt>,
    /// Kinds of events.
    pub kinds: Vec<Kind>,
}

/// A resource, a prompt or a kind of event in the register.
#[derive(Clone, Debug)]
pub struct Beside<T> {
    /// What it says about itself.
    pub what: T,
    /// Its full name: `players.joined`, `shop.prices`.
    pub name: String,
    /// The full names of the functions without which nobody sees it.
    pub needs: Vec<String>,
}

impl<T> Beside<T> {
    /// Its name where dots cannot be: `shop_sell`.
    pub fn called(&self) -> String {
        called(&self.name)
    }

    /// Its address: `soulmcp://shop/prices`.
    pub fn uri(&self) -> String {
        format!("{SCHEME}{}", self.name.replace('.', "/"))
    }
}

/// What the addresses of resources begin with.
pub const SCHEME: &str = "soulmcp://";

impl Source {
    /// These functions, without a guide.
    pub fn new(plugin: Option<&str>, tools: impl IntoIterator<Item = Tool>) -> Self {
        Self {
            plugin: plugin.map(str::to_owned),
            tools: tools.into_iter().map(Arc::new).collect(),
            more: Arc::default(),
            guide: None,
        }
    }
}

/// A function in the register.
#[derive(Clone, Debug)]
pub struct Function {
    /// What it says about itself. The class may be another one by the settings.
    pub tool: Arc<Tool>,
    /// Its full name: `players.list`, `shop.price`.
    pub name: String,
    /// Its right: `soulmcp.fn.shop.price`.
    pub node: String,
    /// Its name for agents: `shop_price`.
    pub called: String,
    /// The plugin it comes from; `None` for ours.
    pub plugin: Option<String>,
}

impl Function {
    /// What it does, for people who are asked about it: its title, and the plugin it comes from.
    pub fn title(&self) -> String {
        /// Letters a plugin has for it.
        const MOST: usize = 100;
        let title = self.tool.title.as_deref().unwrap_or(&self.name);
        match &self.plugin {
            Some(plugin) => format!("{}, in the plugin {plugin}", line(title, MOST)),
            None => title.to_owned(),
        }
    }

    /// The group: the plugin or the first part of the name.
    pub fn group(&self) -> &str {
        self.name.split('.').next().unwrap_or_default()
    }
}

/// Why a function is left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Its name has letters that agents cannot use, or too many of them.
    Name,
    /// Another function is called the same.
    Twice,
}

/// Something that is left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    /// Its full name.
    pub name: String,
    /// The reason.
    pub why: Why,
}

/// All functions, sorted by the name agents call them.
#[derive(Clone, Debug, Default)]
pub struct Register {
    functions: Vec<Function>,
    guides: BTreeMap<String, String>,
    resources: Vec<Beside<Resource>>,
    prompts: Vec<Beside<Prompt>>,
    kinds: Vec<Beside<Kind>>,
    /// Made by the first search.
    index: OnceLock<Index>,
}

/// The group a plugin's functions belong to.
pub fn group_of(plugin: &str) -> String {
    if OUR_GROUPS.contains(&plugin) {
        format!("{plugin}-plugin")
    } else {
        plugin.to_owned()
    }
}

impl Register {
    /// Puts the functions of all sources together. The earlier source keeps a name that two
    /// want. `classes` are the classes an admin has changed, by full name.
    pub fn build(
        sources: impl IntoIterator<Item = Source>,
        classes: &BTreeMap<String, Class>,
    ) -> (Self, Vec<LeftOut>) {
        let (mut found, mut left_out) = (BTreeMap::new(), Vec::new());
        let (mut guides, mut besides) = (BTreeMap::new(), Besides::default());
        for source in sources {
            let group = source.plugin.as_deref().map(group_of);
            besides.take(group.as_deref(), &source.more, &mut left_out);
            if let (Some(group), Some(guide)) = (&group, source.guide) {
                guides.insert(group.clone(), guide);
            }
            for mut tool in source.tools {
                let name = full(group.as_deref(), &tool.name);
                let Some(called) = fitting(&name) else {
                    let why = Why::Name;
                    left_out.push(LeftOut { name, why });
                    continue;
                };
                if found.contains_key(&called) || is_door(&called) {
                    let why = Why::Twice;
                    left_out.push(LeftOut { name, why });
                    continue;
                }
                if let Some(class) = classes.get(&name) {
                    Arc::make_mut(&mut tool).class = class.clone();
                }
                let function = Function {
                    node: format!("{FUNCTION}{name}"),
                    called: called.clone(),
                    plugin: source.plugin.clone(),
                    name,
                    tool,
                };
                found.insert(called, function);
            }
        }
        let functions = found.into_values().collect();
        let index = OnceLock::new();
        let Besides {
            resources,
            prompts,
            kinds,
        } = besides;
        let register = Self {
            functions,
            guides,
            resources,
            prompts,
            kinds,
            index,
        };
        (register, left_out)
    }

    /// All functions in their order.
    pub fn functions(&self) -> &[Function] {
        &self.functions
    }

    /// All resources but the guides, ours first.
    pub fn resources(&self) -> &[Beside<Resource>] {
        &self.resources
    }

    /// All prompts, ours first.
    pub fn prompts(&self) -> &[Beside<Prompt>] {
        &self.prompts
    }

    /// All kinds of events, ours first.
    pub fn kinds(&self) -> &[Beside<Kind>] {
        &self.kinds
    }

    /// The function with this full name or name for agents.
    pub fn find(&self, name: &str) -> Option<&Function> {
        let mut functions = self.functions.iter();
        functions.find(|function| function.name == name || function.called == name)
    }

    /// Where the words of all functions stand.
    pub(crate) fn index(&self) -> &Index {
        self.index.get_or_init(|| Index::of(&self.functions))
    }

    /// How the functions of each group work together that says so.
    pub fn guides(&self) -> impl Iterator<Item = (&str, &str)> {
        let guides = self.guides.iter();
        guides.map(|(group, guide)| (group.as_str(), guide.as_str()))
    }

    /// How the functions of a group work together, if its plugin says so.
    pub fn guide(&self, group: &str) -> Option<&str> {
        self.guides.get(group).map(String::as_str)
    }
}

/// What the sources offer beside functions, while it is put together.
#[derive(Default)]
struct Besides {
    resources: Vec<Beside<Resource>>,
    prompts: Vec<Beside<Prompt>>,
    kinds: Vec<Beside<Kind>>,
}

impl Besides {
    fn take(&mut self, group: Option<&str>, more: &More, left_out: &mut Vec<LeftOut>) {
        for one in &more.resources {
            let needs = std::slice::from_ref(&one.function);
            add(
                &mut self.resources,
                group,
                (one, &one.name, needs),
                left_out,
            );
        }
        for one in &more.prompts {
            add(
                &mut self.prompts,
                group,
                (one, &one.name, &one.needs),
                left_out,
            );
        }
        for one in &more.kinds {
            let needs = std::slice::from_ref(&one.function);
            add(&mut self.kinds, group, (one, &one.name, needs), left_out);
        }
    }
}

fn add<T: Clone>(
    all: &mut Vec<Beside<T>>,
    group: Option<&str>,
    (what, name, needs): (&T, &str, &[String]),
    left_out: &mut Vec<LeftOut>,
) {
    let name = full(group, name);
    let called = fitting(&name);
    let is_twice = |called: &str| all.iter().any(|one| one.called() == called);
    let why = match &called {
        None => Some(Why::Name),
        Some(called) => is_twice(called).then_some(Why::Twice),
    };
    if let Some(why) = why {
        return left_out.push(LeftOut { name, why });
    }
    all.push(Beside {
        what: what.clone(),
        name,
        needs: needs.iter().map(|name| full(group, name)).collect(),
    });
}

/// The name of something of a group, or of ours.
fn full(group: Option<&str>, name: &str) -> String {
    group.map_or_else(|| name.to_owned(), |group| format!("{group}.{name}"))
}

/// The name agents call something with this full name.
pub fn called(name: &str) -> String {
    name.replace(['.', '-'], "_")
}

/// The name for agents; `None` if it cannot be one.
fn fitting(name: &str) -> Option<String> {
    let valid = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    let fits = !name.is_empty() && name.len() <= MOST_LETTERS && name.chars().all(valid);
    fits.then(|| called(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(plugin: Option<&str>, names: &[&str]) -> Source {
        let tool = |name: &&str| Tool::danger(*name, "It does.");
        Source::new(plugin, names.iter().map(tool))
    }

    #[test]
    fn names_of_plugins_never_meet_ours() {
        let sources = [
            source(None, &["players.list", "me"]),
            source(Some("players"), &["list"]),
            source(Some("shop"), &["price", "give-all"]),
            source(Some("shop-give"), &["all"]),
        ];
        let classes = BTreeMap::from([("shop.price".to_owned(), Class::Read)]);
        let (register, left_out) = Register::build(sources, &classes);
        let names: Vec<_> = register
            .functions()
            .iter()
            .map(|f| f.called.as_str())
            .collect();
        let expected = [
            "me",
            "players_list",
            "players_plugin_list",
            "shop_give_all",
            "shop_price",
        ];
        assert_eq!(names, expected);
        assert_eq!(register.find("shop.price").unwrap().tool.class, Class::Read);
        assert_eq!(
            register.find("shop_price").unwrap().node,
            "soulmcp.fn.shop.price"
        );
        assert_eq!(
            register.find("players-plugin.list").unwrap().group(),
            "players-plugin"
        );
        let (name, why) = ("shop-give.all".to_owned(), Why::Twice);
        assert_eq!(left_out, [LeftOut { name, why }]);
    }

    #[test]
    fn a_name_agents_cannot_use_is_left_out() {
        let long = "x".repeat(60);
        let (register, left_out) = Register::build(
            [source(Some("shop"), &["a b", "é", &long, "ok"])],
            &BTreeMap::new(),
        );
        assert_eq!(register.functions().len(), 1);
        assert!(left_out.len() == 3 && left_out.iter().all(|one| one.why == Why::Name));
    }
}
