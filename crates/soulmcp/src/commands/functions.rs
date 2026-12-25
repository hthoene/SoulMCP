use soulkit::arguments;
use soulkit::command::kind::{PAGE, Word};
use soulkit::command::page::page;
use soulkit::command::{Optional, Setting};
use soulkit::message::{Message, Tone};

use super::SOULMCP;
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        group: Option<String> = Optional(Word),
        page: Option<usize> = Setting('p', PAGE),
    }
}

pub const COMMAND: Command = Command::new(&["functions"], "soulmcp.functions", |given, call| {
    let input = Input::read(given)?;
    let register = call.own().core.register();
    let is_asked = |name: &str| input.group.as_deref().is_none_or(|group| name == group);
    let functions = register.functions().iter();
    let functions: Vec<_> = functions.filter(|one| is_asked(one.group())).collect();
    let title = Message::new("function.title").arg(functions.len());
    let mut again = "/soulmcp functions".to_owned();
    if let Some(group) = &input.group {
        again = format!("{again} {group}");
    }
    let mut lines = page(title, &functions, input.page, &again, |function| {
        let name = Message::text(&function.name).tone(Tone::Accent);
        Message::new("function.line")
            .arg(name.hover(Message::text(&function.node)))
            .arg(function.tool.class.word())
            .arg(function.tool.title.as_deref().unwrap_or("–"))
            .tone(Tone::Neutral)
    })?;
    for plugin in call.own().core.waiting_plugins() {
        let line = Message::new("function.waiting").arg(plugin.as_str());
        lines.push(line.arg(plugin));
    }
    Ok(lines.into())
})
.within(&SOULMCP)
.text("function")
.takes(Input::PARAMS);
