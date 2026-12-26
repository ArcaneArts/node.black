//! What a repository is, as plain data.

use nbk_driver::*;

pub const TIP: &str = "tip";
pub const ABOUT: &str = "about";
pub const RULE: &str = "rule";
pub const TIDY: &str = "tidy";
pub const PULL: &str = "pull";
pub const REVIEW: &str = "review";
pub const CHECK: &str = "check";
pub const VIEWED: &str = "viewed";
pub const RELEASE: &str = "release";
pub const RELEASE_FILE: &str = "release_file";
pub const MIRROR: &str = "mirror";

/// The ways to bring a pull request in.
pub const WAYS: [&str; 3] = ["merge", "squash", "rebase"];

pub fn text(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Text)
}
pub fn yes(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Bool)
}
pub fn number(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Number)
}
pub fn any(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Any)
}

/// An action that only answers a question.
pub fn look(id: &str, name: &str, input: Vec<FieldDef>) -> ActionDef {
    ActionDef::new(id, name)
        .needs(Level::Read)
        .now()
        .input(input)
}

/// An action that changes branches or tags.
fn change(id: &str, name: &str, input: Vec<FieldDef>) -> ActionDef {
    ActionDef::new(id, name).undone_by_driver().input(input)
}

pub fn one_of(id: &str, name: &str, all: &[&str]) -> FieldDef {
    let all = all.iter().map(|one| (*one).to_owned()).collect();
    FieldDef::new(id, name, Holds::OneOf(all))
}
pub fn many(id: &str, name: &str, holds: Holds) -> FieldDef {
    FieldDef::new(id, name, Holds::Many(Box::new(holds)))
}

fn rule_fields() -> Vec<FieldDef> {
    let ways = WAYS.map(str::to_owned).to_vec();
    vec![
        text("branches", "Branches").required(),
        yes("keep_history", "Commits cannot be taken out"),
        yes("keep", "Cannot be removed"),
        yes("through_pull", "Changes only through a pull request"),
        number("approvals", "Approvals needed"),
        yes("fresh", "New commits need new approvals"),
        many("checks", "Checks that have to pass", Holds::Text),
        many("ways", "Ways to merge", Holds::OneOf(ways)),
        many("except", "Except for", Holds::User),
    ]
}

pub fn manifest() -> Manifest {
    Manifest {
        id: "repository".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        contract: CONTRACT,
        kinds: vec![Kind {
            input: vec![
                text("main", "Main branch"),
                yes("readme", "Begin with a README"),
                FieldDef::new("bundle", "From a Git bundle", Holds::Blob),
            ],
            // Everything else in the folder is found through these. Unfinished
            // work needs the objects too, so it goes before them.
            copy_last: vec!["unfinished".into(), "objects".into()],
            records: [records(), super::runs::kind::records()].concat(),
            actions: [
                looks(),
                changes(),
                rules(),
                pulls(),
                releases(),
                mirror(),
                super::runs::kind::actions(),
            ]
            .concat(),
            activity: activity(),
            runners: [
                vec![
                    RunnerDef::new(TIDY, When::Changed),
                    // The other host can be slow, and nobody waits for it.
                    RunnerDef::new(MIRROR, When::Changed).beside(),
                ],
                super::runs::kind::runners(),
            ]
            .concat(),
            provides: vec![Provides {
                shape: "changes".into(),
                record: PULL.into(),
                fields: [
                    ("title", "title"),
                    ("state", "state"),
                    ("from", "author"),
                    ("at", "opened"),
                ]
                .map(|(shape, field)| (shape.into(), field.into()))
                .into(),
            }],
            notices: notices(),
            ..Kind::new("repository", "Repository", SyncWay::Own)
        }],
    }
}

