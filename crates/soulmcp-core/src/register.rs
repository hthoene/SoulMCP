//! All functions there are, ours and those of other plugins, in one form.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use soulkit_api::tools::{Class, Tool};

use crate::doors::is_door;
use crate::hide::line;
use crate::node::FUNCTION;
use crate::search::Index;

/// The names of our groups. A plugin that is called like one of them gets another group.
pub const OUR_GROUPS: [&str; 25] = [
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
    /// How its functions work together.
    pub guide: Option<String>,
}

impl Source {
    /// These functions, without a guide.
    pub fn new(plugin: Option<&str>, tools: impl IntoIterator<Item = Tool>) -> Self {
        Self {
            plugin: plugin.map(str::to_owned),
            tools: tools.into_iter().map(Arc::new).collect(),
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

/// A function that is left out.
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
        let mut guides = BTreeMap::new();
        for source in sources {
            let group = source.plugin.as_deref().map(group_of);
            if let (Some(group), Some(guide)) = (&group, source.guide) {
                guides.insert(group.clone(), guide);
            }
            for mut tool in source.tools {
                let name = match &group {
                    Some(group) => format!("{group}.{}", tool.name),
                    None => tool.name.clone(),
                };
                let Some(called) = called(&name) else {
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
        let register = Self {
            functions,
            guides,
            index,
        };
        (register, left_out)
    }

    /// All functions in their order.
    pub fn functions(&self) -> &[Function] {
        &self.functions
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

    /// How the functions of a group work together, if its plugin says so.
    pub fn guide(&self, group: &str) -> Option<&str> {
        self.guides.get(group).map(String::as_str)
    }
}

/// The name for agents; `None` if it cannot be one.
fn called(name: &str) -> Option<String> {
    let valid = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    let fits = !name.is_empty() && name.len() <= MOST_LETTERS && name.chars().all(valid);
    fits.then(|| name.replace(['.', '-'], "_"))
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
