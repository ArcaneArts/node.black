//! What tables add: their records, and everything that can be done with them.

use crate::field::{HOWS, TYPES};
use nbk_driver::*;

fn def(id: &str, name: &str, holds: Holds) -> FieldDef {
    FieldDef::new(id, name, holds)
}

fn text(id: &str, name: &str) -> FieldDef {
    def(id, name, Holds::Text)
}

fn yes(id: &str, name: &str) -> FieldDef {
    def(id, name, Holds::Bool)
}

fn any(id: &str, name: &str) -> FieldDef {
    def(id, name, Holds::Any)
}

fn number(id: &str, name: &str) -> FieldDef {
    def(id, name, Holds::Number)
}

fn one_of(id: &str, name: &str, all: &[&str]) -> FieldDef {
    def(
        id,
        name,
        Holds::OneOf(all.iter().map(|o| (*o).to_owned()).collect()),
    )
}

fn rows() -> FieldDef {
    def("rows", "IDs of rows", Holds::Many(Box::new(Holds::Text)))
}

/// What every row has, whatever columns people make.
pub(crate) fn row_fields() -> Vec<FieldDef> {
    vec![
        text("title", "Title").indexed(),
        text("text", "Text"),
        // Not required: another app that adds a task knows nothing about it, and
        // it is filled in then.
        text("pos", "Place in the order made by hand").indexed(),
        text("parent", "Row this is a subtask of").indexed(),
        yes("done", "Done"),
        text("status", "Status").indexed(),
        text("repeats", "Repeats, as an RRULE"),
        yes("archived", "Archived").indexed(),
        def("made_by", "Made by", Holds::User),
        def("made_at", "Made", Holds::Time),
        // Set with every change. Without this, only the last change of a row
        // could be undone.
        def("changed_by", "Changed by", Holds::User).keeps_count(),
        def("changed_at", "Changed", Holds::Time).keeps_count(),
    ]
}

const FILTER: &str = "Filter: {\"all\": [...]}, {\"any\": [...]}, {\"not\": ...} or {\"field\", \"is\", \"value\"}. \
    \"is\" can be is, is_not, any_of, none_of, has, has_not, empty, filled, above, at_least, below, at_most, \
    before, after, on, in (week, month+1)";

/// The settings of a column that people choose.
fn field_settings() -> Vec<FieldDef> {
    let mut shown = vec!["number", "money", "percent", "progress"];
    shown.sort_unstable();
    vec![
        text("note", "What it is for"),
        any(
            "options",
            "Choices: names, or { name, color, group }. The groups of a status are todo, doing, done, or your own",
        ),
        yes("many", "Holds several people or rows"),
        yes(
            "main",
            "The one that counts: the date a calendar shows, or the person a row is for",
        ),
        yes("time", "Dates have a time"),
        yes("range", "Dates have a start and an end"),
        text("currency", "Currency, such as EUR"),
        number("digits", "Digits after the point"),
        def(
            "to",
            "Table a relation leads to. Left out, this one",
            Holds::Node,
        ),
        text(
            "back",
            "Shows which rows of the other table lead here, through this field of theirs",
        ),
        text("formula", "Formula, such as {Price} * {Quantity}"),
        text("over", "Relation to count over, or subtasks"),
        text("what", "Field to look at in those rows"),
        one_of("how", "What to do with them", HOWS),
        one_of("show", "How a result that is a number looks", &shown),
        number("max", "Highest rating"),
        text("prefix", "Text before a running number"),
        any("default", "What a new row starts with"),
    ]
}

fn field_record() -> RecordDef {
    let types: Vec<_> = TYPES.iter().map(|(_, id)| *id).collect();
    let mut fields = vec![
        text("name", "Name").required(),
        one_of("type", "Type", &types).required(),
        text("pos", "Place among the columns").required(),
        yes("removed", "Removed. Its values are kept"),
        yes("was", "Some rows still have a text that did not fit"),
    ];
    fields.extend(field_settings());
    RecordDef::new("field", fields)
}

const VIEWS: &[&str] = &[
    "grid", "board", "list", "calendar", "timeline", "gallery", "form",
];

