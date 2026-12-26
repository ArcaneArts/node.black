//! Which folder on the disk belongs to what somebody always syncs.
//!
//! They stand side by side in one folder, each under its own name. Nobody has to walk through
//! `projects/api/design` to find the one folder they keep.

use crate::{Engine, Folder, FolderState};
use nbk_core::{Error, NodeId, free_name, name_key};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Something somebody chose to always sync, that is a folder or a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    /// The node.
    pub node: NodeId,
    /// The names from the top of the tree to this node, with its own at the end.
    pub path: Vec<String>,
}

/// What there is to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Put a node in a folder.
    Put {
        /// The node.
        node: NodeId,
        /// The folder, which is not there yet.
        folder: PathBuf,
    },
    /// Nobody keeps this one any more.
    Remove {
        /// Which folder, by its ID.
        folder: i64,
    },
    /// It is over, and there is nothing to say about it. Either nothing stayed in it, or somebody
    /// wants it back. Then what stayed is left alone, and it gets a new folder next time.
    Forget {
        /// Which folder, by its ID.
        folder: i64,
    },
}

/// Compares what somebody chose with the folders there are. `there` says whether a name is on the
/// disk already, by whoever.
pub fn plan(
    root: &Path,
    chosen: &[Chosen],
    folders: &[Folder],
    there: impl Fn(&Path) -> bool,
) -> Vec<Step> {
    // What is inside something else that is kept is there already.
    let inside = |one: &Chosen| {
        chosen
            .iter()
            .any(|other| other.path.len() < one.path.len() && one.path.starts_with(&other.path))
    };
    let kept: Vec<&Chosen> = chosen.iter().filter(|one| !inside(one)).collect();

    let step = |of: &Folder| {
        let wanted = kept.iter().any(|one| one.node == of.node);
        let folder = of.id;
        match of.state {
            FolderState::PutAway { kept } if wanted || kept == 0 => Some(Step::Forget { folder }),
            // It was closed to them or in the trash once, and they want it again.
            FolderState::Lost if wanted => Some(Step::Forget { folder }),
            FolderState::PutAway { .. } | FolderState::Leaving => None,
            _ => (!wanted).then_some(Step::Remove { folder }),
        }
    };
    // What came with a folder around it goes with that one, and nobody chose it by itself.
    let made = folders
        .iter()
        .filter(|folder| folder.made && folder.inside.is_none());
    let mut steps: Vec<Step> = made.filter_map(step).collect();

    // Also those that are about to go. Their files may still be there for a while.
    let mut taken: HashSet<String> = folders
        .iter()
        .filter(|folder| folder.path.parent() == Some(root))
        .filter_map(|folder| folder.path.file_name()?.to_str().map(name_key))
        .collect();
    for one in kept {
        // Somebody may have had the folder before, and connected it themselves.
        if folders.iter().any(|folder| folder.node == one.node) {
            continue;
        }
        let Some(name) = one.path.last() else {
            continue;
        };
        let plain = on_disk(name);
        // Two folders called `photos`: the second one says where it is from.
        let from = one.path.iter().rev().nth(1);
        let from = from.map(|from| on_disk(&format!("{name} ({from})")));
        let mut tries = [Some(plain.clone()), from].into_iter().flatten();
        let name = loop {
            // After those come `photos 2`, `photos 3` and so on.
            let next = tries.next();
            let next = next.unwrap_or_else(|| free_name(&plain, |key| taken.contains(key)));
            if !taken.contains(&name_key(&next)) && !there(&root.join(&next)) {
                break next;
            }
            taken.insert(name_key(&next));
        };
        taken.insert(name_key(&name));
        steps.push(Step::Put {
            node: one.node.clone(),
            folder: root.join(name),
        });
    }
    steps
}

