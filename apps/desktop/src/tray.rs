//! What the tray shows: one glance, and the few lines in its window.

use crate::engine::{Decide, Folder, FolderState, Note, Problem, Status, Trouble, Why};
use crate::say;
use nbk_core::{NodeId, Time};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// More than this many moving things are only counted. Nobody reads 400 lines that change.
const MOVING: usize = 5;
/// How much of what changed last is shown.
const LATELY: usize = 6;

/// All of it in one shape. The icon draws this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Glance {
    /// Nobody is signed in, or not any more.
    #[default]
    SignedOut,
    /// Somebody paused it.
    Paused,
    /// Something does not go on without this person.
    Stuck,
    /// The server does not answer.
    Offline,
    /// Something is on its way.
    Moving,
    /// Everything here is the same as on the server.
    InStep,
}

/// Everything the window of the tray shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Tray {
    /// All of it in one shape.
    pub glance: Glance,
    /// The same in a few words.
    pub title: String,
    /// One more line, if there is something to add.
    pub note: Option<String>,
    /// Whether it is paused, which can be true while something is stuck as well.
    pub paused: bool,
    /// When a pause ends by itself. The window says it by the clock of this person.
    pub resumes: Option<Time>,
    /// What is stuck or needs to be known, most important first.
    pub needs: Vec<Need>,
    /// What is on its way.
    pub moving: Vec<MovingRow>,
    /// How many more are on their way or wait their turn.
    pub more: usize,
    /// What changed last, newest first.
    pub lately: Vec<Happened>,
    /// The folders on this disk.
    pub folders: Vec<FolderRow>,
}

/// Something that is stuck, or that somebody should know.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Need {
    /// The same for as long as it is there.
    pub id: String,
    /// What it is about.
    pub name: String,
    /// What is wrong, in plain words.
    pub why: String,
    /// Whether it does not go on without this person. Otherwise it is only good to know.
    pub asks: bool,
    /// Whether it is worth a notice of the system.
    #[serde(skip)]
    pub tells: bool,
    /// What to do about it, the best one first.
    pub does: Vec<Button>,
}

/// Something to press.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Button {
    /// The words on it.
    pub label: String,
    /// What happens.
    pub does: Does,
}

/// Everything the tray can do about something. The window hands it back as it came.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Does {
    /// Opens the page for signing in.
    SignIn,
    /// Opens a node in the app.
    Open {
        /// Which one.
        node: NodeId,
    },
    /// Opens a node in the app with its sharing.
    Sharing {
        /// Which one.
        node: NodeId,
    },
    /// Shows a file or folder in Finder, or whatever this system has.
    Show {
        /// Where it is.
        path: PathBuf,
    },
    /// Asks where a folder is now.
    Find {
        /// Which one.
        folder: String,
    },
    /// Says what it means that much of a folder is gone.
    Decide {
        /// Which one.
        folder: String,
        /// What it means.
        what: Decide,
    },
    /// Stops keeping a folder in step. The files stay.
    LetGo {
        /// Which one.
        folder: String,
    },
    /// Tries again now.
    Again,
    /// Asks where to put work that only this computer still has.
    Save {
        /// The note about it.
        note: i64,
    },
    /// Takes a note away. If it is about work that only this computer has, that goes too.
    Dismiss {
        /// Which one.
        note: i64,
    },
    /// Opens the settings of the system, where it says which app may open what.
    Settings,
}

/// Something on its way.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MovingRow {
    /// The same for as long as it moves.
    pub id: String,
    /// The node, if the server has it.
    pub node: Option<NodeId>,
    /// What it is called.
    pub name: String,
    /// Whether it goes to the server.
    pub up: bool,
    /// How big it is.
    pub bytes: u64,
    /// How much of it is there, from 0 to 1.
    pub progress: f64,
}

/// Something that changed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Happened {
    /// The node.
    pub node: NodeId,
    /// What it is called.
    pub name: String,
    /// What was done, and by whom: `Changed by Dana`.
    pub did: String,
    /// When.
    pub at: Time,
}

