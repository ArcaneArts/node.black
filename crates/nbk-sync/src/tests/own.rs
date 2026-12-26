//! Folders that something else keeps in step. Calendars stand in for repositories
//! here, and whatever looks after them only does as if it was Git.

use super::cases::{Case, DANA, SAM, tree};
use super::world::{TOP, id};
use crate::{Connect, Folder, FolderState, OwnState, OwnWay, Why};
use nbk_core::op;
use nbk_core::{Level, NodeId};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Makes a checkout with one file in it. A file called `mine` is work that the server
/// does not have.
#[derive(Default)]
struct StandIn {
    steps: AtomicUsize,
    places: Mutex<Vec<String>>,
}

impl OwnWay for StandIn {
    fn kind(&self) -> &str {
        "calendar"
    }

    fn step(
        &self,
        node: &NodeId,
        folder: &Path,
        stop: &dyn Fn() -> bool,
        say: &dyn Fn(OwnState),
    ) -> nbk_core::Result<OwnState> {
        assert!(!stop(), "nobody wanted it to end");
        say(OwnState {
            moving: Some((1, 2)),
            ..OwnState::default()
        });
        self.steps.fetch_add(1, Ordering::Relaxed);
        let mark = folder.join(".git/node");
        if mark.exists() {
            assert_eq!(fs::read_to_string(&mark).unwrap(), node.as_str());
        } else {
            fs::create_dir_all(folder.join(".git")).unwrap();
            fs::write(mark, node.as_str()).unwrap();
            fs::write(folder.join("README"), "read me").unwrap();
        }
        let name = folder.file_name().unwrap().to_string_lossy();
        self.places.lock().unwrap().push(name.into_owned());
        Ok(OwnState {
            unsent: folder.join("mine").exists().into(),
            about: "all is well".into(),
            ..OwnState::default()
        })
    }

    fn leave(&self, _: &NodeId, folder: &Path) -> nbk_core::Result<usize> {
        if folder.join("mine").exists() {
            fs::remove_file(folder.join("README")).unwrap();
            return Ok(1);
        }
        fs::remove_dir_all(folder).unwrap();
        Ok(0)
    }
}

/// A synced folder on Sam's Mac with a repository in it that Dana made.
fn with_boats(how: Connect) -> (Case, Arc<StandIn>) {
    let mut case = Case::connected(|_| {}, how);
    let git = Arc::new(StandIn::default());
    case.device(SAM).look_after(git.clone());
    case.dana_makes("docs", None);
    makes(&mut case, "boats.cal");
    case.settle();
    (case, git)
}

fn makes(case: &mut Case, name: &str) {
    case.dana(op::Create {
        r#in: id(TOP).into(),
        id: None,
        name: name.into(),
        kind: Some("calendar".into()),
        input: Default::default(),
        text: None,
        blob: None,
        rename: false,
        dated: None,
    });
}

/// The checkouts on Sam's Mac.
fn checkouts(case: &mut Case) -> Vec<Folder> {
    let number = case.number;
    let mut all = case.device(SAM).folders().unwrap();
    all.retain(|one| one.id != number);
    all
}

