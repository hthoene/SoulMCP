use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::files::options::File;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::files::may_guarded;
use super::super::{Own, Reply};
use super::{is_closed, seen};

record! {
    /// Which settings.
    pub struct Input {
        /// The name or a word, such as `view-distance` or `autosave`. Several words have to be there all.
        text: String,
        /// How many, up to 100.
        limit: u32 = 15,
    }
}

record! {
    /// A setting of the server.
    pub struct Setting {
        /// Its name, for config.set.
        name: String,
        /// What it is set to in the file.
        value: String,
        /// Whether that is the default.
        is_default: bool = false,
        /// What it does, by the words of the server.
        about: Option<String>,
        /// The file it is in.
        file: String,
        /// Whether your key may not change it.
        is_locked: bool = false,
    }
}

record! {
    /// What was found.
    pub struct Answer {
        /// The settings that fit best first.
        settings: Vec<Setting>,
        /// How many more fit.
        more: u32 = 0,
    }
}

pub struct Read;

impl Own for Read {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "What a setting of the server does and what it is set to, or all settings with a word: \
            soulshale.toml and server.properties. What was changed since the start counts only from \
            the next one on.";
        Tool::read("config.read", text).title("Read settings")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let text = input.text.to_lowercase();
        let words: Vec<_> = text.split_whitespace().collect();
        if words.is_empty() {
            return Err(Stop::refused("Say which setting, or a word."));
        }
        let mut found = Vec::new();
        for file in File::ALL {
            for setting in seen(call, file)? {
                let name = setting.name.to_lowercase();
                let about = setting.about.to_lowercase();
                let own = name.rsplit('.').next().unwrap_or_default();
                let rank = if name == text || own == text {
                    0
                } else if words.iter().all(|word| name.contains(word)) {
                    1
                } else if words
                    .iter()
                    .all(|word| name.contains(word) || about.contains(word))
                {
                    2
                } else {
                    continue;
                };
                let is_locked = is_closed(&setting) && !may_guarded(call);
                found.push((
                    rank,
                    Setting {
                        name: setting.name,
                        value: setting.value,
                        is_default: setting.is_default,
                        about: Some(setting.about).filter(|about| !about.is_empty()),
                        file: file.name().to_owned(),
                        is_locked,
                    },
                ));
            }
        }
        if found.is_empty() {
            return Err(Stop::Refused(format!(
                "No setting of the server has {} in it. Those of plugins are in their files: \
                 files.search.",
                input.text
            )));
        }
        found.sort_by_key(|(rank, _)| *rank);
        let limit = input.limit.clamp(1, 100) as usize;
        let more = u32::try_from(found.len().saturating_sub(limit)).unwrap_or(u32::MAX);
        found.truncate(limit);
        let settings = found.into_iter().map(|(_, setting)| setting).collect();
        Ok(Answer { settings, more }.into())
    }
}
