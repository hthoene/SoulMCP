use std::collections::BTreeMap;

use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::{Message, Tone};
use soulmcp_core::node::Entry;

use super::super::{KeyName, SOULMCP};
use super::area::place;
use super::ask_program::meaning;
use super::unlock::lifted;
use super::name;
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
    }
}

pub const COMMAND: Command = Command::new(&["key rights"], "soulmcp.key.rights", |given, call| {
    let id = Input::read(given)?.key;
    let view = call.own().core.view(&id);
    let view = view.ok_or_else(|| Message::new("key.unknown").arg(id.as_str()))?;
    let mut lines = vec![
        Message::new("key.rights-of")
            .arg(view.key.name.as_str())
            .arg(view.key.level.as_str())
            .heading(),
    ];
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for function in view.functions() {
        let name = function.name.split_once('.').map_or("", |(_, name)| name);
        groups.entry(function.group()).or_default().push(name);
    }
    if groups.is_empty() {
        lines.push(Message::new("key.no-functions"));
    }
    lines.extend(groups.into_iter().map(|(group, names)| {
        let line = Message::new("key.group").arg(Message::text(group).tone(Tone::Accent));
        line.arg(names.join(", "))
    }));
    let beside = view.rights.entries().filter(|entry| !entry.is_function());
    let beside: Vec<_> = beside.map(Entry::to_string).collect();
    lines.push(Message::new("key.beside").arg(beside.join(", ")));
    let lifted: Vec<_> = view.lifted().map(|about| lifted(about, name(call.own(), &id))).collect();
    if lifted.is_empty() {
        lines.push(Message::new("key.no-lifted"));
    }
    lines.extend(lifted);
    if view.key.asks_program {
        lines.extend(meaning(call.own(), &id));
    }
    if let Some(worlds) = &view.key.worlds {
        lines.push(Message::new("key.worlds").arg(worlds.join(", ")));
    }
    if let Some(area) = &view.key.area {
        lines.push(Message::new("key.area").arg(place(area)));
    }
    let trusts = call.own().gate.trusts.all().into_iter();
    let trusts = trusts.filter(|(own, _)| *own == id).map(|(_, who)| who.name);
    let trusts: Vec<_> = trusts.collect();
    if !trusts.is_empty() {
        lines.push(Message::new("key.trusted-by").arg(trusts.join(", ")));
    }
    Ok(lines.into())
})
.within(&SOULMCP)
.text("key.rights")
.takes(Input::PARAMS);
