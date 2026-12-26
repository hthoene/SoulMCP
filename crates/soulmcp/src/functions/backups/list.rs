use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::data_dir;
use soulmcp_core::backups::Makers;
use soulmcp_core::gate::Call;
use soulmcp_core::time;
use soulmcp_core::told::Stop;

use super::super::strangers::clean;
use super::super::tick::failed;
use super::super::{Own, Reply};
use super::kept;

record! {
    /// How many.
    pub struct Input {
        /// How many of the newest, up to 100.
        limit: u32 = 20,
    }
}

record! {
    /// A backup.
    pub struct One {
        /// Its name in the folder of the backups.
        backup: String,
        /// When it was made.
        made: String,
        /// How large its worlds are; of a zip file its own size.
        mb: u64,
        /// The name a person has given it. The server never deletes such a one by itself.
        called: Option<String>,
        /// Whether you have made it.
        yours: bool = false,
    }
}

record! {
    /// The backups.
    pub struct Answer {
        /// How many there are.
        total: u32,
        /// The newest first.
        backups: Vec<One>,
    }
}

pub struct List;

impl Own for List {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "The backups of the server: when each safety copy was made, how large it is, \
            and whether you have made it.";
        Tool::read("backups.list", text).title("Backups")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let all = kept()?;
        let makers = Makers::open(&data_dir().map_err(failed)?);
        let total = u32::try_from(all.len()).unwrap_or(u32::MAX);
        let some = all.into_iter().take(input.limit.clamp(1, 100) as usize);
        let one = some.map(|backup| One {
            yours: makers.is_by(&backup.id, call.id),
            made: time::text(backup.created),
            mb: backup.bytes / 1_048_576,
            called: backup.label.as_deref().map(clean),
            backup: backup.id,
        });
        let backups = one.collect();
        Ok(Answer { total, backups }.into())
    }
}
