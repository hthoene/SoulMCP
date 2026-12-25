//! Changes files so that nothing is ever half there and what was there is kept.
//!
//! All changes are one of the same kind: something **goes** into the folder of an entry of
//! [`undo`](crate::undo), something else **comes** in its place, or only one of both. Each of these is
//! one rename. What the entry keeps is whole from the moment it is in its folder, so whenever the
//! server dies, the entry says what to put back.

use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;

use super::dir::{Dir, Kind};
use super::place::Place;
use super::rules::PART;

/// The name of what an entry keeps, in its folder.
pub const KEPT: &str = "kept";

/// Something that comes: a file of ours with this name in this folder, which is gone from there
/// afterwards.
#[derive(Clone, Copy, Debug)]
pub struct Coming<'a> {
    /// Where it is now.
    pub from: &'a Dir,
    /// Its name there.
    pub name: &'a str,
}

/// What has been done of a change, for whoever wants to know what a crash leaves behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// What goes is kept, and maybe gone.
    Kept,
    /// What comes is in the right folder, under another name.
    Near,
    /// All is done.
    Done,
}

/// Writes a file of ours that will come somewhere, whole and on the disk.
pub fn prepare(folder: &Dir, name: &str, content: &[u8]) -> io::Result<()> {
    match folder.remove(name) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut file = folder.create(name, None)?;
    file.write_all(content)?;
    file.sync_all()
}

/// Whether what is at a place can go into a folder of ours: a file always can, a folder only on the
/// same disk.
pub fn can_go(place: &Place, kept: &Path) -> io::Result<bool> {
    let Some(about) = &place.about else {
        return Ok(true);
    };
    let kept = Dir::open(kept)?.own()?.id;
    Ok(about.kind == Kind::File || about.id.shares_disk(&kept))
}

