//! The settings of the server, as its two files have them.

mod read;
mod set;

use soulmcp_core::files::options::{File, Setting, all, is_guarded};
use soulmcp_core::gate::Call;
use soulmcp_core::hide::{HIDDEN, is_secret};
use soulmcp_core::told::Stop;

use super::Entry;
use super::files::text::Text;
use super::files::{content, mask, rules, wrong};

pub const GROUP: &[Entry] = &[Entry::of::<read::Read>(), Entry::of::<set::Set>()];

/// The settings of a file as the key sees them; none if the file is not there.
fn seen(call: &Call<'_>, file: File) -> Result<Vec<Setting>, Stop> {
    let rules = rules(call)?;
    let place = rules.find(file.name(), true).map_err(wrong)?;
    if place.about.is_none() {
        return Ok(Vec::new());
    }
    let (text, _) = content(&place.folder, &place.name)?;
    Ok(shown(call, &rules, file, &text))
}

/// The settings in a text as the key sees them.
fn shown(
    call: &Call<'_>,
    rules: &soulmcp_core::files::Rules,
    file: File,
    text: &str,
) -> Vec<Setting> {
    let mut mask = mask(call, rules, file.name())();
    let lines: Vec<_> = text.lines().map(|line| mask.line(line)).collect();
    all(file, &lines.join("\n"))
}

/// Whether only the console changes a setting, or a key it has allowed that.
fn is_closed(setting: &Setting) -> bool {
    let own = setting.name.rsplit('.').next().unwrap_or_default();
    is_guarded(&setting.name) || is_secret(own) || setting.value.contains(HIDDEN)
}

/// Opens a file with settings to change it.
fn open(call: &Call<'_>, file: File) -> Result<Text, Stop> {
    Text::open(call, file.name())
}