fn view_settings() -> Vec<FieldDef> {
    vec![
        any("filter", FILTER),
        any("sort", "Fields to sort by: { field, down }"),
        text("group", "Field to group by"),
        yes("group_down", "Groups in the opposite order"),
        any(
            "columns",
            "Columns in their order: { field, width, hidden }",
        ),
        any(
            "totals",
            "What to show below a column, by field: sum, average, filled and so on",
        ),
        number("frozen", "How many columns stay in view"),
        one_of("height", "Height of a row", &["short", "medium", "tall"]),
        one_of(
            "subtasks",
            "Where subtasks go",
            &["nested", "flat", "hidden"],
        ),
        yes("archived", "Shows archived rows too"),
        text("date", "Date a calendar or timeline goes by"),
        text("cover", "Files a gallery shows"),
        text("color", "Field that gives the color"),
        text("intro", "Text above a form"),
        any(
            "questions",
            "What a form asks: { field, label, help, must }",
        ),
        text("thanks", "Text after a form was filled in"),
        yes("closed", "The form takes no more answers"),
    ]
}

fn view_record(id: &str) -> RecordDef {
    let mut fields = vec![
        text("name", "Name").required(),
        one_of("type", "Type", VIEWS).required(),
        text("pos", "Place among the views").required(),
    ];
    fields.extend(view_settings());
    RecordDef::new(id, fields)
}

fn rule_settings() -> Vec<FieldDef> {
    vec![
        yes("on", "On"),
        text("field", "Field that changes, or the date to wait for"),
        any("value", "Only if it changes to this"),
        number("days", "Days after the date, or before it with a minus"),
        number("minutes", "Minutes after, or before with a minus"),
        text("at", "Time of day for a date without one, such as 09:00"),
        text("zone", "Time zone of that time. Left out, yours"),
        text("view", "View a row enters, by ID"),
        any("only", FILTER),
        any(
            "do",
            "What to do: { set, to }, { tell: \"who\" or \"everyone\" or \"admins\", text } or { add: values, under }. In a text, {Name} is what a field says, and {when} is the day a date rule waited for, such as today or 23 Dec",
        ),
    ]
}

const TRIGGERS: &[&str] = &["added", "changed", "date", "enters"];

fn rule_record() -> RecordDef {
    let mut fields = vec![
        text("name", "Name").required(),
        one_of("when", "When", TRIGGERS).required(),
        text("pos", "Place among the rules").required(),
        def("since", "On since", Holds::Time),
        text("trouble", "What went wrong the last time"),
    ];
    fields.extend(rule_settings());
    RecordDef::new("rule", fields)
}

fn row_actions() -> Vec<ActionDef> {
    let near = || {
        vec![
            text("after", "Row to put it after"),
            text("before", "Row to put it before"),
        ]
    };
    let with = |mut a: Vec<FieldDef>, b: Vec<FieldDef>| {
        a.extend(b);
        a
    };
    // The columns of a table come in front of these. See `table::kind`.
    let own = || {
        vec![
            text("title", "Title"),
            text("text", "Text, in Markdown"),
            text(
                "repeats",
                "Repeats: daily, weekly, monthly, yearly, weekdays or an RRULE",
            ),
        ]
    };
    vec![
        ActionDef::new("add", "Add").input(with(
            with(own(), near()),
            vec![
                text("parent", "Row this is a subtask of"),
                text("template", "Template to start from, by ID"),
                text(
                    "id",
                    "ID for the new row, if whoever adds it wants to know it at once",
                ),
            ],
        )),
        ActionDef::new("add_many", "Add several").input(with(
            vec![
                any(
                    "rows",
                    "Rows, each with values by field, and parent if it is a subtask",
                )
                .required(),
                text("parent", "Row they are subtasks of"),
            ],
            near(),
        )),
        ActionDef::new("set", "Change")
            .on("row")
            .input(with(own(), vec![yes("archived", "Archived")])),
        ActionDef::new("change", "Change several").input(vec![
            rows(),
            any("filter", FILTER),
            text("view", "Every row in this view"),
            any("set", "Values by field"),
            any("cells", "Something else for each row: { row, set }"),
        ]),
        ActionDef::new("move", "Move").input(with(
            vec![
                rows().required(),
                text("parent", "Row to put them in, or empty for none"),
                any("set", "Values to change at the same time"),
            ],
            near(),
        )),
        ActionDef::new("done", "Done")
            .on("row")
            .input(vec![yes("done", "Done, or the opposite of now")]),
        ActionDef::new("copy", "Copy").input(vec![rows().required()]),
        ActionDef::new("archive", "Archive")
            .input(vec![rows().required(), yes("back", "Bring them back")]),
        ActionDef::new("remove", "Remove").input(vec![rows().required()]),
        ActionDef::new("paste", "Paste").input(vec![
            text("text", "Cells, with tabs between them").required(),
            def(
                "fields",
                "Fields to paste into, from left to right",
                Holds::Many(Box::new(Holds::Text)),
            )
            .required(),
            rows(),
            text("parent", "Row that new rows are subtasks of"),
            yes("fill", "One cell fills all of it"),
        ]),
        ActionDef::new("save_template", "Save as a template")
            .on("row")
            .input(vec![text("name", "Name")]),
        ActionDef::new("remove_template", "Remove template").on("template"),
        ActionDef::new("show_form", "Open form")
            .needs(Level::Read)
            .anyone()
            .input(vec![text("view", "The form, by ID or name").required()]),
        ActionDef::new("fill_in", "Fill in")
            .anyone()
            .adds("row")
            .input(vec![
                text("view", "The form, by ID or name").required(),
                any("values", "Answers by field. A range is { start, end }").required(),
            ]),
    ]
}

