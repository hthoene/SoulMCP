use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::Choice;
use soulkit::message::Message;
use soulmcp_core::core::Change;
use soulmcp_core::key::Listing;

use super::super::{KeyName, SOULMCP};
use super::change;
use crate::{Command, SoulMcp};

const KINDS: Choice<Listing> = Choice(&[
    (&["auto"], Listing::Auto),
    (&["short"], Listing::Short),
    (&["all"], Listing::All),
]);

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
        list: Listing = Required(KINDS),
    }
}

pub const COMMAND: Command = Command::new(&["key view"], "soulmcp.key.view", |given, call| {
    let input = Input::read(given)?;
    let done = match input.list {
        Listing::Auto => "key.sees-by-program",
        Listing::Short => "key.sees-few",
        Listing::All => "key.sees-all",
    };
    Ok(change(call, input.key, Change::Listing(input.list), move |name| {
        Message::new(done).arg(name)
    }))
})
.within(&SOULMCP)
.text("key.view")
.takes(Input::PARAMS);