/// A folder on this disk.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FolderRow {
    /// Which one.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// Where it is, as people write it.
    pub place: String,
    /// Where it is.
    pub path: PathBuf,
    /// What it is in step with.
    pub node: NodeId,
    /// How it is doing, if there is something to say.
    pub says: Option<String>,
}

impl Tray {
    /// How many things do not go on without this person.
    pub fn asks(&self) -> usize {
        self.needs.iter().filter(|need| need.asks).count()
    }

    /// One line, for whoever holds the pointer over the icon.
    pub fn line(&self) -> String {
        match &self.note {
            Some(note) => format!("node.black: {}. {note}", self.title),
            None => format!("node.black: {}", self.title),
        }
    }
}

/// Works out what to show. `resumes` is when a pause ends.
pub fn tray(status: &Status, resumes: Option<Time>, home: Option<&Path>) -> Tray {
    let needs = needs(status, home);
    let asks = needs.iter().filter(|need| need.asks).count();
    let wait = status.waiting + status.coming;
    let moving: Vec<MovingRow> = status.moving.iter().take(MOVING).map(moving_row).collect();
    let on_its_way = wait.max(status.moving.len());

    let (glance, title, note) = if status.signed_out {
        let note = "Nothing is synced until you sign in".to_owned();
        (Glance::SignedOut, "Signed out".to_owned(), Some(note))
    } else if status.paused {
        let note = match wait {
            0 => None,
            1 => Some("One change waits".to_owned()),
            many => Some(format!("{many} changes wait")),
        };
        (Glance::Paused, "Paused".to_owned(), note)
    } else if asks > 0 {
        let title = match asks {
            1 => "One thing needs you".to_owned(),
            many => format!("{many} things need you"),
        };
        let note = (on_its_way > 0).then(|| "Everything else goes on".to_owned());
        (Glance::Stuck, title, note)
    } else if !status.online {
        let note = match wait {
            0 => format!("What is on {} still works", say::HERE),
            1 => "One change goes out when it is back".to_owned(),
            many => format!("{many} changes go out when it is back"),
        };
        (Glance::Offline, "No connection".to_owned(), Some(note))
    } else if on_its_way > 0 {
        let title = match on_its_way {
            1 => "One thing on its way".to_owned(),
            many => format!("{many} things on their way"),
        };
        (Glance::Moving, title, left(status).map(say::time_left))
    } else {
        (Glance::InStep, "Everything is in step".to_owned(), None)
    };

    Tray {
        glance,
        title,
        note,
        paused: status.paused,
        resumes: resumes.filter(|_| status.paused),
        needs,
        more: on_its_way.saturating_sub(moving.len()),
        moving,
        lately: status.lately.iter().take(LATELY).map(happened).collect(),
        folders: status
            .folders
            .iter()
            .map(|one| folder_row(one, home))
            .collect(),
    }
}

/// The seconds until everything that moves is there. Nothing if nobody can tell, because more
/// waits than what is moving, or nothing has arrived yet.
fn left(status: &Status) -> Option<u64> {
    if status.waiting + status.coming > status.moving.len() {
        return None;
    }
    let speed: u64 = status.moving.iter().map(|one| one.speed).sum();
    let bytes: u64 = status
        .moving
        .iter()
        .map(|one| one.bytes.saturating_sub(one.done))
        .sum();
    (speed > 0).then(|| bytes / speed)
}

fn moving_row(one: &crate::Moving) -> MovingRow {
    let progress = match one.bytes {
        0 => 0.0,
        bytes => (one.done as f64 / bytes as f64).clamp(0.0, 1.0),
    };
    MovingRow {
        id: one.id.to_string(),
        node: one.node.clone(),
        name: one.name.clone(),
        up: one.up,
        bytes: one.bytes,
        progress,
    }
}

