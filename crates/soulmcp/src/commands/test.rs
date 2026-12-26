use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::Message;
use soulmcp_core::rights::Answer;

use super::{FunctionName, KeyName, SOULMCP};
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
        function: String = Required(FunctionName),
    }
}

pub const COMMAND: Command = Command::new(&["test"], "soulmcp.key.rights", |given, call| {
    let input = Input::read(given)?;
    let core = &call.own().core;
    let unknown = || Message::new("key.unknown").arg(input.key.as_str());
    let view = core.view(&input.key).ok_or_else(unknown)?;
    let answer = core.explain(&input.key, &input.function).ok_or_else(unknown)?;
    let why = match answer {
        Answer::Yes(entry) => Message::new("test.yes").arg(entry.to_string()),
        Answer::Off(entry) => Message::new("test.off").arg(entry.to_string()),
        Answer::Key(Some(entry)) => Message::new("test.denied").arg(entry.to_string()),
        Answer::Key(None) => Message::new("test.not-allowed").arg(view.key.level.as_str()),
        Answer::NoCommand => Message::new("test.no-command"),
        Answer::Setting(setting) => Message::new("test.setting").arg(setting),
        Answer::Ceiling => Message::new("test.ceiling"),
    };
    let line = Message::new("test.line").arg(view.key.name.as_str());
    Ok(line.arg(input.function).arg(why).into())
})
.within(&SOULMCP)
.text("test")
.takes(Input::PARAMS);
