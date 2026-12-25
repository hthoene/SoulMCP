use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::Choice;
use soulkit::message::Message;
use soulmcp_core::core::Change;
use soulmcp_core::key::Confirm;

use super::super::{KeyName, SOULMCP};
use super::change;
use crate::{Command, SoulMcp};

const KINDS: Choice<Confirm> = Choice(&[
    (&["danger"], Confirm::Danger),
    (&["all"], Confirm::All),
    (&["after-foreign-text"], Confirm::AfterForeignText),
    (&["never"], Confirm::Never),
]);

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
        questions: Confirm = Required(KINDS),
    }
}

pub const COMMAND: Command = Command::new(&["key confirm"], "soulmcp.key.confirm", |given, call| {
    let input = Input::read(given)?;
    let done = match input.questions {
        Confirm::Danger => "key.asks-danger",
        Confirm::All => "key.asks-all",
        Confirm::AfterForeignText => "key.asks-after-foreign-text",
        Confirm::Never => "key.asks-never",
    };
    Ok(change(call, input.key, Change::Confirm(input.questions), move |name| {
        Message::new(done).arg(name)
    }))
})
.within(&SOULMCP)
.text("key.confirm")
.takes(Input::PARAMS);