fn field_actions() -> Vec<ActionDef> {
    let types: Vec<_> = TYPES.iter().map(|(_, id)| *id).collect();
    let near = || {
        [
            text("after", "Field to put it after"),
            text("before", "Field to put it before"),
        ]
    };
    let mut add = vec![
        text("name", "Name").required(),
        one_of("type", "Type", &types).required(),
        text("back_name", "Name of the relation on the other side"),
        yes("mutual", "The same relation on both sides"),
    ];
    add.extend(field_settings());
    add.extend(near());
    let mut change = vec![text("name", "Name")];
    change.extend(
        field_settings()
            .into_iter()
            .filter(|f| !["options", "to", "back"].contains(&f.id.as_str())),
    );
    change.extend(near());
    let mut retype = vec![one_of("type", "Type", &types).required()];
    retype.extend(field_settings().into_iter().filter(|f| f.id != "note"));
    retype.push(yes("preview", "Only say what would be kept and lost"));
    let choice = || {
        vec![
            text("name", "Name"),
            text("color", "Color"),
            text("group", "Group: todo, doing, done, or your own"),
            text("after", "Choice to put it after, or empty for the start"),
        ]
    };
    let mut change_option = vec![text("option", "Which one").required()];
    change_option.extend(choice());
    let mut add_option = choice();
    add_option[0].required = true;
    vec![
        ActionDef::new("add_field", "Add field").input(add),
        ActionDef::new("change_field", "Change field")
            .on("field")
            .input(change),
        ActionDef::new("change_type", "Change type")
            .on("field")
            .input(retype),
        ActionDef::new("remove_field", "Remove field").on("field"),
        ActionDef::new("restore_field", "Bring field back").on("field"),
        ActionDef::new("add_option", "Add choice")
            .on("field")
            .input(add_option),
        ActionDef::new("change_option", "Change choice")
            .on("field")
            .input(change_option),
        ActionDef::new("remove_option", "Remove choice")
            .on("field")
            .input(vec![
                text("option", "Which one").required(),
                text("to", "Choice its rows get instead"),
            ]),
    ]
}

fn view_actions() -> Vec<ActionDef> {
    let near = || {
        [
            text("after", "View to put it after"),
            text("before", "View to put it before"),
        ]
    };
    let mut out = Vec::new();
    for (kind, level) in [("view", Level::Write), ("my_view", Level::Read)] {
        let mine = kind == "my_view";
        let name = |what: &str| format!("{what} {}", if mine { "own view" } else { "view" });
        let mut add = vec![
            text("name", "Name").required(),
            one_of("type", "Type", VIEWS).required(),
        ];
        add.extend(view_settings());
        add.extend(near());
        let mut change = add.clone();
        change.iter_mut().for_each(|f| f.required = false);
        out.extend([
            ActionDef::new(&format!("add_{kind}"), &name("Add"))
                .needs(level)
                .input(add),
            ActionDef::new(&format!("change_{kind}"), &name("Change"))
                .on(kind)
                .needs(level)
                .input(change),
            ActionDef::new(&format!("remove_{kind}"), &name("Remove"))
                .on(kind)
                .needs(level),
        ]);
    }
    let mut add = vec![
        text("name", "Name").required(),
        one_of("when", "When", TRIGGERS).required(),
    ];
    add.extend(rule_settings());
    let mut change = add.clone();
    change.iter_mut().for_each(|f| f.required = false);
    out.extend([
        ActionDef::new("add_rule", "Add rule").input(add),
        ActionDef::new("change_rule", "Change rule")
            .on("rule")
            .input(change),
        ActionDef::new("remove_rule", "Remove rule").on("rule"),
    ]);
    out
}