fn happened(one: &crate::Change) -> Happened {
    let who = one.who.as_deref().unwrap_or("you");
    let did = say::sentence(&format!("{} by {who}", one.did));
    Happened {
        node: one.node.clone(),
        name: one.name.clone(),
        did: did.trim_end_matches('.').to_owned(),
        at: one.at,
    }
}

fn folder_row(one: &Folder, home: Option<&Path>) -> FolderRow {
    let says = match one.state {
        FolderState::InStep => None,
        FolderState::Working if one.left == 0 => Some("Looking for changes".into()),
        FolderState::Working => Some(format!("{} left", say::count(one.left, "file"))),
        FolderState::Away => Some("Not found".into()),
        FolderState::Asks { .. } => Some("Waits for you".into()),
        FolderState::Lost => Some("No access any more".into()),
        FolderState::PutAway { kept } => Some(format!("{} stayed", say::count(kept, "file"))),
    };
    FolderRow {
        id: one.id.clone(),
        name: one.name.clone(),
        place: say::place(&one.path, home),
        path: one.path.clone(),
        node: one.node.clone(),
        says,
    }
}

fn button(label: &str, does: Does) -> Button {
    let label = label.to_owned();
    Button { label, does }
}

fn needs(status: &Status, home: Option<&Path>) -> Vec<Need> {
    let mut all = Vec::new();
    if let Some(trouble) = &status.trouble {
        let why = match trouble {
            Trouble::Full => "Nothing can come down until there is room.".to_owned(),
            Trouble::Broken(why) => say::sentence(why),
        };
        let name = match trouble {
            Trouble::Full => format!("The disk of {} is full", say::HERE),
            Trouble::Broken(_) => "node.black cannot work here".to_owned(),
        };
        all.push(Need {
            id: "here".into(),
            name,
            why,
            asks: true,
            tells: true,
            does: vec![button("Try again", Does::Again)],
        });
    }
    for folder in &status.folders {
        all.extend(of_folder(folder, home));
    }
    for (at, one) in status.stuck.iter().enumerate() {
        let open = one.node.clone().map(|node| match &one.why {
            nbk_core::Error::NoAccess { .. } => button("See who decides", Does::Sharing { node }),
            _ => button("Open", Does::Open { node }),
        });
        let id = one
            .node
            .as_ref()
            .map_or(at.to_string(), ToString::to_string);
        all.push(Need {
            id: format!("stuck {id}"),
            name: one.name.clone(),
            why: format!(
                "{} Your change is still only on {}.",
                say::refused(&one.why),
                say::HERE
            ),
            asks: true,
            tells: true,
            does: open
                .into_iter()
                .chain([button("Try again", Does::Again)])
                .collect(),
        });
    }
    all.extend(status.notes.iter().map(|(id, note)| of_note(*id, note)));
    // What asks comes first, and the most important of that before the rest. Apart from that, the
    // order stays as it was.
    all.sort_by_key(|need| (!need.asks, !need.tells));
    for need in &mut all {
        need.name = say::short(&need.name);
    }
    all
}

