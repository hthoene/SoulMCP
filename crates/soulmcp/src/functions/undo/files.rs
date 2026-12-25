//! The way back of changed files: what lies in the entry comes back to its place, and what has come
//! instead goes into an entry of its own. So taking back can be taken back, too.

use std::path::PathBuf;

use serde_json::{Value, json};
use soulmcp_core::files::options::guarded_changes;
use soulmcp_core::files::put::{Coming, KEPT};
use soulmcp_core::files::{Dir, Kind, Place, Rules};
use soulmcp_core::gate::Call;
use soulmcp_core::lock::Lock;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::{How, Undo};

use super::super::files::{change, content, guarded, rules, size_of, wrong};
use super::Way;
use super::room::Room;

pub const WAY: Way = Way {
    kind: "files",
    check: |call, data| {
        let plan = plan(call, data)?;
        let question = plan.question();
        // It is asked about only if something goes for good for it.
        if plan.room.is_free() {
            Ok(Some(question))
        } else {
            Err(Stop::Ask(question))
        }
    },
    back,
};

/// Taken back by putting back what was at `gone`, after what has come to `new` is taken away.
pub fn files(gone: Option<&Place>, new: Option<&Place>) -> How {
    let path = |place: Option<&Place>| place.map(|place| place.shown.clone());
    How {
        kind: WAY.kind.to_owned(),
        data: json!({ "gone": path(gone), "new": path(new) }),
    }
}

/// What taking back means.
struct Plan {
    rules: Rules,
    /// Where something comes back to.
    old: Option<Place>,
    /// What is there now instead, if it still is.
    new: Option<Place>,
    bytes: u64,
    room: Room,
}

impl Plan {
    fn question(&self) -> Question {
        let text = match (&self.old, &self.new) {
            (Some(old), _) => format!("{} becomes what it was.", old.shown),
            (None, Some(new)) => format!("{} goes.", new.shown),
            (None, None) => String::new(),
        };
        self.room.ask(text.into())
    }
}

fn plan(call: &Call<'_>, data: &Value) -> Result<Plan, Stop> {
    let rules = rules(call)?;
    let find = |name: &str| -> Result<Option<Place>, Stop> {
        let Some(path) = data[name].as_str() else {
            return Ok(None);
        };
        let place = rules.find(path, false).map_err(wrong)?;
        rules.may_take(&place).map_err(wrong)?;
        Ok(Some(place))
    };
    let (old, new) = (find("gone")?, find("new")?);
    if let Some(old) = &old
        && old.about.is_some()
        && new.as_ref().is_none_or(|new| new.path() != old.path())
    {
        let why = format!(
            "There is something else at {} by now. Move it away first.",
            old.shown
        );
        return Err(Stop::Refused(why));
    }
    let new = new.filter(|new| new.about.is_some());
    if old.is_none() && new.is_none() {
        return Err(Stop::refused("What had come is gone already."));
    }
    let bytes = new.as_ref().map(size_of).transpose()?.unwrap_or_default();
    let room = match &new {
        Some(new) => Room::new(call, &new.shown, bytes)?,
        None => Room::default(),
    };
    Ok(Plan {
        rules,
        old,
        new,
        bytes,
        room,
    })
}

fn back(call: &Call<'_>, undo: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let Plan {
        rules,
        old,
        new,
        bytes,
        room,
    } = plan(call, data)?;
    let kept: PathBuf = call.gate.undos.folder(undo.number);
    let failed = |error| Stop::Failed(format!("What was kept: {error}."));
    let from = match &old {
        Some(_) => Some(Dir::open(&kept).map_err(failed)?),
        None => None,
    };
    keeps_settings(call, &rules, old.as_ref(), new.as_ref(), from.as_ref())?;
    let about = match (&old, &new) {
        (Some(old), _) => format!("{} was put back to what it was before.", old.shown),
        (None, Some(new)) => format!("{} was taken away again.", new.shown),
        (None, None) => return Err(Stop::refused("There is nothing to take back.")),
    };
    let comes = from
        .as_ref()
        .map(|from| Coming { from, name: KEPT })
        .zip(old);
    change(
        call,
        change::Change {
            about,
            gone: new.as_ref(),
            bytes,
            comes,
            named: &room.numbers(),
        },
    )?;
    Ok(None)
}

/// Refuses to bring back a file that sets something only the console may.
fn keeps_settings(
    call: &Call<'_>,
    rules: &Rules,
    old: Option<&Place>,
    new: Option<&Place>,
    from: Option<&Dir>,
) -> Result<(), Stop> {
    let Some(file) = old.or(new).and_then(|place| rules.settings(place)) else {
        return Ok(());
    };
    if call.view.is_lifted(Lock::ServerSettings) || call.is_by_person() {
        return Ok(());
    }
    let read = |folder: Option<(&Dir, &str)>| match folder {
        Some((folder, name)) => content(folder, name).map(|(text, _)| text),
        None => Ok(String::new()),
    };
    let now = new.filter(|new| new.is(Kind::File));
    let now = read(now.map(|new| (&new.folder, new.name.as_str())))?;
    let then = read(from.map(|from| (from, KEPT)))?;
    guarded(&guarded_changes(file, &now, &then))
}