fn records() -> Vec<RecordDef> {
    vec![
        // Where a branch or tag was when somebody last looked.
        RecordDef::new(
            TIP,
            vec![
                text("name", "Name").required().indexed(),
                text("commit", "Commit").required(),
                FieldDef::new("moved", "Moved", Holds::Time).indexed(),
                FieldDef::new("by", "By", Holds::User),
                text(MARK, "How they came in"),
            ],
        ),
        // There is one of these.
        RecordDef::new(ABOUT, vec![text("main", "Main branch").required()]),
        RecordDef::new(RULE, rule_fields()),
        RecordDef::new(
            PULL,
            vec![
                number("number", "Number").required().indexed(),
                text("title", "Title").required(),
                text("text", "Text"),
                FieldDef::new("author", "Author", Holds::User).required(),
                text(MARK, "How they came in"),
                text("from", "From").required(),
                text("into", "Into").required(),
                // Its newest commit. Once it is over, the last one it had.
                text("head", "Newest commit").required().indexed(),
                // Once it is over, the commit where it had split.
                text("base", "Split at"),
                one_of("state", "State", &["open", "merged", "closed"])
                    .required()
                    .indexed(),
                yes("draft", "Draft"),
                many("reviewers", "Reviewers", Holds::User),
                many("labels", "Labels", Holds::Text),
                FieldDef::new("opened", "Opened", Holds::Time).indexed(),
                FieldDef::new("changed", "Changed", Holds::Time).indexed(),
                // Workflows that this starts run for them.
                FieldDef::new("touched", "Changed by", Holds::User).keeps_count(),
                FieldDef::new("ended", "Ended", Holds::Time),
                FieldDef::new("by", "Ended by", Holds::User),
                text("merged", "Merged as"),
                one_of("how", "Merged by", &WAYS),
            ],
        ),
        // What one person says about a pull request. They need no more than Read.
        RecordDef::new(
            REVIEW,
            vec![
                text("pull", "Pull request").required().indexed(),
                FieldDef::new("who", "Who", Holds::User).required(),
                one_of("says", "Says", &["approved", "changes", "comment"]).required(),
                text("text", "Text"),
                text("commit", "At").required(),
                FieldDef::new("at", "When", Holds::Time).required(),
                // The branch it was for. An approval for one is none for another.
                text("into", "Into"),
                // Only who could merge it can clear it.
                yes("counts", "Counts"),
            ],
        )
        .of("who"),
        // What a program outside says about a commit.
        RecordDef::new(
            CHECK,
            vec![
                text("commit", "Commit").required().indexed(),
                text("name", "Name").required(),
                one_of("state", "State", &CHECK_STATES).required(),
                text("link", "Link"),
                text("text", "Text"),
                FieldDef::new("at", "When", Holds::Time).required(),
                FieldDef::new("by", "Reported by", Holds::User),
                // The run and the job it is from, if it is one of ours.
                text("run", "Run"),
                text("job", "Job"),
            ],
        ),
        RecordDef::new(
            RELEASE,
            vec![
                text("tag", "Tag").required().indexed(),
                text("title", "Title").required(),
                text("text", "Text"),
                text("commit", "Commit").required(),
                yes("draft", "Draft"),
                yes("early", "Not for everyone yet"),
                FieldDef::new("author", "By", Holds::User),
                FieldDef::new("at", "When", Holds::Time).indexed(),
            ],
        ),
        RecordDef::new(
            RELEASE_FILE,
            vec![
                text("release", "Release").required().indexed(),
                text("name", "Name").required(),
                FieldDef::new("file", "File", Holds::Blob).required(),
                FieldDef::new("at", "When", Holds::Time),
            ],
        ),
        // There is at most one of these.
        RecordDef::new(
            MIRROR,
            vec![
                text("address", "Address").required(),
                text("user", "Name there"),
                one_of("state", "State", &["fine", "apart", "stuck"]),
                text("why", "Why"),
                FieldDef::new("at", "Last time", Holds::Time),
                FieldDef::new("again", "Next time", Holds::Time),
                // Where we put each branch and tag there.
                any("sent", "Sent"),
            ],
        ),
        // A file somebody has looked at, with the contents it had then.
        RecordDef::new(
            VIEWED,
            vec![
                text("pull", "Pull request").required().indexed(),
                text("path", "Path").required(),
                text("contents", "Contents"),
            ],
        )
        .personal(),
    ]
}