fn of_folder(folder: &Folder, home: Option<&Path>) -> Vec<Need> {
    let id = || folder.id.clone();
    let place = say::place(&folder.path, home);
    let let_go = button("Stop syncing it", Does::LetGo { folder: id() });
    let whole = match folder.state {
        FolderState::InStep | FolderState::Working | FolderState::PutAway { .. } => None,
        FolderState::Away => Some((
            format!("It is not at {place} any more. Nothing was removed on the server."),
            vec![
                button("Show where it is", Does::Find { folder: id() }),
                let_go,
            ],
        )),
        FolderState::Asks { gone, of } => {
            let what = match gone == of {
                true => format!("All {of} files in {place} are gone"),
                false => format!("{gone} of {of} files in {place} are gone"),
            };
            let decide = |what| Does::Decide { folder: id(), what };
            Some((
                format!("{what}. The server still has them."),
                vec![
                    button("Put them back", decide(Decide::PutBack)),
                    button("Move them to the trash", decide(Decide::RemoveEverywhere)),
                ],
            ))
        }
        FolderState::Lost => Some((
            format!("You cannot open it on the server any more. Your files are still in {place}."),
            vec![
                let_go,
                button(
                    "Show the files",
                    Does::Show {
                        path: folder.path.clone(),
                    },
                ),
            ],
        )),
    };
    let whole = whole.or(match folder.state {
        FolderState::PutAway { kept } => Some((
            format!(
                "It is not synced any more. {} stayed in {place}, because the server does not have {}.",
                say::count(kept, "file"),
                if kept == 1 { "it" } else { "them" },
            ),
            vec![
                button(
                    "Show the files",
                    Does::Show {
                        path: folder.path.clone(),
                    },
                ),
                button("Leave them there", Does::LetGo { folder: id() }),
            ],
        )),
        _ => None,
    });
    let mut all: Vec<Need> = whole
        .map(|(why, does)| Need {
            id: format!("folder {}", folder.id),
            name: folder.name.clone(),
            why,
            asks: true,
            // A disk that is unplugged every evening is no news.
            tells: folder.state != FolderState::Away,
            does,
        })
        .into_iter()
        .collect();
    // While the folder itself is not there, its files are not the problem.
    if all.is_empty() {
        all.extend(of_files(folder));
    }
    all
}

/// One line for each kind of problem. A hundred files with the same one are one line.
fn of_files(folder: &Folder) -> Vec<Need> {
    let mut kinds: Vec<(&Why, Vec<&str>)> = Vec::new();
    for Problem { file, why } in &folder.problems {
        match kinds.iter_mut().find(|(known, _)| *known == why) {
            Some((_, files)) => files.push(file),
            None => kinds.push((why, vec![file])),
        }
    }
    let row = |(why, files): (&Why, Vec<&str>)| {
        let (name, says) = say::problem(&files, why);
        let path = folder.path.join(files.first().copied().unwrap_or_default());
        // On this disk there is nothing to show for a name it cannot have.
        let here = !matches!(why, Why::Name | Why::TooLong | Why::SameName(_));
        let does = match why {
            Why::NotAllowed if cfg!(target_os = "macos") => button("Allow it", Does::Settings),
            _ if here => button("Show it", Does::Show { path }),
            _ => button(
                "Open the folder",
                Does::Open {
                    node: folder.node.clone(),
                },
            ),
        };
        // Left out on purpose. Good to know, and nothing to do about it.
        let fine = matches!(why, Why::Leads | Why::Repository | Why::Elsewhere);
        Need {
            id: format!(
                "files {} {}",
                folder.id,
                files.first().copied().unwrap_or_default()
            ),
            name: format!("{name} in {}", folder.name),
            why: says,
            asks: !fine,
            tells: false,
            does: vec![does],
        }
    };
    kinds.into_iter().map(row).collect()
}

