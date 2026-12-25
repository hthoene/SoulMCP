//! Pages of other plugins, `<plugin>:panel`: their settings and what they hold, such as regions and
//! the items of a shop. What a key sees and may do there is in [`soulmcp_core::pages`].

mod about;
mod apply;
mod change;
mod follow;
mod list;
mod options;
mod press;
mod read;
mod saved;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLock};

use serde_json::Value;
use soulkit_api::Fault;
use soulkit_api::panel::{
    Asked, Asks, Description, Holds, PageInfo, Person, Read as Ask, Reader, Values,
};
use soulkit_api::tools::json;
use soulkit_server::worlds;
use soulmcp_core::gate::Call;
use soulmcp_core::hide::{self, HIDDEN};
use soulmcp_core::pages::{Eyes, OWN, Site, To, fields_of, node, worldly};
use soulmcp_core::register::Function;
use soulmcp_core::told::Stop;
use soulmcp_core::view::View;

use super::Entry;
use super::places;
use crate::foreign::pages::{Offers, Owners};

pub use apply::{KIND, check_back, take_back};

pub const GROUP: &[Entry] = &[
    Entry::of::<list::List>(),
    Entry::of::<about::About>(),
    Entry::of::<read::Read>(),
    Entry::of::<options::Options>(),
    Entry::of::<change::Change>(),
    Entry::of::<press::Press>(),
    Entry::of::<saved::Saved>(),
];

/// Letters of what a plugin says about a mistake.
const MOST: usize = 500;

static OWNERS: RwLock<Option<Arc<dyn Owners>>> = RwLock::new(None);

/// Takes the way to the plugins once there is a server, and ends all waiting there at the end.
pub fn use_owners(owners: Option<Arc<dyn Owners>>) {
    let mut own = OWNERS.write().unwrap_or_else(PoisonError::into_inner);
    let before = std::mem::replace(&mut *own, owners);
    drop(own);
    if let Some(before) = before {
        before.close();
    }
}

fn owners() -> Option<Arc<dyn Owners>> {
    OWNERS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// What a plugin says went wrong, in one line.
fn why(plugin: &str, fault: &Fault) -> String {
    match fault {
        Fault::Refused(refused) => {
            format!(
                "The plugin {plugin} says: {}",
                hide::line(&refused.to_string(), MOST)
            )
        }
        other => format!(
            "The plugin {plugin} gives no answer: {}",
            hide::line(&other.to_string(), MOST)
        ),
    }
}

/// The same as the end of a call that only wanted to read.
fn stop(plugin: &str, fault: &Fault) -> Stop {
    match fault {
        Fault::Failed(_) => Stop::Failed(why(plugin, fault)),
        _ => Stop::Refused(why(plugin, fault)),
    }
}

/// Asks plugins for an agent, on any thread.
#[derive(Clone)]
struct Asker<'a> {
    owners: Arc<dyn Owners>,
    view: &'a View,
}

impl Asker<'_> {
    fn may(&self, to: To, plugin: &str, page: &str) -> bool {
        self.view.rights.may_page(&node(to, plugin, page))
    }

    fn reader(&self, plugin: &str) -> Reader<'static> {
        reader(&self.owners, plugin, agent(self.view))
    }

    /// What a plugin has, and which of it the key may see.
    fn describe(&self, plugin: &str) -> Result<Description, Fault> {
        let mut all = self.reader(plugin).describe()?;
        all.pages
            .retain(|page| page.needs_to_see.is_empty() && self.may(To::Read, plugin, &page.id));
        Ok(all)
    }

    fn site(&self, plugin: &str, info: PageInfo) -> Result<Site, Fault> {
        let text = self.reader(plugin).page(&info.id)?;
        Ok(Site::new(plugin, info, text))
    }
}

/// Where a call meets the plugins with pages.
struct Desk<'a> {
    call: &'a Call<'a>,
    owners: Arc<dyn Owners>,
    asker: Asker<'a>,
    /// Worlds that were looked for: the id, if the key may touch it.
    worlds: RefCell<BTreeMap<String, Option<String>>>,
}

impl<'a> Desk<'a> {
    fn open(call: &'a Call<'a>) -> Result<Self, Stop> {
        let owners = owners().ok_or_else(|| Stop::refused("SoulMCP is stopping."))?;
        let worlds = RefCell::default();
        let asker = Asker {
            owners: Arc::clone(&owners),
            view: call.view,
        };
        Ok(Self {
            call,
            owners,
            asker,
            worlds,
        })
    }