/// Lets `gone` go into the folder `kept`, and `comes` come to its place. Both can be the same place;
/// then there is a file at each moment. If something fails, all is as before.
///
/// `aside` is a folder of ours on the disk of `kept`, for what is not whole yet.
pub fn exchange(
    gone: Option<&Place>,
    kept: &Path,
    aside: &Dir,
    comes: Option<(Coming<'_>, &Place)>,
    tell: &mut dyn FnMut(Step),
) -> io::Result<()> {
    // Nothing goes if something is only made new, and then there is no such folder.
    let kept = gone
        .map(|gone| Ok::<_, io::Error>((gone, Dir::open(kept)?)))
        .transpose()?;
    let is_same = |gone: &Place| comes.is_some_and(|(_, to)| to.path() == gone.path());
    if let Some((gone, kept)) = &kept {
        if is_same(gone) {
            copy(&gone.folder, &gone.name, aside, kept)?;
        } else {
            take(gone, aside, kept)?;
        }
        kept.sync()?;
        tell(Step::Kept);
    }
    let Some((coming, to)) = comes else {
        tell(Step::Done);
        return Ok(());
    };
    let replaces = gone.is_some_and(is_same);
    let came = come(coming, to, replaces, tell);
    if let Err(error) = came {
        if let Some((gone, kept)) = &kept {
            // If it is still there, only the copy goes.
            if replaces {
                kept.remove(KEPT)?;
            } else {
                move_to(kept, KEPT, &gone.folder, &gone.name, false)?;
            }
        }
        return Err(error);
    }
    to.folder.sync()?;
    tell(Step::Done);
    Ok(())
}

/// Copies a file whole into the folder of an entry.
fn copy(from: &Dir, name: &str, aside: &Dir, kept: &Dir) -> io::Result<()> {
    let (mut old, _) = from.file(name)?;
    aside_and(aside, &mut old, |aside| {
        aside.rename(PART, kept, KEPT, false)
    })
}

/// Writes a copy beside everything else, and lets `then` give it its place.
fn aside_and(
    aside: &Dir,
    from: &mut File,
    then: impl FnOnce(&Dir) -> io::Result<()>,
) -> io::Result<()> {
    match aside.remove(PART) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut copy = aside.create(PART, None)?;
    // Whoever could not read the file cannot read its copy either.
    copy.set_permissions(from.metadata()?.permissions())?;
    io::copy(from, &mut copy)?;
    copy.sync_all()?;
    drop(copy);
    then(aside)
}

/// Moves something out of its place into the folder of an entry.
fn take(gone: &Place, aside: &Dir, kept: &Dir) -> io::Result<()> {
    match gone.folder.rename(&gone.name, kept, KEPT, false) {
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices && gone.is(Kind::File) => {
            copy(&gone.folder, &gone.name, aside, kept)?;
            kept.sync()?;
            gone.folder.remove(&gone.name)?;
        }
        taken => taken?,
    }
    gone.folder.sync()
}

fn come(
    coming: Coming<'_>,
    to: &Place,
    replaces: bool,
    tell: &mut dyn FnMut(Step),
) -> io::Result<()> {
    if replaces && let Ok((mut new, _)) = coming.from.file(coming.name) {
        // It gets the rights the old one has, which others may need to read it.
        match to.folder.remove(PART) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let mut file = to.folder.create(PART, Some(&to.name))?;
        let near = io::copy(&mut new, &mut file).and_then(|_| file.sync_all());
        drop(file);
        tell(Step::Near);
        let came = near.and_then(|()| to.folder.rename(PART, &to.folder, &to.name, true));
        if came.is_err() {
            // It is only a copy, and the next one takes its name.
            let _ = to.folder.remove(PART);
        }
        came?;
        // What it was made from is ours, and nobody needs it any more.
        let _ = coming.from.remove(coming.name);
        return Ok(());
    }
    move_to(coming.from, coming.name, &to.folder, &to.name, false)
}

/// Moves something, also to another disk if it is a file.
fn move_to(from: &Dir, name: &str, to: &Dir, new: &str, replaces: bool) -> io::Result<()> {
    match from.rename(name, to, new, replaces) {
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            let (mut old, _) = from.file(name)?;
            aside_and(to, &mut old, |to| to.rename(PART, to, new, replaces))?;
            from.remove(name)
        }
        moved => moved,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::PathBuf;

    use soulkit::testing::folder;

    use super::*;

    struct Try {
        root: PathBuf,
    }

    impl Try {
        /// A folder with a file `a`, a folder `d` and a file of ours that comes.
        fn new(name: &str) -> Self {
            let root = folder(name).canonicalize().unwrap();
            for name in ["at/d", "kept", "aside"] {
                fs::create_dir_all(root.join(name)).unwrap();
            }
            fs::write(root.join("at/a"), "old").unwrap();
            fs::write(root.join("at/d/b"), "inside").unwrap();
            fs::write(root.join("aside/new"), "new").unwrap();
            Self { root }
        }

        fn place(&self, path: &str) -> Place {
            Place::find(&self.root.join("at"), path, true).unwrap()
        }

        /// Dies after a step, if one is given.
        fn change(
            &self,
            gone: Option<&str>,
            comes: Option<&str>,
            dies: Option<Step>,
        ) -> io::Result<()> {
            let aside = Dir::open(&self.root.join("aside")).unwrap();
            let (gone, comes) = (
                gone.map(|at| self.place(at)),
                comes.map(|at| self.place(at)),
            );
            let coming = Coming {
                from: &aside,
                name: "new",
            };
            let comes = comes.as_ref().map(|to| (coming, to));
            let kept = self.root.join("kept");
            exchange(gone.as_ref(), &kept, &aside, comes, &mut |step| {
                assert!(dies != Some(step), "the server dies");
            })
        }

        fn read(&self, path: &str) -> Option<String> {
            fs::read_to_string(self.root.join(path)).ok()
        }
    }

    #[test]
    fn what_goes_is_kept_and_what_comes_is_whole() {
        let one = Try::new("put-write");
        one.change(Some("a"), Some("a"), None).unwrap();
        assert_eq!(
            (one.read("at/a"), one.read("kept/kept")),
            (Some("new".into()), Some("old".into()))
        );
        assert_eq!(one.read("aside/new"), None);
        let one = Try::new("put-delete");
        one.change(Some("d"), None, None).unwrap();
        assert_eq!(
            (one.read("at/d/b"), one.read("kept/kept/b")),
            (None, Some("inside".into()))
        );
        let one = Try::new("put-create");
        one.change(None, Some("c"), None).unwrap();
        assert_eq!(
            (one.read("at/c"), one.read("kept/kept")),
            (Some("new".into()), None)
        );
        let one = Try::new("put-instead");
        one.change(Some("a"), Some("c"), None).unwrap();
        assert_eq!(
            (one.read("at/a"), one.read("at/c")),
            (None, Some("new".into()))
        );
        assert_eq!(one.read("kept/kept"), Some("old".into()));
    }

    #[test]
    fn if_it_fails_all_is_as_before() {
        let one = Try::new("put-fails");
        // Somebody was faster.
        let error = one.change(Some("a"), Some("d"), None).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            (one.read("at/a"), one.read("kept/kept")),
            (Some("old".into()), None)
        );
        assert_eq!(one.read("at/d/b"), Some("inside".into()));
    }

    #[test]
    fn a_crash_leaves_the_old_or_the_new_and_the_old_is_kept() {
        for (number, step) in [Step::Kept, Step::Near, Step::Done].into_iter().enumerate() {
            let one = Try::new(&format!("put-crash-{number}"));
            let died = catch_unwind(AssertUnwindSafe(|| {
                one.change(Some("a"), Some("a"), Some(step))
            }));
            died.unwrap_err();
            let now = if step == Step::Done { "new" } else { "old" };
            assert_eq!(one.read("at/a"), Some(now.into()), "{step:?}");
            assert_eq!(one.read("kept/kept"), Some("old".into()), "{step:?}");
            // What was left behind is in nobody's way.
            fs::remove_file(one.root.join("kept/kept")).unwrap();
            fs::write(one.root.join("aside/new"), "newer").unwrap();
            one.change(Some("a"), Some("a"), None).unwrap();
            assert_eq!(one.read("at/a"), Some("newer".into()));
        }
        let one = Try::new("put-crash-instead");
        let died = catch_unwind(AssertUnwindSafe(|| {
            one.change(Some("a"), Some("c"), Some(Step::Kept))
        }));
        died.unwrap_err();
        assert_eq!(
            (one.read("at/a"), one.read("kept/kept")),
            (None, Some("old".into()))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_file_keeps_its_rights() {
        use std::os::unix::fs::PermissionsExt as _;
        let one = Try::new("put-rights");
        let file = one.root.join("at/a");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        one.change(Some("a"), Some("a"), None).unwrap();
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
