//! What a repository is, as plain data.

use nbk_driver::*;

pub const TIP: &str = "tip";
pub const ABOUT: &str = "about";
pub const RULE: &str = "rule";
pub const TIDY: &str = "tidy";

fn text(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Text)
}
fn yes(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Bool)
}
fn number(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Number)
}
fn any(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Any)
}

/// An action that only answers a question.
fn look(id: &str, name: &str, input: Vec<FieldDef>) -> ActionDef {
    ActionDef::new(id, name)
        .needs(Level::Read)
        .now()
        .input(input)
}

/// An action that changes branches or tags.
fn change(id: &str, name: &str, input: Vec<FieldDef>) -> ActionDef {
    ActionDef::new(id, name).undone_by_driver().input(input)
}

fn rule_fields() -> Vec<FieldDef> {
    vec![
        text("branches", "Branches").required(),
        yes("keep_history", "Commits cannot be taken out"),
        yes("keep", "Cannot be removed"),
        yes("through_pull", "Changes only through a pull request"),
        FieldDef::new("except", "Except for", Holds::Many(Box::new(Holds::User))),
    ]
}

pub fn manifest() -> Manifest {
    Manifest {
        id: "repository".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        contract: CONTRACT,
        kinds: vec![Kind {
            // Everything else in the folder is found through these.
            copy_last: vec!["objects".into()],
            records: records(),
            actions: [looks(), changes(), rules()].concat(),
            activity: activity(),
            runners: vec![RunnerDef {
                id: TIDY.into(),
                when: When::Changed,
            }],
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
            ],
        ),
        // There is one of these.
        RecordDef::new(ABOUT, vec![text("main", "Main branch").required()]),
        RecordDef::new(RULE, rule_fields()),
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
                FieldDef::new("from", "From", Holds::Many(Box::new(Holds::Text))),
                FieldDef::new("without", "Without", Holds::Many(Box::new(Holds::Text))),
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
                    FieldDef::new("inside", "Only in", Holds::Many(Box::new(Holds::Text))),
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
        ("protected", "protected {branches}"),
        ("changed_rule", "changed the protection of {branches}"),
        ("unprotected", "stopped protecting {branches}"),
    ]
    .map(|(id, text)| ActivityDef::new(id, text))
    .into()
}
