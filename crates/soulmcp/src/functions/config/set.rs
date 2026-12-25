use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::files::edit::between;
use soulmcp_core::files::options::{File, NoChange, all, set};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::files::text::{Writing, Written};
use super::super::files::{guarded, mask, may_guarded};
use super::super::{Own, Reply};
use super::{is_closed, open, shown};

record! {
    /// Which setting, and to what.
    pub struct Input {
        /// Its name, as config.read tells it: `performance.distances.view-distance`.
        name: String,
        /// The new value: `true`, `12`, a word without quotes, or a list such as `["a", "b"]`.
        value: String,
    }
}

pub struct Set;

fn plan(call: &Call<'_>, input: &Input) -> Result<Writing, Stop> {
    let mut alike = Vec::new();
    for file in File::ALL {
        let text = open(call, file)?;
        let own = |name: &str| name.rsplit('.').next() == Some(input.name.as_str());
        let settings = all(file, &text.old);
        let Some(setting) = settings.iter().find(|setting| setting.name == input.name) else {
            alike.extend(
                settings
                    .into_iter()
                    .map(|one| one.name)
                    .filter(|name| own(name)),
            );
            continue;
        };
        let mut shown = shown(call, &text.rules, file, &text.old).into_iter();
        let is_closed = shown
            .find(|other| other.name == setting.name)
            .is_none_or(|setting| is_closed(&setting));
        if is_closed && !may_guarded(call) {
            guarded(std::slice::from_ref(&setting.name))?;
        }
        let new = set(file, &text.old, setting, &input.value).map_err(|why| {
            Stop::Refused(match why {
                NoChange::Kind(kind) => format!(
                    "Nothing has happened: {} takes a value of the kind {kind}.",
                    setting.name
                ),
                NoChange::Value => "Nothing has happened: this value cannot stand there.".to_owned(),
                NoChange::Odd => format!(
                    "Nothing has happened: {} stands in {} in a way that only files.write can change.",
                    setting.name,
                    file.name()
                ),
            })
        })?;
        let new = between(&text.old, new, mask(call, &text.rules, file.name()));
        return text.becomes(call, new);
    }
    Err(Stop::Refused(if alike.is_empty() {
        format!(
            "There is no setting {}. config.read finds one by a word.",
            input.name
        )
    } else {
        format!(
            "There is no setting {}. Meant is maybe: {}.",
            input.name,
            alike.join(", ")
        )
    }))
}

impl Own for Set {
    type Input = Input;
    type Output = Written;

    fn tool() -> Tool {
        let text = "Changes a setting in the file of the server, which counts from its next start on. What \
            counts at once, such as the view distance, server.set changes. The old file is kept for \
            undo.run. A person has to agree.";
        Tool::danger("config.set", text)
            .title("Change a setting")
            .preview()
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        Ok(Some(plan(call, input)?.question(call)))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Written>, Stop> {
        let writing = plan(call, &input)?;
        call.still_fits(&writing.question(call))?;
        Ok(writing.write(call)?.into())
    }
}
