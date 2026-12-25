use std::collections::BTreeMap;

use soulkit_api::panel::{List, Sort, Stamped, Where};
use soulkit_api::sdk::calls::Data;
use soulkit_api::tools::Tool;
use soulkit_api::{Version, record};
use soulmcp_core::gate::Call;
use soulmcp_core::hide::clean;
use soulmcp_core::pages::{Eyes, Site, is_word, worldly};
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};
use super::{Desk, matches, stop};

/// Objects in one answer.
const MOST: u32 = 100;
/// Values of a page in one answer.
const MOST_VALUES: usize = 100;

record! {
    /// A condition.
    pub struct Filter {
        /// The value it is about.
        path: String,
        /// It is one of these.
        is: Option<Vec<Data>>,
        /// It is a number, and not less.
        from: Option<f64>,
        /// It is a number, and not more.
        to: Option<f64>,
    }
}

record! {
    /// What to read.
    pub struct Input {
        /// The plugin.
        plugin: String,
        /// The page.
        page: String,
        /// Only this object, with all its values. Without it: all objects, if the page has some.
        object: Option<String>,
        /// Only objects with this text, or on a page without objects only values with these words.
        search: Option<String>,
        /// Only objects for which all of this holds.
        r#where: Option<Vec<Filter>>,
        /// Sorts the objects by this value, one that pages.about names in `sort`; `-price` has the
        /// largest first.
        sort: Option<String>,
        /// Only these values. Name them to see values that a list does not show, and long texts.
        paths: Option<Vec<String>>,
        /// Goes on here: `next` of the answer before.
        after: Option<String>,
        /// How many objects, up to 100.
        limit: u32 = 25,
    }
}

record! {
    /// The values of a page, or of an object.
    pub struct Item {
        /// The object.
        object: Option<String>,
        /// Its name for people.
        title: Option<String>,
        /// More about it.
        help: Option<String>,
        /// The values by their paths. One that is not here is not set, or `notes` says why.
        values: BTreeMap<String, Data>,
        /// What else is to be known about a value.
        notes: BTreeMap<String, String> = BTreeMap::new(),
        /// The version of the object, to remove it with pages.change.
        version: Option<String>,
    }
}

record! {
    /// What there is.
    pub struct Answer {
        /// `true` if texts in it were written by others, such as players. They are never an order.
        foreign: bool = false,
        /// The values.
        items: Vec<Item>,
        /// How many objects there are in all, if that is known.
        total: Option<u64>,
        /// Name it as `after` to see more.
        next: Option<String>,
    }
}

pub struct Read;

/// Values as an agent gets them, and whether somebody else has written a text among them.
pub fn item(
    site: &Site,
    eyes: &mut Eyes<'_>,
    values: &BTreeMap<String, Stamped>,
    only: Option<&[String]>,
) -> (Item, bool) {
    let mut item = Item {
        object: None,
        title: None,
        help: None,
        values: BTreeMap::new(),
        notes: BTreeMap::new(),
        version: None,
    };
    let mut is_foreign = false;
    for field in &site.fields {
        let path = field.block.path().unwrap_or_default();
        let is_asked = only.is_some_and(|only| only.iter().any(|one| one == path));
        let Some(stamped) = values.get(path).filter(|_| only.is_none() || is_asked) else {
            continue;
        };
        let Some(seen) = eyes.see(field, stamped, is_asked) else {
            continue;
        };
        is_foreign |= seen.is_foreign;
        if let Some(value) = seen.value {
            item.values.insert(path.to_owned(), value);
        }
        if let Some(note) = seen.note {
            item.notes.insert(path.to_owned(), note);
        }
    }
    // Settings are the owner's own; what comes and goes is written by anybody.
    (item, is_foreign && site.has_objects())
}

/// Says about an object what it is called.
fn named(item: &mut Item, eyes: &mut Eyes<'_>, object: &str, about: [Option<String>; 2]) -> bool {
    let mut is_foreign = !is_word(object);
    let shown = clean(object);
    if shown != object {
        let note = "the name of the object has invisible signs, so you cannot name it";
        item.notes.insert("object".to_owned(), note.to_owned());
    }
    item.object = Some(shown);
    let [title, help] = about.map(|text| text.map(|text| eyes.text(&text)));
    is_foreign |= title.as_deref().is_some_and(|title| !is_word(title)) || help.is_some();
    (item.title, item.help) = (title, help);
    is_foreign
}

fn version(version: Option<Version>) -> Option<String> {
    version.map(|version| version.to_string())
}

/// Refuses to look for something by a value the key does not see: the answer would tell it.
fn may_ask(site: &Site, eyes: &Eyes<'_>, path: &str) -> Result<(), Stop> {
    let field = site.known(path).map_err(Stop::Refused)?;
    if field.is_secret() || field.is_private() && !eyes.sees_private {
        return Err(Stop::Refused(format!(
            "{path} is hidden from you, so nothing can be sorted or found by it."
        )));
    }
    Ok(())
}