    /// All plugins whose pages a key can have at all.
    fn offers(&self) -> Vec<Offers> {
        let mut offers = self.owners.offers();
        offers.retain(|offers| {
            !OWN.contains(&offers.plugin.as_str()) && self.call.counts(&offers.plugin)
        });
        offers
    }

    fn may(&self, to: To, plugin: &str, page: &str) -> bool {
        self.asker.may(to, plugin, page)
    }

    fn offer(&self, plugin: &str) -> Result<Offers, Stop> {
        let offers = self.offers();
        let found = offers.iter().find(|offers| offers.plugin == plugin);
        let offers = found.cloned().ok_or_else(|| {
            let names: Vec<_> = offers.iter().map(|offers| offers.plugin.as_str()).collect();
            Stop::Refused(if names.is_empty() {
                "No plugin has pages for you.".to_owned()
            } else {
                format!(
                    "The plugin {} has no pages for you. There is: {}.",
                    hide::line(plugin, 64),
                    names.join(", ")
                )
            })
        })?;
        if !offers.is_readable() {
            return Err(Stop::Refused(unreadable(&offers)));
        }
        Ok(offers)
    }

    /// Asks a plugin, as this agent.
    fn reader(&self, plugin: &str) -> Reader<'static> {
        self.asker.reader(plugin)
    }

    /// A page of a plugin. One the key may not see does not exist.
    fn site(&self, plugin: &str, page: &str) -> Result<Site, Stop> {
        self.offer(plugin)?;
        let all = self
            .asker
            .describe(plugin)
            .map_err(|fault| stop(plugin, &fault))?;
        let info = find(&all, page).map_err(Stop::Refused)?;
        let site = self.asker.site(plugin, info);
        site.map_err(|fault| stop(plugin, &fault))
    }

    /// The id of a world by its id or its name, if the key may touch it.
    fn world(&self, name: &str) -> Option<String> {
        if let Some(known) = self.worlds.borrow().get(name) {
            return known.clone();
        }
        let id = if let Ok((world, _)) = places::find(self.call, Some(name)) {
            world.dimension().ok()
        } else {
            // One that is not loaded: only the plugin knows it. An id does not say the name that
            // rights go by.
            let rights = &self.call.view.rights;
            let may = rights.may_touch_all() || !name.contains(':') && rights.may_touch(name);
            (may && worlds::find(name).is_none()).then(|| name.to_owned())
        };
        self.worlds.borrow_mut().insert(name.to_owned(), id.clone());
        id
    }

    fn eyes<'b>(&self, world: &'b dyn Fn(&str) -> Option<String>) -> Eyes<'b> {
        Eyes::new(self.call.view, world)
    }

    /// The values of a page or of an object, only some if `paths` are named. What lies in a world
    /// that the key may not touch does not exist.
    fn values(
        &self,
        site: &Site,
        object: Option<&str>,
        paths: Option<Vec<String>>,
    ) -> Result<Values, Stop> {
        let is_fine = object.is_some() == site.has_objects();
        is_fine.then_some(()).ok_or_else(|| {
            Stop::Refused(if site.has_objects() {
                format!("The page {} needs the name of an object.", site.info.id)
            } else {
                format!("The page {} has no objects.", site.info.id)
            })
        })?;
        let reader = self.reader(&site.plugin);
        let failed = |fault: Fault| stop(&site.plugin, &fault);
        let values = match paths {
            None => reader.read_all(&site.info.id, object).map_err(failed)?,
            Some(paths) => {
                let mut ask = Ask::new(&*site.info.id, object);
                let all = paths.into_iter().chain(worldly(site));
                let mut all: Vec<_> = all.collect();
                all.sort();
                all.dedup();
                ask.paths = Some(all);
                let mut values = reader.read(ask.clone()).map_err(failed)?;
                while let Some(next) = values.next.take() {
                    ask.after = Some(next);
                    let more = reader.read(ask.clone()).map_err(failed)?;
                    let is_new = more.next != ask.after;
                    values.values.extend(more.values);
                    values.next = more.next.filter(|_| is_new);
                }
                values
            }
        };
        let world = |name: &str| self.world(name);
        if self.eyes(&world).finds(site, &values.values) {
            return Ok(values);
        }
        Err(Stop::Refused(why(
            &site.plugin,
            &soulkit_api::Refused::not_found(object.unwrap_or_default()).into(),
        )))
    }
}

/// How an agent is told to a plugin.
fn agent(view: &View) -> Person {
    let mut person = Person::new(Asks::Agent);
    person.name = Some(view.key.name.clone());
    person
}