fn looks() -> Vec<ActionDef> {
    let page = || vec![number("skip", "Skip"), number("limit", "At most")];
    let at = || text("at", "Branch or commit");
    let path = || text("path", "Path");
    let with = |mut some: Vec<FieldDef>, more: Vec<FieldDef>| {
        some.extend(more);
        some
    };
    vec![
        look(
            "branches",
            "List branches",
            with(
                vec![text("named", "Named"), text("against", "Compare with")],
                page(),
            ),
        ),
        look("tags", "List tags", vec![]),
        look(
            "commits",
            "List commits",
            vec![
                many("from", "From", Holds::Text),
                many("without", "Without", Holds::Text),
                any("after", "After"),
                number("limit", "At most"),
            ],
        ),
        look("commit", "Show a commit", vec![at().required()]),
        look(
            "history",
            "History of a file",
            with(vec![at(), path()], page()),
        ),
        look(
            "find_commits",
            "Search history",
            with(
                vec![
                    at(),
                    path(),
                    text("message", "Message"),
                    text("author", "Author"),
                    text("changed", "Added or removed"),
                    FieldDef::new("since", "Since", Holds::Time),
                    FieldDef::new("until", "Until", Holds::Time),
                ],
                page(),
            ),
        ),
        look(
            "compare",
            "Compare",
            vec![
                text("base", "Base").required(),
                text("head", "Head").required(),
            ],
        ),
        look(
            "changes",
            "Changed files",
            with(
                vec![text("from", "From"), text("to", "To").required()],
                page(),
            ),
        ),
        look(
            "diff",
            "Changed lines",
            vec![
                text("old", "Old contents"),
                text("new", "New contents"),
                number("around", "Lines around"),
                number("lines", "At most"),
                yes("ignore_spaces", "Ignore spaces"),
            ],
        ),
        look(
            "blame",
            "Who wrote this",
            vec![
                at(),
                path().required(),
                number("line", "From line"),
                number("count", "Lines"),
            ],
        ),
        look(
            "search",
            "Search code",
            with(
                vec![
                    at(),
                    text("text", "Text").required(),
                    yes("pattern", "Is a pattern"),
                    yes("exact", "Capital letters matter"),
                    yes("word", "Whole words"),
                    many("inside", "Only in", Holds::Text),
                ],
                page(),
            ),
        ),
        look(
            "find_files",
            "Find files",
            vec![at(), text("words", "Words"), number("limit", "At most")],
        ),
        look(
            "last_changes",
            "Last change of each file",
            vec![at(), path()],
        ),
    ]
}

fn changes() -> Vec<ActionDef> {
    let message = || text("message", "Message");
    vec![
        change(
            "write_file",
            "Write a file",
            vec![
                text("text", "Text"),
                FieldDef::new("file", "File", Holds::Blob),
                text("seen", "The commit you saw"),
                message(),
            ],
        )
        .below(),
        change(
            "remove_file",
            "Remove a file",
            vec![text("seen", "The commit you saw"), message()],
        )
        .below(),
        change(
            "move_file",
            "Move a file",
            vec![
                text("to", "New path").required(),
                text("seen", "The commit you saw"),
                message(),
            ],
        )
        .below(),
        change(
            "write_files",
            "Change several files",
            vec![
                text("branch", "Branch").required(),
                any("files", "Files").required(),
                text("seen", "The commit you saw"),
                message(),
            ],
        ),
        change(
            "make_branch",
            "New branch",
            vec![text("name", "Name").required(), text("from", "From")],
        ),
        change(
            "rename_branch",
            "Rename branch",
            vec![
                text("name", "Name").required(),
                text("to", "New name").required(),
            ],
        ),
        change(
            "remove_branch",
            "Remove branch",
            vec![text("name", "Name").required()],
        ),
        change(
            "make_tag",
            "New tag",
            vec![text("name", "Name").required(), text("on", "On"), message()],
        ),
        change(
            "remove_tag",
            "Remove tag",
            vec![text("name", "Name").required()],
        ),
        change(
            "set_main",
            "Make this the main branch",
            vec![text("name", "Name").required()],
        )
        .needs(Level::Admin),
    ]
}