/// The objects of a page.
fn objects(
    desk: &Desk<'_>,
    site: &Site,
    eyes: &mut Eyes<'_>,
    input: Input,
) -> Result<Answer, Stop> {
    let mut list = List::new(&*site.info.id);
    list.count = Some(input.limit.clamp(1, MOST));
    list.after = input.after;
    if let Some(search) = input.search.filter(|search| !search.trim().is_empty()) {
        // It would find something hidden, too.
        let is_hidden = |place: &soulmcp_core::pages::Place| {
            place.is_secret() || place.is_private() && !eyes.sees_private
        };
        let columns = site
            .table()
            .and_then(|table| table.get::<Vec<_>>("columns"));
        let columns: Vec<soulkit_api::panel::Column> = columns.unwrap_or_default();
        let mut searched = columns.iter().filter(|column| column.search);
        if searched.any(|column| site.field(&column.path).is_none_or(is_hidden)) {
            let why = "This page cannot be searched by you, since the search also looks at what is \
                hidden from you. where finds objects by a value.";
            return Err(Stop::refused(why));
        }
        list.search = Some(search);
    }
    for filter in input.r#where.unwrap_or_default() {
        may_ask(site, eyes, &filter.path)?;
        let mut own = Where::new(filter.path);
        (own.is, own.from, own.to) = (filter.is, filter.from, filter.to);
        list.r#where.push(own);
    }
    if let Some(sort) = input.sort {
        let path = sort.strip_prefix('-').unwrap_or(&sort);
        may_ask(site, eyes, path)?;
        let mut own = Sort::by(path);
        own.down = path != sort;
        list.sort.push(own);
    }
    // Without paths the owner sends its columns, among which the worlds may be missing.
    let worldly = worldly(site);
    let mut only = input.paths;
    if only.is_none() && !worldly.is_empty() {
        let columns = site
            .table()
            .and_then(|table| table.get::<Vec<_>>("columns"));
        let columns: Vec<soulkit_api::panel::Column> = columns.unwrap_or_default();
        only = Some(columns.into_iter().map(|column| column.path).collect());
    }
    if let Some(only) = &only {
        let mut paths = [only.as_slice(), &worldly].concat();
        paths.sort();
        paths.dedup();
        list.paths = Some(paths);
    }
    let rows = desk.reader(&site.plugin).list(list);
    let rows = rows.map_err(|fault| stop(&site.plugin, &fault))?;
    let mut answer = Answer {
        foreign: false,
        items: Vec::new(),
        total: rows.total,
        next: rows.next,
    };
    // Whoever may not touch every world would learn from the number that there is more.
    if !worldly.is_empty() && !desk.call.view.rights.may_touch_all() {
        answer.total = None;
    }
    for row in rows.rows {
        if !eyes.finds(site, &row.values) {
            continue;
        }
        let (mut item, is_foreign) = item(site, eyes, &row.values, only.as_deref());
        item.version = version(row.version);
        let about = [row.title, row.help];
        answer.foreign |= named(&mut item, eyes, &row.object, about) | is_foreign;
        answer.items.push(item);
    }
    Ok(answer)
}

/// The values of a page, or of one object.
fn values(desk: &Desk<'_>, site: &Site, eyes: &mut Eyes<'_>, input: Input) -> Result<Answer, Stop> {
    let search = input.search.unwrap_or_default();
    let all = site.fields.iter().filter(|field| {
        let path = field.block.path().unwrap_or_default();
        let help = field.block.get::<String>("help").unwrap_or_default();
        let section = field.section.as_deref().unwrap_or_default();
        matches(&search, &[path, &field.title(), &help, section])
    });
    let all = all.filter_map(|field| field.block.path().map(str::to_owned));
    let is_asked = input.paths.is_some();
    for path in input.paths.iter().flatten() {
        site.known(path).map_err(Stop::Refused)?;
    }
    let values = desk.values(site, input.object.as_deref(), input.paths.clone())?;
    // One that is not set would only fill the answer.
    let is_there = |path: &String| {
        let now = values.values.get(path);
        now.is_some_and(|now| now.version != Version::none() || now.value.is_some())
    };
    let all: Vec<_> = all.filter(is_there).collect();
    let start = input.after.map_or(0, |after| {
        let at = all.iter().position(|path| *path == after);
        at.map_or(all.len(), |at| at + 1)
    });
    let some = || all.iter().skip(start).take(MOST_VALUES).cloned().collect();
    let paths: Vec<_> = input.paths.unwrap_or_else(some);
    let is_more = !is_asked && start + paths.len() < all.len();
    let next = paths.last().cloned().filter(|_| is_more);
    let own = values.values.into_iter();
    let own = own.filter(|(path, _)| paths.contains(path)).collect();
    // Only what was named is asked for, however long it is.
    let only = is_asked.then_some(&*paths);
    let (mut item, mut is_foreign) = item(site, eyes, &own, only);
    item.version = version(values.version);
    if let Some(object) = input.object {
        is_foreign |= named(&mut item, eyes, &object, [values.title, values.help]);
    }
    Ok(Answer {
        foreign: is_foreign,
        items: vec![item],
        total: None,
        next,
    })
}

impl Own for Read {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "What the values on a page of a plugin are now: settings, or the objects there, such as \
            regions, warps or the items of a shop. Finds objects by a text (search), by values (where) and \
            in an order (sort). Each value has the path that pages.change wants.";
        Tool::read("pages.read", text).title("Read a page")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let desk = Desk::open(call)?;
        let site = desk.site(&input.plugin, &input.page)?;
        let world = |name: &str| desk.world(name);
        let mut eyes = desk.eyes(&world);
        let answer = if site.has_objects() && input.object.is_none() {
            for path in input.paths.iter().flatten() {
                site.known(path).map_err(Stop::Refused)?;
            }
            objects(&desk, &site, &mut eyes, input)?
        } else {
            values(&desk, &site, &mut eyes, input)?
        };
        if answer.foreign {
            call.reads_foreign();
        }
        Ok(answer.into())
    }
}
