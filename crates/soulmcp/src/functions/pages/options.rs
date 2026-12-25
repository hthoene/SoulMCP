use std::collections::BTreeMap;

use soulkit_api::panel::Options as Ask;
use soulkit_api::record;
use soulkit_api::sdk::calls::Data;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::hide::clean;
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};
use super::{Desk, stop};

/// Proposals in one answer: every plugin gives as many.
const MOST: u32 = 50;

record! {
    /// For which value.
    pub struct Input {
        /// The plugin.
        plugin: String,
        /// The page.
        page: String,
        /// The object, on a page that has some; missing for a new one.
        object: Option<String>,
        /// The value.
        path: String,
        /// What it begins with or has in it.
        text: Option<String>,
        /// Other new values the proposals may depend on, by their paths.
        with: Option<BTreeMap<String, Data>>,
    }
}

record! {
    /// A proposal.
    pub struct Proposal {
        /// The value.
        value: String,
        /// What people read.
        title: Option<String>,
        /// More about it.
        help: Option<String>,
    }
}

record! {
    /// What it could be.
    pub struct Answer {
        /// The proposals.
        options: Vec<Proposal>,
        /// There are more: name more of the text.
        more: bool = false,
    }
}

pub struct Options;

impl Own for Options {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "What a plugin proposes for a value on one of its pages. For values that have \
            options in pages.about.";
        Tool::read("pages.options", text).title("Proposals for a value")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let desk = Desk::open(call)?;
        let site = desk.site(&input.plugin, &input.page)?;
        let world = |name: &str| desk.world(name);
        let mut eyes = desk.eyes(&world);
        let field = site.known(&input.path).map_err(Stop::Refused)?;
        if field.is_secret() || field.is_private() && !eyes.sees_private {
            return Err(Stop::Refused(format!("{} is hidden from you.", input.path)));
        }
        if !desk.offer(&input.plugin)?.has("options") {
            return Err(Stop::Refused(format!(
                "The plugin {} proposes nothing.",
                input.plugin
            )));
        }
        if let Some(object) = &input.object {
            desk.values(&site, Some(object), Some(Vec::new()))?;
        }
        let mut ask = Ask::new(input.page, &*input.path);
        (ask.object, ask.text, ask.with) = (input.object, input.text, input.with);
        ask.count = Some(MOST);
        let found = desk.reader(&input.plugin).options(ask);
        let found = found.map_err(|fault| stop(&input.plugin, &fault))?;
        let shape = field.block.shape();
        let options = found.options.into_iter().filter(|option| {
            let value = Data::from(option.value.as_str());
            let worlds = shape.as_ref();
            let worlds = worlds.map(|shape| soulmcp_core::pages::named(shape, &value));
            let mut worlds = worlds.into_iter().flatten();
            // A name that a person would read as another one is none to propose.
            worlds.all(|name| world(&name).is_some()) && clean(&option.value) == option.value
        });
        let options: Vec<_> = options
            .map(|option| Proposal {
                title: option.title.map(|title| eyes.text(&title)),
                help: option.help.map(|help| eyes.text(&help)),
                value: option.value,
            })
            .collect();
        if options.iter().any(|option| option.value.contains(' ')) && site.has_objects() {
            call.reads_foreign();
        }
        let more = found.more;
        Ok(Answer { options, more }.into())
    }
}