fn reader(owners: &Arc<dyn Owners>, plugin: &str, person: Person) -> Reader<'static> {
    let (owners, plugin) = (Arc::clone(owners), plugin.to_owned());
    let ask = move |function: &str, request| owners.ask(&plugin, function, request);
    Reader::new(ask, Asked::by(person))
}

/// The page with this name.
fn find(all: &Description, page: &str) -> Result<PageInfo, String> {
    if let Some(info) = all.pages.iter().find(|info| info.id == page) {
        return Ok(info.clone());
    }
    let was = |info: &&PageInfo| info.was.iter().any(|was| was == page);
    let page = hide::line(page, 64);
    if let Some(now) = all.pages.iter().find(was) {
        return Err(format!("The page {page} is called {} now.", now.id));
    }
    if let Some(why) = all.gone.get(&page) {
        return Err(format!("The page {page} is gone: {why}"));
    }
    let names: Vec<_> = all.pages.iter().map(|info| info.id.as_str()).collect();
    Err(format!(
        "There is no page {page} for you. There is: {}.",
        names.join(", ")
    ))
}

fn unreadable(offers: &Offers) -> String {
    let (major, minor) = offers.version;
    format!(
        "The pages of {} are of version {major}.{minor}, which this version of SoulMCP cannot read.",
        offers.plugin
    )
}

/// Whether a page has things that come and go.
fn has_objects(info: &PageInfo) -> bool {
    info.kind == Holds::Objects
}

/// Whether all words of a search are in one of these texts or another.
fn matches(search: &str, texts: &[&str]) -> bool {
    let texts: Vec<_> = texts.iter().map(|text| text.to_lowercase()).collect();
    let search = search.to_lowercase();
    let mut words = search.split_whitespace();
    words.all(|word| texts.iter().any(|text| text.contains(word)))
}

/// The input of a call without the secrets in it, which only the page knows. Without an answer of the
/// plugin all values are hidden.
pub fn shown(function: &Function, input: &Value) -> Option<Value> {
    if function.plugin.is_some() || !matches!(&*function.tool.name, "pages.change" | "pages.press")
    {
        return None;
    }
    let text = |value: &Value, name: &str| value[name].as_str().unwrap_or_default().to_owned();
    let plugin = text(input, "plugin");
    let mut sites: BTreeMap<String, Option<Site>> = BTreeMap::new();
    let mut site = |page: String| {
        let new = || {
            let owners = owners()?;
            let is_there = |offers: &Offers| offers.plugin == plugin && offers.is_readable();
            if OWN.contains(&&*plugin) || !owners.offers().iter().any(is_there) {
                return None;
            }
            let reader = reader(&owners, &plugin, Person::new(Asks::Agent));
            let info = reader.describe().ok()?.pages;
            let info = info.into_iter().find(|info| info.id == page)?;
            Some(Site::new(&plugin, info, reader.page(&page).ok()?))
        };
        sites.entry(page.clone()).or_insert_with(new).clone()
    };
    let mut bare = input.clone();
    if &*function.tool.name == "pages.press" {
        let site = site(text(input, "page"));
        let button = site
            .as_ref()
            .and_then(|site| site.button(input["button"].as_str()?));
        let fields = button.map(fields_of).unwrap_or_default();
        let is_open = |path: &str| {
            let mut fields = fields.iter();
            fields.any(|field| field.block.path() == Some(path) && !field.is_secret())
        };
        hide_values(&mut bare["values"], &is_open);
        return Some(bare);
    }
    let changes = bare["changes"].as_array_mut()?;
    for change in changes {
        let site = site(text(change, "page"));
        let is_open = |path: &str| site.as_ref().is_some_and(|site| !site.is_secret(path));
        for part in ["set", "unset", "add", "take", "make"] {
            if change.get(part).is_some() {
                hide_values(&mut change[part], &is_open);
            }
        }
    }
    Some(bare)
}

fn hide_values(values: &mut Value, is_open: &dyn Fn(&str) -> bool) {
    match values {
        Value::Object(fields) => {
            for (path, value) in fields {
                if !is_open(path) {
                    *value = HIDDEN.into();
                }
            }
        }
        Value::Null => {}
        // Not what it should be, so nobody knows what is in it.
        other => *other = HIDDEN.into(),
    }
}

/// A value for a sentence.
fn told(value: &soulkit_api::sdk::calls::Data) -> String {
    hide::line(&json::from_data(value.clone()).to_string(), 200)
}