fn rules() -> Vec<ActionDef> {
    vec![
        ActionDef::new("add_rule", "Protect branches")
            .needs(Level::Admin)
            .input(rule_fields()),
        ActionDef::new("change_rule", "Change protection")
            .needs(Level::Admin)
            .on(RULE)
            .input(rule_fields()),
        ActionDef::new("remove_rule", "Remove protection")
            .needs(Level::Admin)
            .on(RULE),
    ]
}

fn releases() -> Vec<ActionDef> {
    let about = || {
        vec![
            text("title", "Title"),
            text("text", "Text"),
            yes("draft", "Draft"),
            yes("early", "Not for everyone yet"),
        ]
    };
    let mut new = vec![text("tag", "Tag").required(), text("on", "On")];
    new.extend(about());
    vec![
        change("make_release", "New release", new),
        ActionDef::new("change_release", "Edit")
            .on(RELEASE)
            .input(about()),
        ActionDef::new("remove_release", "Remove").on(RELEASE),
        ActionDef::new("add_release_file", "Add a file")
            .on(RELEASE)
            .input(vec![
                text("name", "Name").required(),
                FieldDef::new("file", "File", Holds::Blob).required(),
            ]),
        ActionDef::new("remove_release_file", "Remove").on(RELEASE_FILE),
        look(
            "release_notes",
            "What is new",
            vec![text("on", "On"), text("since", "Since")],
        ),
        look("unfinished", "Your unfinished work", vec![]),
    ]
}

fn mirror() -> Vec<ActionDef> {
    vec![
        ActionDef::new("set_mirror", "Copy to another host")
            .needs(Level::Admin)
            .now()
            .input(vec![
                text("address", "Address").required(),
                text("user", "Name there"),
                FieldDef::new("password", "Password or key", Holds::Secret),
            ]),
        ActionDef::new("remove_mirror", "Stop copying")
            .needs(Level::Admin)
            .now(),
    ]
}

const CHECK_STATES: [&str; 5] = ["waiting", "running", "passed", "failed", "skipped"];

fn pulls() -> Vec<ActionDef> {
    let message = || text("message", "Message");
    let solved = || any("solved", "Answers to conflicts");
    let how = || one_of("how", "How", &WAYS);
    let seen = || text("seen", "The commit you saw");
    let seen_into = || text("seen_into", "The commit you saw on the other branch");
    vec![
        ActionDef::new("open_pull", "New pull request")
            .now()
            .input(vec![
                text("title", "Title").required(),
                text("text", "Text"),
                text("from", "From").required(),
                text("into", "Into"),
                yes("draft", "Draft"),
                many("reviewers", "Reviewers", Holds::User),
                many("labels", "Labels", Holds::Text),
            ]),
        ActionDef::new("change_pull", "Edit").on(PULL).input(vec![
            text("title", "Title"),
            text("text", "Text"),
            text("into", "Into"),
            yes("draft", "Draft"),
            many("reviewers", "Reviewers", Holds::User),
            many("labels", "Labels", Holds::Text),
        ]),
        ActionDef::new("close_pull", "Close").on(PULL),
        ActionDef::new("reopen_pull", "Open again").on(PULL).now(),
        look("pull_state", "Can it be merged", vec![how()]).on(PULL),
        look(
            "conflicts",
            "Conflicts",
            vec![
                how(),
                solved(),
                number("skip", "Skip"),
                number("limit", "At most"),
            ],
        )
        .on(PULL),
        look(
            "follow_lines",
            "Where these lines are now",
            vec![any("places", "Places")],
        )
        .on(PULL),
        ActionDef::new("review", "Review")
            .on(PULL)
            .needs(Level::Read)
            .now()
            .input(vec![
                one_of("says", "Says", &["approved", "changes", "comment"]).required(),
                text("text", "Text"),
                seen(),
            ]),
        ActionDef::new("view_file", "Seen")
            .on(PULL)
            .needs(Level::Read)
            .input(vec![
                text("path", "Path").required(),
                text("contents", "Contents"),
                yes("on", "Seen").required(),
            ]),
        change(
            "merge_pull",
            "Merge",
            vec![how(), seen(), seen_into(), message(), solved()],
        )
        .on(PULL),
        change(
            "catch_up_pull",
            "Bring up to date",
            vec![seen(), seen_into(), solved(), message()],
        )
        .on(PULL),
        change(
            "apply_suggestions",
            "Apply",
            vec![any("suggestions", "Suggestions").required(), message()],
        )
        .on(PULL),
        ActionDef::new("report_check", "Report a check")
            .now()
            .input(vec![
                text("commit", "Commit").required(),
                text("name", "Name").required(),
                one_of("state", "State", &CHECK_STATES).required(),
                text("link", "Link"),
                text("text", "Text"),
            ]),
    ]
}