fn checkout(at: &str) -> [(String, Option<&'static str>); 4] {
    [
        (at.to_owned(), None),
        (format!("{at}/.git"), None),
        (format!("{at}/.git/node"), Some("")),
        (format!("{at}/README"), Some("read me")),
    ]
}

/// What is on the disk, with checkouts at these places.
#[track_caller]
fn has(case: &Case, checkouts: &[&str], rest: &[(&str, Option<&str>)]) {
    let mut right = tree(rest);
    for at in checkouts {
        for (path, text) in checkout(at) {
            right.insert(path, text.map(Into::into));
        }
    }
    let mut here = case.here();
    for (path, text) in &mut here {
        if path.ends_with(".git/node") {
            *text = Some(String::new());
        }
    }
    assert_eq!(here, right);
}

/// Dana makes a repository in a folder that Sam always syncs. It gets a checkout in its
/// place, and what is in it is nobody's business but Git's.
#[test]
fn a_repository_gets_a_checkout_that_nobody_looks_into() {
    let (mut case, git) = with_boats(Connect::Existing);
    has(&case, &["boats.cal"], &[("docs", None)]);
    let [one] = &checkouts(&mut case)[..] else {
        panic!("there is one")
    };
    assert_eq!(
        (one.name.as_str(), &one.state),
        ("boats.cal", &FolderState::Fine)
    );
    assert_eq!((one.path.clone(), one.made), (case.at("boats.cal"), true));
    let state = case.device(SAM).own_state(one.id).unwrap().unwrap();
    assert_eq!((state.about, state.moving), ("all is well".into(), None));

    case.write("boats.cal/main.rs", "a program");
    case.write("boats.cal/mine", "work");
    case.write("plan.md", "one");
    let steps = git.steps.load(Ordering::Relaxed);
    case.settle();
    assert!(git.steps.load(Ordering::Relaxed) > steps, "now and then");
    let there = [
        ("boats.cal", None),
        ("docs", None),
        ("plan.md", Some("one")),
    ];
    assert_eq!(case.there(), tree(&there));
    assert_eq!(case.whys(), []);
    assert_eq!((case.folder().left, checkouts(&mut case)[0].left), (0, 1));
}

/// Without anybody who knows how, there is nothing on the disk, as with everything that
/// is not a file.
#[test]
fn without_git_there_is_no_checkout() {
    let mut case = Case::new();
    makes(&mut case, "boats.cal");
    case.settle();
    assert_eq!(case.here(), tree(&[]));
    assert_eq!(checkouts(&mut case), []);
}

/// It is where its node is, and has the name of its node.
#[test]
fn a_checkout_goes_where_its_node_goes() {
    let (mut case, git) = with_boats(Connect::Existing);
    case.write("boats.cal/mine", "work");
    let mine = |at: &str| (format!("{at}/mine"), Some("work"));
    let check = |case: &Case, at: &str, rest: &[(&str, Option<&str>)]| {
        let (path, text) = mine(at);
        let mut rest = rest.to_vec();
        rest.push((&path, text));
        has(case, &[at], &rest);
    };
    case.dana_moves("boats.cal", Some("docs"), Some("ships.cal"));
    case.settle();
    check(&case, "docs/ships.cal", &[("docs", None)]);
    // The folder around it gets another name.
    case.dana_moves("docs", None, Some("papers"));
    case.settle();
    check(&case, "papers/ships.cal", &[("papers", None)]);
    assert_eq!(checkouts(&mut case).len(), 1);
    case.dana_moves("papers/ships.cal", None, Some("fleet.cal"));
    case.settle();
    check(&case, "papers/fleet.cal", &[("papers", None)]);
    assert_eq!(checkouts(&mut case).len(), 1);
    assert_eq!(case.whys(), []);
    let last = git.places.lock().unwrap().last().cloned();
    assert_eq!(last.as_deref(), Some("fleet.cal"));
}

/// Something is there already that Sam made, and the server does not know of yet.
#[test]
fn a_checkout_takes_nobodys_place() {
    let mut case = Case::new();
    let git = Arc::new(StandIn::default());
    case.device(SAM).look_after(git);
    case.play.actors[SAM].line.plug(false);
    fs::create_dir(case.at("boats.cal")).unwrap();
    case.write("boats.cal/plan.md", "mine");
    makes(&mut case, "boats.cal");
    case.play.actors[DANA].settle().unwrap();
    case.settle();
    let here = case.here();
    let all = |name: &str| here.iter().filter(|(path, _)| path.ends_with(name)).count();
    assert_eq!((all("/plan.md"), all("/README")), (1, 1), "{here:?}");
    let [one] = &checkouts(&mut case)[..] else {
        panic!("there is one")
    };
    assert!(
        !one.path.join("plan.md").exists(),
        "each has its own folder"
    );
    assert_eq!(case.there().len(), 3, "{:?}", case.there());
}

/// Somebody moves a checkout by hand, and then the folder it is in.
#[test]
fn a_node_goes_where_its_checkout_goes() {
    let (mut case, _) = with_boats(Connect::Existing);
    fs::rename(case.at("boats.cal"), case.at("docs/ships.cal")).unwrap();
    case.settle();
    has(&case, &["docs/ships.cal"], &[("docs", None)]);
    assert_eq!(
        case.there(),
        tree(&[("docs", None), ("docs/ships.cal", None)])
    );
    fs::rename(case.at("docs"), case.at("papers")).unwrap();
    case.settle();
    has(&case, &["papers/ships.cal"], &[("papers", None)]);
    let there = [("papers", None), ("papers/ships.cal", None)];
    assert_eq!(case.there(), tree(&there));
    assert_eq!(checkouts(&mut case).len(), 1);
    assert_eq!(case.whys(), []);
}

/// Somebody deletes a checkout. That is about this computer and nothing else.
#[test]
fn removing_a_checkout_throws_nothing_away() {
    let (mut case, _) = with_boats(Connect::Existing);
    fs::remove_dir_all(case.at("boats.cal")).unwrap();
    case.settle();
    case.settle();
    assert_eq!(case.there(), tree(&[("boats.cal", None), ("docs", None)]));
    assert_eq!(case.here(), tree(&[("docs", None)]), "it stays away");
    let one = checkouts(&mut case).remove(0);
    assert_eq!(one.state, FolderState::PutAway { kept: 0 });
    // Until somebody wants it here again.
    case.device(SAM).disconnect(one.id).unwrap();
    case.settle();
    has(&case, &["boats.cal"], &[("docs", None)]);
}

/// It goes when its node does, but for what the server does not have.
#[test]
fn a_checkout_goes_with_its_node() {
    for mine in [false, true] {
        let (mut case, _) = with_boats(Connect::Existing);
        if mine {
            case.write("boats.cal/mine", "work");
            case.settle();
        }
        let node = case.node("boats.cal").0;
        case.dana(op::Trash {
            r#ref: node.into(),
            base: None,
        });
        case.settle();
        assert_eq!(case.there(), tree(&[("docs", None)]));
        let left: Vec<_> = case.here().into_keys().collect();
        if mine {
            let right = [
                "boats.cal",
                "boats.cal/.git",
                "boats.cal/.git/node",
                "boats.cal/mine",
            ];
            assert_eq!(left[..4], right);
            assert_eq!(case.whys(), [("boats.cal".into(), Why::Repository)]);
        } else {
            assert_eq!(left, ["docs"]);
            assert_eq!(checkouts(&mut case), []);
        }
    }
}

/// Taking the folder around it off this computer takes the checkout too, and so does
/// losing access or being cut off.
#[test]
fn a_checkout_goes_with_the_folder_around_it() {
    for how in ["put away", "no access", "cut off"] {
        let (mut case, _) = with_boats(Connect::Made);
        case.write("plan.md", "one");
        case.settle();
        match how {
            "put away" => {
                let number = case.number;
                case.device(SAM).put_away(number).unwrap();
            }
            "no access" => crate::hold(&case.play.world).share(TOP, "sam", None),
            _ => case.play.actors[SAM].line.cut_off(true),
        }
        if how == "cut off" {
            // It never comes back in this one.
            for _ in 0..3 {
                case.play.actors[SAM].settle().unwrap();
            }
        } else {
            case.settle();
        }
        assert_eq!(case.here(), tree(&[]), "{how}");
        let there = [
            ("boats.cal", None),
            ("docs", None),
            ("plan.md", Some("one")),
        ];
        assert_eq!(case.there(), tree(&there), "{how}");
    }
}

/// Stopping to keep a folder in step leaves everything as it is.
#[test]
fn a_checkout_stays_when_the_folder_is_let_go() {
    let (mut case, _) = with_boats(Connect::Made);
    let number = case.number;
    case.device(SAM).disconnect(number).unwrap();
    case.settle();
    has(&case, &["boats.cal"], &[("docs", None)]);
    assert_eq!(case.device(SAM).folders().unwrap(), []);
}

/// Access to the repository alone is taken away, and given back.
#[test]
fn a_checkout_comes_back_with_the_access() {
    let (mut case, _) = with_boats(Connect::Existing);
    let node = case.node("boats.cal").0;
    {
        let mut world = crate::hold(&case.play.world);
        world.share(node.as_str(), "dana", Some(Level::Write));
        world.limit(&node, true);
    }
    case.settle();
    assert_eq!(case.here(), tree(&[("docs", None)]));
    crate::hold(&case.play.world).limit(&node, false);
    case.settle();
    has(&case, &["boats.cal"], &[("docs", None)]);
}

/// A repository can also have a folder by itself, wherever somebody wants it.
#[test]
fn a_repository_can_be_anywhere() {
    let mut case = Case::new();
    let git = Arc::new(StandIn::default());
    case.device(SAM).look_after(git);
    let place = tempfile::tempdir().unwrap();
    let at = place.path().canonicalize().unwrap().join("boats");
    makes(&mut case, "boats.cal");
    case.play.settle_all().unwrap();
    let node = case.node("boats.cal").0;
    let number = checkouts(&mut case).remove(0).id;
    case.device(SAM).put_away(number).unwrap();
    case.settle();
    case.device(SAM).disconnect(number).unwrap();
    let new = case.device(SAM).connect(&node.into(), &at, Connect::Made);
    let new = new.unwrap();
    case.settle();
    assert!(at.join("README").exists());
    assert_eq!(case.here(), tree(&[]), "once is enough");
    fs::write(at.join("mine"), "work").unwrap();
    case.settle();
    case.device(SAM).put_away(new).unwrap();
    case.settle();
    let one = checkouts(&mut case).remove(0);
    assert_eq!(one.state, FolderState::PutAway { kept: 1 });
    assert!(at.join("mine").exists());
}

/// Tests are worth something only if they fail when it is wrong.
#[test]
fn flaws_with_checkouts_are_noticed() {
    let flaw = "throws a repository away for everybody";
    let test = removing_a_checkout_throws_nothing_away;
    let done = std::panic::catch_unwind(|| super::faults::with_flaw(Some(flaw), test));
    assert!(done.is_err(), "nobody noticed: {flaw}");
}
