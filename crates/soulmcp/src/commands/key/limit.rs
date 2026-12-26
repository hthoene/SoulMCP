use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::{Choice, Whole};
use soulkit::message::Message;
use soulmcp_core::core::Change;

use super::super::{KeyName, SOULMCP};
use super::change;
use crate::{Command, SoulMcp};

#[derive(Clone, Copy, Debug)]
enum Limit {
    CallsAMinute,
    CallsAtOnce,
    JobsAtOnce,
    PicturesAMinute,
    Questions,
    QuestionsAMinute,
    LogMbADay,
    FilesMbADay,
    BlocksACall,
    BlocksAnHour,
}

const LIMITS: Choice<Limit> = Choice(&[
    (&["calls-a-minute"], Limit::CallsAMinute),
    (&["calls-at-once"], Limit::CallsAtOnce),
    (&["jobs-at-once"], Limit::JobsAtOnce),
    (&["pictures-a-minute"], Limit::PicturesAMinute),
    (&["questions"], Limit::Questions),
    (&["questions-a-minute"], Limit::QuestionsAMinute),
    (&["log-mb-a-day"], Limit::LogMbADay),
    (&["files-mb-a-day"], Limit::FilesMbADay),
    (&["blocks-a-call"], Limit::BlocksACall),
    (&["blocks-an-hour"], Limit::BlocksAnHour),
]);

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
        what: Limit = Required(LIMITS),
        most: u32 = Required(Whole(0_u32, 4_000_000_000)),
    }
}

pub const COMMAND: Command = Command::new(&["key limit"], "soulmcp.key.limit", |given, call| {
    let input = Input::read(given)?;
    let keys = call.own().core.keys();
    let mut limits = keys.get(&input.key).map(|key| key.limits).unwrap_or_default();
    let most = Some(input.most);
    match input.what {
        Limit::CallsAMinute => limits.calls_a_minute = most,
        Limit::CallsAtOnce => limits.calls_at_once = most,
        Limit::JobsAtOnce => limits.jobs_at_once = most,
        Limit::PicturesAMinute => limits.pictures_a_minute = most,
        Limit::Questions => limits.questions = most,
        Limit::QuestionsAMinute => limits.questions_a_minute = most,
        Limit::LogMbADay => limits.log_mb_a_day = most,
        Limit::FilesMbADay => limits.files_mb_a_day = most,
        Limit::BlocksACall => limits.blocks_a_call = most,
        Limit::BlocksAnHour => limits.blocks_an_hour = most,
    }
    Ok(change(call, input.key, Change::Limits(limits), move |name| {
        Message::new("key.has-limits").arg(name)
    }))
})
.within(&SOULMCP)
.text("key.limit")
.takes(Input::PARAMS);