/// Puts what is always synced on the disk, and has the engine take away what is not any more.
///
/// Answers with what did not work. The rest is done all the same.
pub fn arrange(engine: &dyn Engine, root: &Path) -> Result<Vec<String>, Error> {
    let folders = engine.status()?.folders;
    let there = |path: &Path| path.symlink_metadata().is_ok();
    let mut wrong = Vec::new();
    let mut note = |what: &Path, done: Result<(), Error>| {
        if let Err(error) = done {
            wrong.push(format!("{}: {error}", what.display()));
        }
    };
    for step in plan(root, &engine.chosen()?, &folders, there) {
        match step {
            Step::Put { node, folder } => note(&folder, engine.put(&node, &folder)),
            Step::Remove { folder } => {
                let one = folders.iter().find(|one| one.id == folder);
                // What was changed in it goes out first. The engine sees to that. But where
                // somebody still has to say what they want, it waits.
                let calm = |one: &&Folder| one.state == FolderState::Fine;
                if let Some(one) = one.filter(calm) {
                    note(&one.path, engine.put_away(one.id));
                }
            }
            Step::Forget { folder } => note(root, engine.let_go(folder)),
        }
    }
    Ok(wrong)
}

/// Stops syncing a folder, and leaves its files where they are.
///
/// The node was always synced because of the folder. If that stayed, [`arrange`] would put all of
/// it in a new folder right away. Nothing may arrange anything in between, because a folder that is
/// there and not chosen looks like one that somebody wants off the disk.
pub fn let_go(engine: &dyn Engine, folder: i64) -> Result<(), Error> {
    let folders = engine.status()?.folders;
    engine.let_go(folder)?;
    match folders.iter().find(|one| one.id == folder) {
        Some(one) => engine.always(&one.node, false),
        None => Ok(()),
    }
}

