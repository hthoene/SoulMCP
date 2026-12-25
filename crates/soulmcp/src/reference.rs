//! `docs/reference.md`: written from the descriptions of everything, and compared with them.

use soulkit::testing::{English, Reference};
use soulmcp_core::settings::Settings;

use crate::commands::{ALL, COMMANDS, key};

const ABOUT: &str = "\
Every command, permission and setting of SoulMCP. How they work together is in the
[specification](specification.md).

`<name>` has to be typed, `[name]` can be left out. Switches such as `-p` can stand anywhere.";

const PERMISSIONS: &str = "\
Operators have all of them, nobody else has any. What a key may do is no permission of a player, but
has names of the same kind: `soulmcp.fn.players.list` for a function. A player can give a key only
those they have themself.";

const SETTINGS: &str = "\
They are in `plugins/soulmcp/config.toml`; `/soulmcp reload` reads them again.";

/// The permissions that belong to no command.
const EXTRA: &[(&str, &str)] = &[
    (
        "soulmcp.fn.<function>",
        "Giving a key this function, such as `soulmcp.fn.players.list`.",
    ),
    (
        "soulmcp.see.private",
        "Giving a key the right to see addresses of players.",
    ),
    (
        "soulmcp.world.<world>",
        "Giving a key what belongs to this world.",
    ),
];

#[test]
fn the_reference_is_up_to_date() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let english = English::read("soulmcp", format!("{root}/lang"));
    let mut page = Reference::new("Reference", ABOUT, &english);
    page.section("SoulMCP itself", "");
    page.commands(COMMANDS.iter().copied());
    page.section("Keys", "");
    page.commands(key::COMMANDS.iter().copied());
    page.section("Permissions", PERMISSIONS);
    page.permissions(ALL, EXTRA, "soulmcp", format!("{root}/crates/soulmcp"));
    page.section("Settings", SETTINGS);
    page.settings::<Settings>();
    page.check(format!("{root}/docs/reference.md"));
}
