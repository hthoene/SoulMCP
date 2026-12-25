use soulkit_api::panel::{Block, Column, Counts, Mark, Sequence, Verb};
use soulkit_api::record;
use soulkit_api::sdk::calls::Data;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::hide::line;
use soulmcp_core::pages::{Place, Site, To, closed, fields_of, later, words};
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};
use super::{Desk, matches};

/// Values in one answer.
const MOST: usize = 40;

record! {
    /// Which page.
    pub struct Input {
        /// The plugin.
        plugin: String,
        /// The page, as pages.list names it.
        page: String,
        /// Only values with these words in their path, title or help.
        search: Option<String>,
        /// Goes on after this path: `next` of the answer before.
        after: Option<String>,
    }
}

record! {
    /// A value.
    pub struct Field {
        /// Its name for the other functions.
        path: String,
        /// Its name for people.
        title: String,
        /// What it does.
        help: Option<String>,
        /// Where it stands on the page.
        section: Option<String>,
        /// What it may be.
        takes: String,
        /// What it counts, such as `seconds`.
        unit: Option<String>,
        /// What it is if nobody has set it.
        default: Option<Data>,
        /// The value that means "nothing" or "no limit".
        none: Option<Data>,
        /// It need not be there: `unset` takes it away.
        optional: bool = false,
        /// pages.options proposes values.
        options: bool = false,
        /// Why you cannot change it.
        closed: Option<String>,
        /// It can give power over the server, so a person is asked first.
        asks: bool = false,
        /// It is a password or the like: you see only whether there is one.
        secret: bool = false,
        /// When a change counts, if not at once.
        counts: Option<String>,
    }
}

record! {
    /// Something to press, with pages.press.
    pub struct Button {
        /// Its name.
        id: String,
        /// What happens.
        title: String,
        /// More about it.
        help: Option<String>,
        /// What it asks for first.
        values: Option<Vec<Field>>,
        /// Why you cannot press it.
        closed: Option<String>,
        /// A person is asked first.
        asks: bool = false,
    }
}

record! {
    /// What a page is made of.
    pub struct Answer {
        /// Its name for people.
        title: String,
        /// What it is about.
        help: Option<String>,
        /// What the plugin says on it.
        texts: Vec<String> = Vec::new(),
        /// Whether it has objects, each with the values below.
        has_objects: bool,
        /// What you can do: `change`, `make`, `remove`.
        can: Vec<String>,
        /// The values.
        values: Vec<Field>,
        /// How many values fit the search or are on the page.
        total: u32,
        /// Name it as `after` to see more.
        next: Option<String>,
        /// What pages.read can sort the objects by.
        sort: Vec<String> = Vec::new(),
        /// What the objects have an order of their own by, if they have one: this number.
        order: Option<String>,
        /// What it means to remove an object.
        removal: Option<String>,
        /// What can be pressed.
        buttons: Option<Vec<Button>>,
    }
}

pub struct About;

fn text(block: &Block, name: &str) -> Option<String> {
    block.get::<String>(name).map(|text| line(&text, 500))
}

fn some<T>(all: Vec<T>) -> Option<Vec<T>> {
    (!all.is_empty()).then_some(all)
}

/// A value as an agent reads about it.
fn field(place: &Place) -> Field {
    let block = &place.block;
    let is_secret = place.is_secret();
    let counts = block.get::<Counts>("counts");
    Field {
        path: block.path().unwrap_or_default().to_owned(),
        title: line(&place.title(), 200),
        help: text(block, "help"),
        section: place.section.as_deref().map(|section| line(section, 200)),
        takes: block
            .shape()
            .map_or_else(String::new, |shape| words(&shape)),
        unit: text(block, "unit"),
        default: block
            .fields()
            .get("default")
            .filter(|_| !is_secret)
            .cloned(),
        none: block.fields().get("none").cloned(),
        optional: block.is_optional(),
        options: block.get::<bool>("options") == Some(true),
        closed: closed(place).map(str::to_owned),
        asks: block.power() == Mark::Power,
        secret: is_secret,
        counts: counts.as_ref().and_then(later).map(str::to_owned),
    }
}

fn button(place: &Place) -> Button {
    let block = &place.block;
    Button {
        id: block.id().to_owned(),
        title: line(&place.title(), 200),
        help: text(block, "help"),
        values: some(fields_of(place).iter().map(field).collect()),
        closed: closed(place).map(str::to_owned),
        asks: block.power() != Mark::Normal,
    }
}

fn can(desk: &Desk<'_>, site: &Site) -> Vec<String> {
    if !desk.may(To::Change, &site.plugin, &site.info.id) {
        return Vec::new();
    }
    let all = [
        (Verb::Change, "change"),
        (Verb::Make, "make"),
        (Verb::Remove, "remove"),
    ];
    let all = all.into_iter().filter(|(verb, _)| site.allows(verb));
    all.map(|(_, word)| word.to_owned()).collect()
}

impl Own for About {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "What a page of a plugin is made of: each value with its path, what it may be and \
            when it counts, and the buttons. Read it before you change something there. What the values \
            are now, pages.read tells.";
        Tool::read("pages.about", text).title("What is on a page")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let desk = Desk::open(call)?;
        let site = desk.site(&input.plugin, &input.page)?;
        let search = input.search.unwrap_or_default();
        let fields: Vec<_> = site.fields.iter().map(field).collect();
        let found = fields.into_iter().filter(|field| {
            let help = field.help.as_deref().unwrap_or_default();
            let section = field.section.as_deref().unwrap_or_default();
            matches(&search, &[&field.path, &field.title, help, section])
        });
        let found: Vec<_> = found.collect();
        let total = u32::try_from(found.len()).unwrap_or(u32::MAX);
        let start = input.after.map_or(Ok(0), |after| {
            let at = found.iter().position(|field| field.path == after);
            at.map(|at| at + 1)
                .ok_or_else(|| Stop::refused("There is no such place to go on after."))
        })?;
        let values: Vec<_> = found.into_iter().skip(start).take(MOST).collect();
        let is_more = start + values.len() < total as usize;
        let next = values
            .last()
            .map(|last| last.path.clone())
            .filter(|_| is_more);
        let table = site.table();
        let columns = table.and_then(|table| table.get::<Vec<Column>>("columns"));
        let sorts = columns.unwrap_or_default().into_iter();
        let sort = sorts.filter(|column| column.sort).map(|column| column.path);
        let order = table.and_then(|table| table.get::<Sequence>("order"));
        // What is around the values only with the first of them.
        let is_first = start == 0;
        let texts = site.others.iter().filter(|_| is_first);
        let texts = texts.filter(|one| matches!(one.block.kind(), "text" | "notice"));
        let buttons = site.others.iter().filter(|_| is_first);
        let buttons = buttons.filter(|one| one.block.kind() == "button");
        let answer = Answer {
            title: line(&site.info.title, 200),
            help: site.info.help.as_deref().map(|help| line(help, 500)),
            texts: texts.filter_map(|one| text(&one.block, "text")).collect(),
            has_objects: site.has_objects(),
            can: can(&desk, &site),
            values,
            total,
            next,
            sort: sort.collect(),
            order: order.map(|order| order.path),
            removal: site.text.removal.as_deref().map(|text| line(text, 500)),
            buttons: some(buttons.map(button).collect()),
        };
        Ok(answer.into())
    }
}
