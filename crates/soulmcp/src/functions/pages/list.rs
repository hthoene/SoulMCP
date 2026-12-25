use std::thread;

use soulkit_api::panel::{PageInfo, Verb};
use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::hide::line;
use soulmcp_core::pages::{Site, To};
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};
use super::{Asker, Desk, has_objects, matches, unreadable, why};
use crate::foreign::pages::Offers;

/// Settings named for each page that a search has found.
const MOST_VALUES: usize = 10;

record! {
    /// Which pages; without anything all.
    pub struct Input {
        /// Only those of this plugin.
        plugin: Option<String>,
        /// Only those with these words in their title, or in a setting or a value on them: `radius`.
        search: Option<String>,
    }
}

record! {
    /// A page.
    pub struct Found {
        /// The plugin.
        plugin: String,
        /// Its name for the other functions.
        page: String,
        /// Its name for people.
        title: String,
        /// What it is about.
        help: Option<String>,
        /// `values`, such as settings, or `objects`, such as regions, each with values of its own.
        holds: String,
        /// What you can do there: `change`, `make`, `remove`.
        can: Vec<String>,
        /// The paths of the values the search has found on it.
        values: Vec<String> = Vec::new(),
    }
}

record! {
    /// The pages for you.
    pub struct Answer {
        /// The pages.
        pages: Vec<Found>,
        /// Plugins whose pages cannot be read, and why.
        notes: Vec<String> = Vec::new(),
    }
}

pub struct List;

/// What the key can do on a page.
fn can(desk: &Asker<'_>, plugin: &str, info: &PageInfo) -> Vec<String> {
    let is_open = info.needs_to_change.is_empty() && desk.may(To::Change, plugin, &info.id);
    let all = [
        (Verb::Change, "change"),
        (Verb::Make, "make"),
        (Verb::Remove, "remove"),
    ];
    let all = all
        .into_iter()
        .filter(|(verb, _)| is_open && info.allows(verb));
    all.map(|(_, word)| word.to_owned()).collect()
}

/// The values of a page with these words.
fn found(site: &Site, search: &str) -> Vec<String> {
    let fields = site.fields.iter().filter(|field| {
        let help = field.block.get::<String>("help").unwrap_or_default();
        let path = field.block.path().unwrap_or_default();
        matches(search, &[path, &field.title(), &help])
    });
    let paths = fields.filter_map(|field| field.block.path().map(str::to_owned));
    paths.take(MOST_VALUES).collect()
}

/// The pages of one plugin.
fn pages(desk: &Asker<'_>, offers: &Offers, search: Option<&str>) -> (Vec<Found>, Option<String>) {
    let plugin = &offers.plugin;
    if !offers.is_readable() {
        return (Vec::new(), Some(unreadable(offers)));
    }
    let all = match desk.describe(plugin) {
        Ok(all) => all,
        Err(fault) => return (Vec::new(), Some(why(plugin, &fault))),
    };
    let mut pages = Vec::new();
    let mut note = None;
    for info in all.pages {
        let mut values = Vec::new();
        if let Some(search) = search {
            let help = info.help.clone().unwrap_or_default();
            let is_it = matches(search, &[plugin, &info.id, &info.title, &help]);
            // A plugin that does not answer once is not asked again.
            if note.is_none() {
                match desk.site(plugin, info.clone()) {
                    Ok(site) => values = found(&site, search),
                    Err(fault) => note = Some(why(plugin, &fault)),
                }
            }
            if !is_it && values.is_empty() {
                continue;
            }
        }
        pages.push(Found {
            plugin: plugin.clone(),
            can: can(desk, plugin, &info),
            holds: if has_objects(&info) {
                "objects"
            } else {
                "values"
            }
            .to_owned(),
            title: line(&info.title, 200),
            help: info.help.map(|help| line(&help, 500)),
            page: info.id,
            values,
        });
    }
    (pages, note)
}

impl Own for List {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "The pages for settings and contents besides those of the \
            game: protected regions, items and prices of a shop, limits, messages. Begin here to look at or \
            change something like that, then pages.about.";
        Tool::read("pages.list", text).title("Pages")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let desk = Desk::open(call)?;
        let mut offers = match &input.plugin {
            Some(plugin) => vec![desk.offer(plugin)?],
            None => desk.offers(),
        };
        offers.sort_by(|a, b| a.plugin.cmp(&b.plugin));
        let search = input
            .search
            .as_deref()
            .filter(|search| !search.trim().is_empty());
        // Side by side, so that one that is slow holds up nobody but itself.
        let all: Vec<_> = thread::scope(|scope| {
            let asker = &desk.asker;
            let ask = |offers| scope.spawn(move || pages(asker, offers, search));
            let threads: Vec<_> = offers.iter().map(ask).collect();
            let ends = threads.into_iter().filter_map(|thread| thread.join().ok());
            ends.collect()
        });
        let mut answer = Answer {
            pages: Vec::new(),
            notes: Vec::new(),
        };
        for (pages, note) in all {
            answer.pages.extend(pages);
            answer.notes.extend(note);
        }
        Ok(answer.into())
    }
}
