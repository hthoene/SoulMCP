//! Plugins: which there are, switching them on and off, and putting new ones in.

mod api;
mod fetch;
mod install;
mod known;
mod list;
mod load;
mod switch;

use std::fs;
use std::path::Path;
use std::sync::LazyLock;
use std::time::SystemTime;

use soulmcp_core::files::package::{Form, NoPlugin, Package, look};
use soulmcp_core::files::{Dir, Kind};

use super::Entry;

pub const GROUP: &[Entry] = &[
    Entry::of::<api::Run>(),
    Entry::of::<api::List>(),
    Entry::of::<switch::Disable>(),
    Entry::of::<switch::Enable>(),
    Entry::of::<install::Install>(),
    Entry::of::<list::List>(),
    Entry::of::<load::Load>(),
];

/// When we were loaded, as every other plugin was: a file from later counts only after a restart.
static LOADED: LazyLock<u128> = LazyLock::new(|| {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    now.map_or(0, |now| now.as_nanos())
});

/// Notes that the plugins of the server are loaded now.
pub fn begin() {
    LazyLock::force(&LOADED);
}

/// All forms a plugin has.
const FORMS: [Form; 3] = [Form::Native, Form::Java, Form::Wasm];

const fn word(form: Form) -> &'static str {
    match form {
        Form::Native => "native",
        Form::Java => "java",
        Form::Wasm => "wasm",
    }
}

/// The file of a plugin.
#[derive(Debug)]
struct Found {
    /// Its name in the folder of its form.
    name: String,
    /// What it says of itself, or what is wrong with it.
    package: Result<Package, String>,
    form: Form,
    /// Whether it has come since the plugins were loaded.
    is_new: bool,
}

/// The files of plugins on the disk.
fn on_disk(server: &Path) -> Vec<Found> {
    let mut all = Vec::new();
    for form in FORMS {
        // Without the folder there are none.
        let Ok(folder) = Dir::open(&server.join(form.folder())) else {
            continue;
        };
        let mut names = folder.names(10_000).unwrap_or_default();
        names.retain(|name| Form::of(name) == Some(form));
        names.sort_unstable();
        for name in names {
            let is_file = |kind| matches!(kind, Kind::File);
            let Ok((mut file, about)) = folder.file(&name) else {
                continue;
            };
            if is_file(about.kind) {
                all.push(Found {
                    package: look(&mut file, form).map_err(NoPlugin::why),
                    is_new: about.modified > *LOADED,
                    name,
                    form,
                });
            }
        }
    }
    all
}

/// The ids of the plugins of a form that are switched off.
fn off(server: &Path, form: Form) -> Vec<String> {
    let folder = match form {
        Form::Java => "plugins/openbukkit",
        Form::Native | Form::Wasm => "plugins",
    };
    let text = fs::read_to_string(server.join(folder).join("disabled-plugins.txt"));
    let text = text.unwrap_or_default();
    let ids = text.lines().filter_map(|line| {
        let line = line.trim();
        let (kind, id) = line.split_once(':').unwrap_or((word(form), line));
        (kind == word(form) || form == Form::Java).then(|| id.trim().to_owned())
    });
    ids.collect()
}
