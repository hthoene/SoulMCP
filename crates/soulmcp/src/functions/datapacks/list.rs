use std::fs;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::raw;
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::told::Stop;

use super::super::tick::failed;
use super::super::{Own, Reply};

/// Packs that are told.
const MOST: usize = 200;

record! {
    /// A data pack.
    pub struct Pack {
        /// Its name, as `/datapack` takes it: `file/<name>` lies in the folder.
        name: String,
        /// Whether it is on.
        on: bool,
        /// Its number in the order: a later one replaces what is the same in those before.
        order: Option<u32>,
    }
}

record! {
    /// The data packs.
    pub struct Answer {
        /// Those that are on in their order, then the others.
        packs: Vec<Pack>,
        /// How many more there are than told.
        left_out: u32,
    }
}

pub struct List;

/// Whether something in the folder is a pack: a folder with its description, or a zip.
fn is_pack(entry: &fs::DirEntry) -> bool {
    let path = entry.path();
    let is_zip = path.extension().is_some_and(|end| end == "zip") && path.is_file();
    is_zip || path.join("pack.mcmeta").is_file()
}

fn packs(on: Vec<String>, mut there: Vec<String>) -> Vec<Pack> {
    there.retain(|name| !on.contains(name));
    there.sort();
    let on = (1..).zip(on).map(|(order, name)| Pack {
        name,
        on: true,
        order: Some(order),
    });
    let off = there.into_iter().map(|name| Pack {
        name,
        on: false,
        order: None,
    });
    let mut all: Vec<_> = on.chain(off).collect();
    for pack in &mut all {
        pack.name = hide::clean(&pack.name);
    }
    all
}

impl Own for List {
    type Input = ();
    type Output = Answer;

    fn tool() -> Tool {
        let text =
            "The data packs of the server, whether each is on, and in which order they count.";
        Tool::read("datapacks.list", text).title("Data packs")
    }

    fn run(_: &Call<'_>, (): ()) -> Result<Reply<Answer>, Stop> {
        let on = raw::strings(raw::data::data_packs).map_err(failed)?;
        let folder = raw::data::data_pack_dir().map_err(failed)?;
        // Without the folder there is none in it.
        let there = fs::read_dir(folder).into_iter().flatten().flatten();
        let there = there
            .filter(is_pack)
            .map(|entry| format!("file/{}", entry.file_name().to_string_lossy()));
        let mut packs = packs(on, there.collect());
        let left_out = packs.len().saturating_sub(MOST);
        packs.truncate(MOST);
        let answer = Answer {
            packs,
            left_out: u32::try_from(left_out).unwrap_or(u32::MAX),
        };
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn those_that_are_on_come_first_in_their_order() {
        let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        let all = packs(
            names(&["vanilla", "file/z"]),
            names(&["file/z", "file/b.zip", "file/a"]),
        );
        let all: Vec<_> = all
            .iter()
            .map(|pack| (pack.name.as_str(), pack.order))
            .collect();
        let order = [
            ("vanilla", Some(1)),
            ("file/z", Some(2)),
            ("file/a", None),
            ("file/b.zip", None),
        ];
        assert_eq!(all, order);
    }
}