fn of_note(id: i64, note: &Note) -> Need {
    let done = button("Got it", Does::Dismiss { note: id });
    let open = |node: &NodeId| button("Open", Does::Open { node: node.clone() });
    let (name, why, asks, does) = match note {
        Note::BothKept { node, name, fresh } => (
            name,
            format!("Changed here and elsewhere. Both are kept, yours as {fresh}."),
            false,
            vec![open(node), done],
        ),
        Note::Spared { node, name } => (
            name,
            "You threw it away while somebody changed it, so it is still there.".to_owned(),
            false,
            vec![open(node), done],
        ),
        Note::Kept { name } => (
            name,
            format!(
                "The folder it was in is closed to you now. Only {} has your version.",
                say::HERE
            ),
            true,
            vec![
                button("Save it somewhere", Does::Save { note: id }),
                button("Throw it away", Does::Dismiss { note: id }),
            ],
        ),
        Note::Refused { node, name, why } => (
            name,
            format!("{} Your change was taken back.", say::refused(why)),
            true,
            node.iter().map(open).chain([done]).collect(),
        ),
    };
    Need {
        id: format!("note {id}"),
        name: name.clone(),
        why,
        asks,
        // Work that has a second version, or none at the server, is worth knowing at once.
        tells: !matches!(note, Note::Spared { .. }),
        does,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Moving, Scene, StandIn, Stuck};
    use nbk_core::{Error, Level};

    fn scene(which: Scene) -> Status {
        StandIn::new(which).now()
    }
    fn show(status: &Status) -> Tray {
        tray(status, None, Some(Path::new("/Users/sam")))
    }

    #[test]
    fn each_scene_says_what_is_going_on() {
        let title = |which| {
            let it = show(&scene(which));
            (it.glance, it.title, it.note.unwrap_or_default())
        };
        let all = [
            (Scene::InStep, Glance::InStep, "Everything is in step", ""),
            (
                Scene::Moving,
                Glance::Moving,
                "3 things on their way",
                "Less than a minute left",
            ),
            (Scene::Stuck, Glance::Stuck, "3 things need you", ""),
            (
                Scene::Offline,
                Glance::Offline,
                "No connection",
                "4 changes go out when it is back",
            ),
            (
                Scene::SignedOut,
                Glance::SignedOut,
                "Signed out",
                "Nothing is synced until you sign in",
            ),
            (Scene::New, Glance::InStep, "Everything is in step", ""),
        ];
        for (which, glance, words, note) in all {
            assert_eq!(title(which), (glance, words.into(), note.into()));
        }
    }

    #[test]
    fn a_pause_says_what_waits_and_when_it_ends() {
        let mut now = scene(Scene::InStep);
        now.paused = true;
        now.waiting = 2;
        assert_eq!(show(&now).note.as_deref(), Some("2 changes wait"));
        assert_eq!(tray(&now, Some(5), None).resumes, Some(5));
        now.waiting = 0;
        assert_eq!(show(&now).note, None);
        let going = Status {
            paused: false,
            ..now.clone()
        };
        assert_eq!(tray(&going, Some(5), None).resumes, None);
        // What is stuck can be solved during a pause, so it stays in sight.
        now.stuck = scene(Scene::Stuck).stuck;
        let paused = show(&now);
        assert_eq!((paused.glance, paused.asks()), (Glance::Paused, 1));
    }

    #[test]
    fn everything_stuck_has_a_reason_and_something_to_do() {
        for need in show(&scene(Scene::Stuck)).needs {
            assert!(need.why.ends_with('.') && need.why.len() > 10, "{need:?}");
            assert!((1..=2).contains(&need.does.len()), "{need:?}");
        }
    }

    #[test]
    fn what_asks_comes_before_what_is_good_to_know() {
        let needs = show(&scene(Scene::Stuck)).needs;
        let asks: Vec<bool> = needs.iter().map(|need| need.asks).collect();
        assert_eq!(asks, [true, true, true, false]);
        // 214 files that are gone matter more than two names.
        assert_eq!(needs[0].name, "Harbor photos");
    }

    /// A hundred files with one problem are one line, or the window would be nothing else.
    #[test]
    fn the_same_problem_is_said_once() {
        let mut now = scene(Scene::InStep);
        now.folders[0].problems = (0..100)
            .map(|n| Problem {
                file: format!("deep/a:{n}"),
                why: Why::Name,
            })
            .chain([Problem {
                file: "deep/link".into(),
                why: Why::Leads,
            }])
            .collect();
        let tray = show(&now);
        let names: Vec<&str> = tray.needs.iter().map(|need| need.name.as_str()).collect();
        assert_eq!(names, ["100 files in api", "link in api"]);
        assert_eq!(tray.asks(), 1);
        // One of each is one more line, and not a hundred notices.
        assert!(tray.needs.iter().all(|need| !need.tells));
    }

    /// The most important words in here. Nobody may believe that their files are gone, and nobody
    /// may remove them everywhere by pressing the first thing they see.
    #[test]
    fn a_folder_that_is_gone_removes_nothing() {
        let mut now = scene(Scene::Stuck);
        let need = show(&now)
            .needs
            .into_iter()
            .find(|need| need.id.starts_with("folder "))
            .unwrap();
        assert!(
            need.why.contains("All 214 files") && need.why.contains("The server still has them.")
        );
        let first = |need: &Need| need.does[0].does.clone();
        assert!(matches!(
            first(&need),
            Does::Decide {
                what: Decide::PutBack,
                ..
            }
        ));

        now.folders[1].state = FolderState::Away;
        let need = show(&now)
            .needs
            .into_iter()
            .find(|need| need.id.starts_with("folder "))
            .unwrap();
        assert!(
            need.why.contains("Nothing was removed on the server."),
            "{}",
            need.why
        );
        assert!(matches!(first(&need), Does::Find { .. }));
        assert!(
            !need
                .does
                .iter()
                .any(|one| matches!(one.does, Does::Decide { .. }))
        );
    }

    /// "Always sync" was switched off. What the server does not have is still there, and says so.
    #[test]
    fn files_that_stayed_are_not_forgotten() {
        let mut now = scene(Scene::InStep);
        now.folders[0].state = FolderState::PutAway { kept: 2 };
        let need = show(&now).needs.remove(0);
        // Windows writes the rest of the path its own way.
        assert!(
            need.asks && need.why.contains("2 files stayed in ~"),
            "{need:?}"
        );
        let labels: Vec<&str> = need.does.iter().map(|one| one.label.as_str()).collect();
        assert_eq!(labels, ["Show the files", "Leave them there"]);
    }

    /// Taking the note away also takes the last copy away. So it is not called "Got it".
    #[test]
    fn the_last_copy_can_be_saved_before_it_goes() {
        let mut now = scene(Scene::InStep);
        now.notes = vec![(
            3,
            Note::Kept {
                name: "plan.md".into(),
            },
        )];
        let need = show(&now).needs.remove(0);
        let labels: Vec<&str> = need.does.iter().map(|one| one.label.as_str()).collect();
        assert_eq!(labels, ["Save it somewhere", "Throw it away"]);
        assert_eq!(need.does[0].does, Does::Save { note: 3 });
    }

    #[test]
    fn many_moving_things_are_counted() {
        let mut now = scene(Scene::Moving);
        let one = now.moving[0].clone();
        now.moving = (0..9).map(|id| Moving { id, ..one.clone() }).collect();
        now.coming = 400;
        let tray = show(&now);
        assert_eq!(
            (tray.title.as_str(), tray.moving.len(), tray.more),
            ("400 things on their way", 5, 395)
        );
        // Nobody knows how big the other 391 are.
        assert_eq!(tray.note, None);
    }

    #[test]
    fn a_strange_size_is_no_strange_bar() {
        let mut now = scene(Scene::Moving);
        now.moving[0].bytes = 0;
        now.moving[1].done = now.moving[1].bytes + 5;
        let bars: Vec<f64> = show(&now).moving.iter().map(|one| one.progress).collect();
        assert_eq!(bars[..2], [0.0, 1.0]);
    }

    /// The window hands back what it was given, so both sides have to read it the same.
    #[test]
    fn what_a_button_does_survives_the_way_to_the_window() {
        for which in Scene::ALL {
            for button in show(&scene(which.1))
                .needs
                .into_iter()
                .flat_map(|need| need.does)
            {
                let text = serde_json::to_string(&button.does).unwrap();
                assert_eq!(serde_json::from_str::<Does>(&text).unwrap(), button.does);
            }
        }
    }

    #[test]
    fn no_access_leads_to_whoever_decides() {
        let mut now = scene(Scene::InStep);
        let node: NodeId = "budget".parse().unwrap();
        now.stuck = vec![Stuck {
            node: Some(node.clone()),
            name: "budget.csv".into(),
            why: Error::NoAccess {
                needs: Level::Write,
            },
        }];
        let need = show(&now).needs.remove(0);
        assert!(
            need.why
                .starts_with("You can only read it. Your change is still only on this "),
            "{}",
            need.why
        );
        assert_eq!(need.does[0].does, Does::Sharing { node });
    }
}
