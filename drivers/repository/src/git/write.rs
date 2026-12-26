//! Changing files without a working folder.

use super::commits::tidy_message;
use super::scratch::Scratch;
use super::{EntryKind, Error, Id, Person, RefChange, Repo, RepoPath, Result};
use gix_object::Kind;
use gix_object::bstr::ByteSlice;
use gix_object::tree::Editor;

/// What a file should become.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// These bytes. A file that exists stays a program if it was one.
    Bytes(Vec<u8>),
    /// Contents that are in the repository already, which is how a file is
    /// moved: this at the new path, and [`Gone`](Content::Gone) at the old one.
    Known(EntryKind, Id),
    /// Nothing. The file is removed.
    Gone,
}

/// A change to one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// Which file.
    pub path: RepoPath,
    /// What it becomes.
    pub to: Content,
}

/// A commit to make.
#[derive(Debug, Clone)]
pub struct NewCommit<'a> {
    /// The branch it goes on. If the branch does not exist and `seen` is
    /// `None`, it is made, with no history.
    pub branch: &'a str,
    /// The commit people were looking at when they made these changes. If the
    /// branch has moved on, the commit still goes on top, as long as nobody
    /// changed the same files.
    pub seen: Option<Id>,
    /// Who wrote it.
    pub author: &'a Person,
    /// Who puts it there. Usually the same.
    pub committer: &'a Person,
    /// The message.
    pub message: &'a str,
    /// The files.
    pub edits: &'a [Edit],
}

impl Repo {
    /// Changes files and puts the result on a branch. When this returns, it is
    /// on disk.
    pub fn commit_files(&self, new: &NewCommit<'_>) -> Result<Id> {
        // Someone else may get in between. They cannot do so forever.
        for _ in 0..20 {
            let tip = self.branch(new.branch)?;
            self.untouched(new, tip)?;
            let scratch = self.scratch()?;
            let before = match tip {
                Some(tip) => scratch.objects().top(tip)?,
                None => Id::empty_folder(),
            };
            let folder = scratch.edit(before, new.edits)?;
            if folder == before {
                return Err(Error::bad("the commit", "would change nothing"));
            }
            let parents: Vec<_> = tip.into_iter().collect();
            let commit =
                scratch.commit(folder, &parents, new.author, new.committer, new.message)?;
            scratch.keep()?;
            match self.change(&[RefChange::branch(new.branch, tip, Some(commit))], "edit") {
                Err(Error::Changed { .. }) => {}
                Err(Error::Taken { name, by }) if name == by => {}
                done => return done.map(|()| commit),
            }
        }
        Err(Error::Changed {
            name: new.branch.into(),
            now: self.branch(new.branch)?,
        })
    }

    /// Makes sure nobody changed these files since they were looked at.
    fn untouched(&self, new: &NewCommit<'_>, tip: Option<Id>) -> Result<()> {
        if new.seen == tip {
            return Ok(());
        }
        let changed = |name: String| Error::Changed { name, now: tip };
        let (Some(seen), Some(tip)) = (new.seen, tip) else {
            return Err(changed(new.branch.into()));
        };
        let objects = self.objects();
        for edit in new.edits {
            if objects.at(seen, &edit.path)? != objects.at(tip, &edit.path)? {
                return Err(changed(edit.path.to_string()));
            }
        }
        Ok(())
    }
}

impl Scratch<'_> {
    /// Changes files in a folder, and gives the new folder.
    pub fn edit(&self, folder: Id, edits: &[Edit]) -> Result<Id> {
        let objects = self.objects();
        let kind = gix_hash::Kind::Sha1;
        let entries = objects.entries(folder)?;
        let mut editor = Editor::new(gix_object::Tree { entries }, &objects.0, kind);
        // First what goes, so that a file can make room for a folder.
        for edit in edits.iter().filter(|e| e.to == Content::Gone) {
            check_path(&edit.path)?;
            editor.remove_leaf(edit.path.names()).map_err(|_| {
                Error::bad(
                    edit.path.to_string(),
                    "is a folder, and only files can be removed",
                )
            })?;
        }
        let half = Id(editor.write(|folder| self.write_folder(folder))?);
        for edit in edits {
            let before = objects.at(half, &edit.path)?;
            let (kind, id) = match &edit.to {
                Content::Gone => continue,
                Content::Known(kind, id) => {
                    // Or the folder would point at nothing, and be broken.
                    if kind.has_contents() {
                        self.is_there(*id)?;
                    }
                    (*kind, *id)
                }
                Content::Bytes(bytes) => {
                    let was = before.map(|(kind, _)| kind).filter(|k| k.has_contents());
                    (
                        was.unwrap_or(EntryKind::File),
                        self.write(Kind::Blob, bytes)?,
                    )
                }
            };
            check_path(&edit.path)?;
            self.nothing_in_the_way(half, &edit.path)?;
            let put = editor.upsert(edit.path.names(), kind.to_git(), id.0);
            put.map_err(Error::damaged)?;
        }
        editor.write(|folder| self.write_folder(folder)).map(Id)
    }

    fn is_there(&self, id: Id) -> Result<()> {
        match self.objects().header(id)?.0 {
            Kind::Blob => Ok(()),
            other => Err(Error::bad(
                id.to_string(),
                format!("is a {other}, not the contents of a file"),
            )),
        }
    }

    fn nothing_in_the_way(&self, folder: Id, path: &RepoPath) -> Result<()> {
        let taken = |by: &RepoPath| Error::Taken {
            name: path.to_string(),
            by: by.to_string(),
        };
        let objects = self.objects();
        if let Some((EntryKind::Folder, _)) = objects.at(folder, path)? {
            return Err(taken(path));
        }
        let mut above = RepoPath::top();
        for name in path.names() {
            above = above.with(name);
            if above == *path {
                break;
            }
            match objects.at(folder, &above)? {
                Some((EntryKind::Folder, _)) => {}
                Some(_) => return Err(taken(&above)),
                None => break,
            }
        }
        Ok(())
    }

    /// Writes a commit. Nothing points to it yet.
    pub fn commit(
        &self,
        folder: Id,
        parents: &[Id],
        author: &Person,
        committer: &Person,
        message: &str,
    ) -> Result<Id> {
        let mut text = format!("tree {folder}\n");
        for parent in parents {
            text += &format!("parent {parent}\n");
        }
        text += &format!("author {}\n", author.written());
        text += &format!("committer {}\n\n", committer.written());
        text += &tidy_message(message);
        self.write(Kind::Commit, text.as_bytes())
    }
}

/// Names that mean something else to Git, or to a computer that checks the
/// files out, are refused. A folder called `.git` could take one over.
fn check_path(path: &RepoPath) -> Result<()> {
    let options = gix_validate::path::component::Options {
        protect_windows: false,
        protect_hfs: true,
        protect_ntfs: true,
    };
    let fine = |name| gix_validate::path::component(name, None, options).is_ok();
    if path.is_top() || !path.names().all(fine) || path.as_bytes().find_byte(0).is_some() {
        return Err(Error::bad(path.to_string(), "cannot be the path of a file"));
    }
    Ok(())
}