fn reading() -> Vec<ActionDef> {
    let source = || {
        vec![
            text("text", "The file as text"),
            def("file", "The file, uploaded", Holds::Blob),
            text(
                "delimiter",
                "What is between two cells. Left out, it is guessed",
            ),
            yes(
                "header",
                "Whether the first line has names. Left out, it does",
            ),
        ]
    };
    let mut import = source();
    import.push(any(
        "columns",
        "What to make of each column, as read_csv gives it. Change type, name or field, or say skip",
    ));
    import.push(yes(
        "with_ids",
        "Answer with the ID of each new row, in order",
    ));
    vec![
        ActionDef::new("look", "Show rows")
            .needs(Level::Read)
            .input(vec![
                text("view", "View to start from, by ID or name"),
                any("filter", FILTER),
                any("sort", "Fields to sort by: names, or { field, down }"),
                text("group", "Field to group by"),
                def(
                    "fields",
                    "Fields to give. Left out, those of the view",
                    Holds::Many(Box::new(Holds::Text)),
                ),
                any(
                    "totals",
                    "What to add up, by field: sum, average, filled and so on",
                ),
                text("search", "Only rows with this text in them"),
                yes("archived", "Archived rows too"),
                yes(
                    "order",
                    "Only the IDs of all rows in order, with subtasks under their task",
                ),
                rows(),
                any("after", "Where the last page ended: its next"),
                number("limit", "How many at most, up to 1000"),
                yes("as_text", "Values the way people read them"),
            ]),
        ActionDef::new("read_csv", "Look at a CSV file")
            .needs(Level::Read)
            .input(source()),
        ActionDef::new("import_csv", "Import a CSV file").input(import),
    ]
}

fn activity() -> Vec<ActivityDef> {
    [
        ("added", "added {title}"),
        ("added_one", "added a row"),
        ("added_many", "added {count} rows"),
        ("changed", "changed {title}"),
        ("changed_one", "changed a row"),
        ("changed_many", "changed {count} rows"),
        ("set", "changed {field} of {title}"),
        ("set_to", "set {field} of {title} to {value}"),
        ("cleared", "cleared {field} of {title}"),
        ("finished", "finished {title}"),
        ("reopened", "reopened {title}"),
        ("moved", "moved {title}"),
        ("moved_many", "moved {count} rows"),
        ("removed", "removed {title}"),
        ("removed_many", "removed {count} rows"),
        ("archived", "archived {title}"),
        ("archived_many", "archived {count} rows"),
        ("unarchived", "brought back {title}"),
        ("unarchived_many", "brought back {count} rows"),
        ("copied_one", "copied a row"),
        ("copied", "copied {count} rows"),
        ("pasted", "pasted {count} cells"),
        ("imported_one", "imported a row"),
        ("imported", "imported {count} rows"),
        ("filled_in", "filled in {form}: {title}"),
        ("added_template", "made the template {name}"),
        ("removed_template", "removed the template {name}"),
        ("added_field", "added the field {name}"),
        ("changed_field", "changed the field {name}"),
        ("renamed_field", "renamed the field {name} to {to}"),
        ("retyped_field", "made the field {name} a {type}"),
        ("removed_field", "removed the field {name}"),
        ("restored_field", "brought back the field {name}"),
        ("added_option", "added {option} to {name}"),
        ("changed_option", "changed {option} in {name}"),
        ("removed_option", "removed {option} from {name}"),
        ("added_view", "added the view {name}"),
        ("changed_view", "changed the view {name}"),
        ("removed_view", "removed the view {name}"),
        ("added_rule", "added the rule {name}"),
        ("changed_rule", "changed the rule {name}"),
        ("removed_rule", "removed the rule {name}"),
    ]
    .map(|(id, text)| ActivityDef::new(id, text))
    .into()
}

fn table() -> Kind {
    let mut actions = row_actions();
    actions.extend(field_actions());
    actions.extend(view_actions());
    actions.extend(reading());
    Kind {
        records: vec![
            RecordDef::new("row", row_fields()),
            field_record(),
            view_record("view"),
            view_record("my_view").personal(),
            rule_record(),
            RecordDef::new(
                "template",
                vec![text("name", "Name").required(), any("row", "What is in it")],
            ),
        ],
        actions,
        activity: activity(),
        runners: vec![RunnerDef::new("dates", When::Asked)],
        notices: vec![
            NoticeDef::new("yours", "{title} is yours now"),
            NoticeDef::new("yours_many", "{count} rows are yours now"),
            NoticeDef::new("unblocked", "Nothing is in the way of {title} any more"),
            NoticeDef::new("rule", "{text}"),
        ],
        // What a table provides depends on its columns. See `table::kind`.
        defined_by: Some("field".into()),
        ..Kind::records("table", "Table")
    }
}

pub(crate) fn manifest() -> Manifest {
    Manifest {
        id: "table".into(),
        version: "0.1.0".into(),
        contract: CONTRACT,
        kinds: vec![table()],
    }
}
