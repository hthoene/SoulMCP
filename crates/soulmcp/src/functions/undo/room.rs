//! Room for what is kept: older things go for good for it, and whoever agrees reads which.

use soulmcp_core::gate::{Call, now};
use soulmcp_core::time;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::{NoRoom, Undo};

/// What goes for good so that something can be kept.
#[derive(Debug, Default)]
pub struct Room(Vec<Undo>);

impl Room {
    /// Looks what goes so that `what`, which has so many bytes, can be kept.
    pub fn new(call: &Call<'_>, what: &str, bytes: u64) -> Result<Self, Stop> {
        let settings = call.settings();
        let going = call.gate.undos.makes_room(bytes, &settings.undo);
        let going = going.map_err(|why| match why {
            NoRoom::TooLarge => Stop::Refused(format!(
                "{what} has {} MB, and SoulMCP keeps at most {} MB (undo.size-mb in its settings). \
                 Without a way back it deletes nothing.",
                megabytes(bytes),
                settings.undo.size_mb
            )),
            NoRoom::Unnamed => Stop::refused("There is no room for it."),
            NoRoom::Failed(error) => Stop::Failed(format!("What is kept: {error}.")),
        })?;
        Ok(Self(going))
    }

    /// The numbers of what goes.
    pub fn numbers(&self) -> Vec<u64> {
        self.0.iter().map(|undo| undo.number).collect()
    }

    /// What goes, each as a sentence.
    pub fn names(&self) -> Vec<String> {
        self.0.iter().map(|undo| undo.new.about.clone()).collect()
    }

    /// Whether nothing goes.
    pub fn is_free(&self) -> bool {
        self.0.is_empty()
    }

    /// Adds what goes to a question: a yes counts for that alone.
    pub fn ask(&self, mut question: Question) -> Question {
        if !self.0.is_empty() {
            question.text += " For its room something older goes for good: ";
            question.text += &self.names().join(" ");
        }
        let numbers = self.numbers().into_iter();
        question.with_facts(numbers.map(|number| format!("undo {number}")))
    }
}

/// Bytes as megabytes, rounded up.
pub const fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(1_000_000)
}

/// Until when something is kept that goes now.
pub fn until(call: &Call<'_>) -> String {
    let days = u64::from(call.settings().undo.days);
    time::text(now() + days * 24 * 3600)
}

/// The same without the time of the day.
pub fn day(call: &Call<'_>) -> String {
    let until = until(call);
    until.split('T').next().unwrap_or_default().to_owned()
}