fn notices() -> Vec<NoticeDef> {
    [
        ("mentioned", "{who} mentioned you in {title}: {text}"),
        ("asked", "{who} asks you to review {title}"),
        ("approved", "{who} approved {title}"),
        ("wants_changes", "{who} wants changes to {title}"),
        ("reviewed", "{who} wrote about {title}"),
        ("merged", "{title} was merged"),
        ("closed", "{title} was closed"),
        ("failed", "reported that {name} failed on {title}"),
        ("mirror_stuck", "The copy at {address} is not in step"),
    ]
    .into_iter()
    .chain(super::runs::kind::NOTICES)
    .map(|(id, text)| NoticeDef::new(id, text))
    .collect()
}

fn activity() -> Vec<ActivityDef> {
    [
        ("made", "made the repository"),
        ("imported", "brought in {branches} branches"),
        ("pushed", "pushed {count} commits to {name}"),
        ("pushed_one", "pushed a commit to {name}"),
        ("rewrote", "replaced commits on {name}"),
        ("made_branch", "made the branch {name}"),
        ("removed_branch", "removed the branch {name}"),
        ("renamed_branch", "renamed the branch {name} to {to}"),
        ("made_tag", "made the tag {name}"),
        ("moved_tag", "moved the tag {name}"),
        ("removed_tag", "removed the tag {name}"),
        ("moved_many", "changed {count} branches and tags"),
        ("wrote", "changed {files} on {name}"),
        ("took_back", "took back a change to {name}"),
        ("set_main", "made {main} the main branch"),
        ("opened", "opened pull request {number}, {title}"),
        ("changed_pull", "changed pull request {number}, {title}"),
        ("closed", "closed pull request {number}, {title}"),
        ("reopened", "opened pull request {number} again, {title}"),
        ("merged", "merged pull request {number}, {title}"),
        ("approved", "approved pull request {number}, {title}"),
        (
            "wants_changes",
            "wants changes to pull request {number}, {title}",
        ),
        ("reviewed", "wrote about pull request {number}, {title}"),
        (
            "caught_up",
            "brought pull request {number} up to date, {title}",
        ),
        (
            "applied",
            "applied suggestions to pull request {number}, {title}",
        ),
        ("checked", "reported {name} on {short}: {state}"),
        ("released", "released {title}"),
        ("changed_release", "changed the release {title}"),
        ("removed_release", "removed the release {title}"),
        ("added_file", "added {name} to the release {title}"),
        ("removed_file", "removed {name} from a release"),
        ("mirrored", "set up a copy at {address}"),
        ("unmirrored", "stopped the copy at {address}"),
        ("mirror_done", "brought the copy at {address} in step"),
        (
            "mirror_stuck",
            "could not bring the copy at {address} in step",
        ),
        ("protected", "protected {branches}"),
        ("changed_rule", "changed the protection of {branches}"),
        ("unprotected", "stopped protecting {branches}"),
    ]
    .into_iter()
    .chain(super::runs::kind::ACTIVITY)
    .map(|(id, text)| ActivityDef::new(id, text))
    .collect()
}