/// A name every disk can hold. Only for the folder at the top, which nobody renames by syncing.
fn on_disk(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let safe = safe.trim_end_matches(['.', ' ']).trim_start();
    let mut end = safe.len().min(120);
    while !safe.is_char_boundary(end) {
        end -= 1;
    }
    let safe = safe[..end].trim_end_matches(['.', ' ']);
    let stem = safe
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let numbered = |of: &str| {
        stem.strip_prefix(of)
            .is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()))
    };
    match stem.as_str() {
        "" => "folder".into(),
        "CON" | "PRN" | "AUX" | "NUL" => format!("{safe}_"),
        _ if numbered("COM") || numbered("LPT") => format!("{safe}_"),
        _ => safe.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FolderState;

    const ROOT: &str = "/home/sam/node.black";

    fn chosen(node: &str, path: &str) -> Chosen {
        Chosen {
            node: node.parse().unwrap(),
            path: path.split('/').map(Into::into).collect(),
        }
    }
    fn folder(node: &str, path: &str, made: bool) -> Folder {
        Folder {
            id: node.bytes().map(i64::from).sum(),
            path: path.into(),
            node: node.parse().unwrap(),
            name: node.into(),
            made,
            state: FolderState::Fine,
            left: 0,
            problems: vec![],
            unread: 0,
            looked: true,
            own: None,
            inside: None,
        }
    }
    fn put(steps: &[Step]) -> Vec<(String, String)> {
        let name = |step: &Step| match step {
            Step::Put { node, folder } => {
                assert_eq!(folder.parent(), Some(Path::new(ROOT)));
                let name = folder.file_name()?.to_str()?;
                Some((node.to_string(), name.to_owned()))
            }
            _ => None,
        };
        steps.iter().filter_map(name).collect()
    }
    fn names(chosen: &[Chosen], folders: &[Folder], there: &[&str]) -> Vec<String> {
        let there = |path: &Path| there.iter().any(|one| path == Path::new(ROOT).join(one));
        let steps = plan(Path::new(ROOT), chosen, folders, there);
        put(&steps).into_iter().map(|(_, name)| name).collect()
    }

    #[test]
    fn a_folder_has_the_name_it_has_in_the_tree() {
        assert_eq!(names(&[chosen("a", "projects/api")], &[], &[]), ["api"]);
    }

    #[test]
    fn the_second_of_a_name_says_where_it_is_from() {
        let both = [
            chosen("a", "sam/photos"),
            chosen("b", "dana/Photos"),
            chosen("c", "lee/dana/PHOTOS"),
        ];
        assert_eq!(
            names(&both, &[], &[]),
            ["photos", "Photos (dana)", "PHOTOS 2"]
        );
    }

    /// Whatever stands there already belongs to somebody, and is never taken over.
    #[test]
    fn a_name_that_is_on_the_disk_is_not_used() {
        assert_eq!(
            names(&[chosen("a", "sam/photos")], &[], &["photos"]),
            ["photos (sam)"]
        );
        assert_eq!(
            names(
                &[chosen("a", "sam/photos")],
                &[],
                &["photos", "photos (sam)", "photos 2"]
            ),
            ["photos 3"]
        );
    }

    #[test]
    fn what_is_inside_something_kept_is_not_there_twice() {
        let both = [
            chosen("a", "projects/api/design"),
            chosen("b", "projects"),
            chosen("c", "projects 2"),
        ];
        assert_eq!(names(&both, &[], &[]), ["projects", "projects 2"]);
    }

    #[test]
    fn what_nobody_keeps_goes_and_the_rest_stays() {
        let folders = [
            folder("a", "/home/sam/node.black/api", true),
            folder("b", "/home/sam/node.black/old", true),
            // They had this one before. Switching off "Always sync" never touches it.
            folder("c", "/home/sam/Pictures", false),
        ];
        let steps = plan(
            Path::new(ROOT),
            &[chosen("a", "projects/api")],
            &folders,
            |_| true,
        );
        assert_eq!(steps, [Step::Remove { folder: 98 }]);
    }

    #[test]
    fn a_folder_they_connected_themselves_is_enough() {
        let folders = [folder("c", "/home/sam/Pictures", false)];
        assert!(
            plan(
                Path::new(ROOT),
                &[chosen("c", "sam/Pictures")],
                &folders,
                |_| false
            )
            .is_empty()
        );
    }

    /// Writes down what is done, in the order it is done.
    struct Watched {
        chosen: Vec<Chosen>,
        folders: Vec<Folder>,
        did: std::sync::Mutex<Vec<String>>,
    }
    impl Watched {
        fn note(&self, what: String) -> Result<(), Error> {
            self.did.lock().unwrap().push(what);
            Ok(())
        }
    }
    impl Engine for Watched {
        fn status(&self) -> Result<crate::Status, Error> {
            let folders = self.folders.clone();
            Ok(crate::Status {
                folders,
                ..crate::Status::default()
            })
        }
        fn chosen(&self) -> Result<Vec<Chosen>, Error> {
            Ok(self.chosen.clone())
        }
        fn put(&self, node: &NodeId, _: &Path) -> Result<(), Error> {
            match node.as_str() {
                "bad" => Err(Error::refused("no")),
                _ => self.note(format!("put {node}")),
            }
        }
        fn put_away(&self, folder: i64) -> Result<(), Error> {
            self.note(format!("put away {folder}"))
        }
        fn let_go(&self, folder: i64) -> Result<(), Error> {
            self.note(format!("let go {folder}"))
        }
        fn pause(&self, _: bool) -> Result<(), Error> {
            unreachable!()
        }
        fn again(&self) -> Result<(), Error> {
            unreachable!()
        }
        fn give_back(&self) -> Result<(), Error> {
            unreachable!()
        }
        fn always(&self, node: &NodeId, on: bool) -> Result<(), Error> {
            self.note(format!("always {node} {on}"))
        }
        fn bring(&self, _: &Path, _: Option<&NodeId>) -> Result<crate::Brought, Error> {
            unreachable!()
        }
        fn moved(&self, _: i64, _: &Path) -> Result<(), Error> {
            unreachable!()
        }
        fn decide(&self, _: i64, _: crate::Decide) -> Result<(), Error> {
            unreachable!()
        }
        fn save(&self, _: i64, _: &Path) -> Result<(), Error> {
            unreachable!()
        }
        fn dismiss(&self, _: i64) -> Result<(), Error> {
            unreachable!()
        }
        fn quiet(&self) -> nbk_core::NoticeSettings {
            unreachable!()
        }
        fn hear(&self) -> std::sync::mpsc::Receiver<crate::Heard> {
            unreachable!()
        }
    }
    fn arranged(chosen: Vec<Chosen>, folders: Vec<Folder>) -> (Vec<String>, Vec<String>) {
        let engine = Watched {
            chosen,
            folders,
            did: Default::default(),
        };
        let wrong = arrange(&engine, Path::new(ROOT)).unwrap();
        (engine.did.into_inner().unwrap(), wrong)
    }

    /// Nothing in here touches a file. Whether one may go is for the engine to say.
    #[test]
    fn only_the_engine_takes_files_away() {
        let old = folder("old", "/home/sam/node.black/old", true);
        let (did, wrong) = arranged(vec![], vec![old]);
        assert_eq!(did, ["put away 319"]);
        assert!(wrong.is_empty());
    }

    /// Something is still going on in it, or somebody still has to say what they want.
    #[test]
    fn a_folder_that_is_not_in_step_waits() {
        let old = || folder("old", "/home/sam/node.black/old", true);
        for state in [
            FolderState::New,
            FolderState::Away(crate::Away::Missing),
            FolderState::Asks { gone: 1, of: 2 },
            FolderState::Lost,
            FolderState::Leaving,
            // The tray says what stayed, until somebody has read it.
            FolderState::PutAway { kept: 1 },
        ] {
            let one = Folder { state, ..old() };
            assert_eq!(arranged(vec![], vec![one]).0, [""; 0]);
        }
    }

    #[test]
    fn what_was_put_away_is_forgotten_or_kept_again() {
        let away = |kept| Folder {
            state: FolderState::PutAway { kept },
            ..folder("api", "/home/sam/node.black/api", true)
        };
        assert_eq!(arranged(vec![], vec![away(0)]).0, ["let go 314"]);
        // Somebody wants it back. The next time, what stayed is in the way and is not touched.
        let wanted = || vec![chosen("api", "projects/api")];
        assert_eq!(arranged(wanted(), vec![away(2)]).0, ["let go 314"]);
        assert_eq!(names(&wanted(), &[], &["api"]), ["api (projects)"]);
    }

    /// With "always" left on, everything would come down again into a new folder.
    #[test]
    fn a_folder_that_was_let_go_does_not_come_back() {
        let engine = Watched {
            chosen: vec![],
            folders: vec![folder("c", "/home/sam/Pictures", false)],
            did: Default::default(),
        };
        let_go(&engine, 99).unwrap();
        assert_eq!(*engine.did.lock().unwrap(), ["let go 99", "always c false"]);
    }

    /// A repository in a folder that is kept. Nobody chose it, and it is not in the way of anything.
    #[test]
    fn a_checkout_in_a_folder_is_none_of_our_business() {
        let checkout = |state| Folder {
            inside: Some(314),
            own: Some(Default::default()),
            state,
            ..folder("boats", "/home/sam/node.black/api/boats", true)
        };
        for state in [
            FolderState::Fine,
            // Somebody removed it from this computer. It stays away until they want it.
            FolderState::PutAway { kept: 0 },
        ] {
            let all = vec![
                folder("api", "/home/sam/node.black/api", true),
                checkout(state),
            ];
            assert_eq!(
                arranged(vec![chosen("api", "projects/api")], all).0,
                [""; 0]
            );
        }
    }

    /// Otherwise the old one would keep its place for good, and nothing would ever come again.
    #[test]
    fn what_was_lost_and_is_wanted_again_makes_room() {
        let lost = |made| Folder {
            state: FolderState::Lost,
            ..folder("api", "/home/sam/node.black/api", made)
        };
        let wanted = || vec![chosen("api", "projects/api")];
        assert_eq!(arranged(wanted(), vec![lost(true)]).0, ["let go 314"]);
        assert_eq!(names(&wanted(), &[], &[]), ["api"]);
        // One they had before stays theirs, and the tray says what happened to it.
        assert_eq!(arranged(wanted(), vec![lost(false)]).0, [""; 0]);
    }

    #[test]
    fn one_that_does_not_work_does_not_stop_the_others() {
        let (did, wrong) = arranged(vec![chosen("bad", "a"), chosen("good", "b")], vec![]);
        assert_eq!(did, ["put good"]);
        assert_eq!(wrong.len(), 1);
    }

    #[test]
    fn every_disk_can_have_the_name() {
        for (name, on) in [
            ("a/b: c?", "a-b- c-"),
            ("..", "folder"),
            ("aux", "aux_"),
            ("COM1.old", "COM1.old_"),
            ("compass", "compass"),
            ("ends. ", "ends"),
            ("été", "été"),
        ] {
            assert_eq!(on_disk(name), on, "{name}");
        }
        let long = on_disk(&"é".repeat(200));
        assert!(long.len() <= 120 && long.chars().all(|c| c == 'é'));
    }
}
