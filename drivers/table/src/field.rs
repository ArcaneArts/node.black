//! What a column is: its type, its settings, and the IDs it uses in a row.

use nbk_driver::*;

/// Every type of column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Type {
    Text,
    LongText,
    Number,
    Money,
    Percent,
    Date,
    Person,
    Status,
    OneOf,
    SeveralOf,
    Checkbox,
    Link,
    Relation,
    Rollup,
    Formula,
    Files,
    Web,
    Email,
    Phone,
    Progress,
    Rating,
    MadeBy,
    MadeAt,
    ChangedBy,
    ChangedAt,
    Counter,
}

pub(crate) const TYPES: &[(Type, &str)] = &[
    (Type::Text, "text"),
    (Type::LongText, "long_text"),
    (Type::Number, "number"),
    (Type::Money, "money"),
    (Type::Percent, "percent"),
    (Type::Date, "date"),
    (Type::Person, "person"),
    (Type::Status, "status"),
    (Type::OneOf, "one_of"),
    (Type::SeveralOf, "several_of"),
    (Type::Checkbox, "checkbox"),
    (Type::Link, "link"),
    (Type::Relation, "relation"),
    (Type::Rollup, "rollup"),
    (Type::Formula, "formula"),
    (Type::Files, "files"),
    (Type::Web, "web"),
    (Type::Email, "email"),
    (Type::Phone, "phone"),
    (Type::Progress, "progress"),
    (Type::Rating, "rating"),
    (Type::MadeBy, "made_by"),
    (Type::MadeAt, "made_at"),
    (Type::ChangedBy, "changed_by"),
    (Type::ChangedAt, "changed_at"),
    (Type::Counter, "counter"),
];

/// What a rollup does with the values it finds in the related rows.
pub(crate) const HOWS: &[&str] = &[
    "count", "filled", "empty", "unique", "sum", "average", "lowest", "highest", "earliest",
    "latest", "list", "done",
];

/// The group of a status that counts as finished.
pub(crate) const DONE: &str = "done";

/// What `over` says when a rollup looks at the subtasks of a row.
pub(crate) const SUBTASKS: &str = "subtasks";

impl Type {
    pub(crate) fn id(self) -> &'static str {
        let found = TYPES.iter().find(|(t, _)| *t == self);
        found.map_or("text", |(_, id)| id)
    }
    pub(crate) fn find(id: &str) -> Option<Self> {
        TYPES.iter().find(|(_, i)| *i == id).map(|(t, _)| *t)
    }
    /// Whether it is worked out when somebody looks, and never stored.
    pub(crate) fn worked_out(self) -> bool {
        matches!(self, Self::Rollup | Self::Formula)
    }
    /// Whether people can change its values.
    pub(crate) fn typed(self) -> bool {
        let own = [Self::MadeBy, Self::MadeAt, Self::ChangedBy, Self::ChangedAt];
        !self.worked_out() && self != Self::Counter && !own.contains(&self)
    }
    /// Whether its values are choices from a list.
    pub(crate) fn chosen(self) -> bool {
        matches!(self, Self::Status | Self::OneOf | Self::SeveralOf)
    }
    /// Whether it holds a plain number.
    pub(crate) fn numeric(self) -> bool {
        matches!(
            self,
            Self::Number
                | Self::Money
                | Self::Percent
                | Self::Progress
                | Self::Rating
                | Self::Counter
        )
    }
    /// Whether it holds one plain text.
    pub(crate) fn textual(self) -> bool {
        matches!(
            self,
            Self::Text | Self::LongText | Self::Web | Self::Email | Self::Phone
        )
    }
}

/// One thing that can be chosen.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Choice {
    pub id: String,
    pub name: String,
    pub color: String,
    /// For a status: `todo`, `doing`, `done`, or a group of one's own.
    pub group: String,
}

impl Choice {
    fn read(value: &Value) -> Option<Self> {
        let part = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
        let choice = Self {
            id: part("id"),
            name: part("name"),
            color: part("color"),
            group: part("group"),
        };
        (!choice.id.is_empty()).then_some(choice)
    }
    fn write(&self) -> Value {
        let mut out = json!({ "id": self.id, "name": self.name, "color": self.color });
        if !self.group.is_empty() {
            out["group"] = self.group.clone().into();
        }
        out
    }
}

/// One column, read from its record.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Field {
    pub id: String,
    pub name: String,
    pub kind: Type,
    pub pos: String,
    pub many: bool,
    pub time: bool,
    pub range: bool,
    pub options: Vec<Choice>,
    pub currency: String,
    pub digits: Option<u8>,
    pub to: String,
    pub back: String,
    pub formula: String,
    pub over: String,
    pub what: String,
    pub how: String,
    pub show: String,
    pub max: i64,
    pub prefix: String,
    pub default: Value,
    pub removed: bool,
    /// Whether some rows still have a text that did not fit when the type was
    /// changed.
    pub was: bool,
    /// Whether this is the one that counts, if there are several like it: the
    /// date a calendar shows, the person a row is for.
    pub main: bool,
    /// Whether every row has this without there being a column for it.
    pub hidden: bool,
}

impl Field {
    pub(crate) fn read(record: &Record) -> Self {
        let text = |key: &str| record.text(key).to_owned();
        let options = record.fields.get("options").and_then(Value::as_array);
        Self {
            id: record.id.clone(),
            name: text("name"),
            kind: Type::find(record.text("type")).unwrap_or(Type::Text),
            pos: text("pos"),
            many: record.yes("many"),
            time: record.yes("time"),
            range: record.yes("range"),
            options: options
                .into_iter()
                .flatten()
                .filter_map(Choice::read)
                .collect(),
            currency: text("currency"),
            digits: record.number("digits").map(|n| n.clamp(0, 10) as u8),
            to: text("to"),
            back: text("back"),
            formula: text("formula"),
            over: text("over"),
            what: text("what"),
            how: text("how"),
            show: text("show"),
            max: record.number("max").unwrap_or(5).clamp(1, 10),
            prefix: text("prefix"),
            default: record.fields.get("default").cloned().unwrap_or_default(),
            removed: record.yes("removed"),
            was: record.yes("was"),
            main: record.yes("main"),
            hidden: false,
        }
    }

    /// What every row has, even where nobody made a column for it. Filters,
    /// formulas and rules can use these like any other.
    pub(crate) fn own() -> Vec<Self> {
        let own = [
            ("title", "Title", Type::Text),
            ("text", "Text", Type::LongText),
            ("done", "Done", Type::Checkbox),
            ("archived", "Archived", Type::Checkbox),
            ("parent", "Parent", Type::Text),
            ("repeats", "Repeats", Type::Text),
            ("made_by", "Made by", Type::MadeBy),
            ("made_at", "Made", Type::MadeAt),
            ("changed_by", "Changed by", Type::ChangedBy),
            ("changed_at", "Changed", Type::ChangedAt),
        ];
        let field = |(id, name, kind): (&str, &str, Type)| {
            let record = Record::new("field", id).with("name", name);
            Self {
                hidden: true,
                ..Self::read(&record.with("type", kind.id()))
            }
        };
        own.into_iter().map(field).collect()
    }

    /// Where a row keeps the end of a range.
    pub(crate) fn end(&self) -> String {
        format!("{}__end", self.id)
    }
    /// Where a row keeps the names of its files.
    pub(crate) fn about(&self) -> String {
        format!("{}__about", self.id)
    }
    /// Where a row keeps a text that did not fit the type.
    pub(crate) fn old(&self) -> String {
        format!("{}__was", self.id)
    }
    /// Where the values are. For what the core of a row has, that is not the ID
    /// of the column.
    pub(crate) fn key(&self) -> &str {
        match self.kind {
            Type::MadeBy | Type::MadeAt | Type::ChangedBy | Type::ChangedAt => self.kind.id(),
            _ => &self.id,
        }
    }
    /// Whether a row can have an end next to the start.
    pub(crate) fn has_end(&self) -> bool {
        self.kind == Type::Date && self.range
    }
    /// Whether it leads to rows of this same table.
    pub(crate) fn inside(&self) -> bool {
        self.kind == Type::Relation && self.to.is_empty()
    }

    /// Whether it shows which rows of another table lead here. Those rows say
    /// so, and nothing is kept in this table.
    pub(crate) fn mirror(&self) -> bool {
        self.kind == Type::Relation && !self.to.is_empty() && !self.back.is_empty()
    }
    /// Whether people can change its values.
    pub(crate) fn typed(&self) -> bool {
        self.kind.typed() && !self.mirror()
    }
    /// Whether it leads to people.
    pub(crate) fn of_people(&self) -> bool {
        matches!(self.kind, Type::Person | Type::MadeBy | Type::ChangedBy)
    }

    /// What a row can hold for this column, by the ID it is kept under.
    pub(crate) fn holds(&self) -> Vec<(String, Holds)> {
        let day = || match self.time {
            true => Holds::Time,
            false => Holds::Date,
        };
        let several = |one: Holds| Holds::Many(Box::new(one));
        let main = match self.kind {
            t if t.textual() => Holds::Text,
            t if t.numeric() => Holds::Number,
            // Not a fixed list: a choice made on a device while somebody else
            // removed it must not be refused.
            Type::Status | Type::OneOf => Holds::Text,
            Type::SeveralOf => several(Holds::Text),
            Type::Checkbox => Holds::Bool,
            Type::Date => day(),
            Type::Person => several(Holds::User),
            Type::Link => several(Holds::Node),
            Type::Relation if self.mirror() => return self.held_old(),
            Type::Relation if self.inside() => several(Holds::Text),
            Type::Relation => several(Holds::Node),
            Type::Files => several(Holds::Blob),
            _ => return self.held_old(),
        };
        let mut out = vec![(self.id.clone(), main)];
        if self.has_end() {
            out.push((self.end(), day()));
        }
        if self.kind == Type::Files {
            out.push((self.about(), Holds::Any));
        }
        out.extend(self.held_old());
        out
    }

    fn held_old(&self) -> Vec<(String, Holds)> {
        let old = self.was.then(|| (self.old(), Holds::Text));
        old.into_iter().collect()
    }

    /// The input that sets this column, for a form, a command or an AI.
    pub(crate) fn input(&self) -> Vec<FieldDef> {
        let mut out = Vec::new();
        for (key, holds) in self.holds() {
            if key == self.old() {
                continue;
            }
            let chosen = || {
                let names = self.options.iter().map(|o| o.name.clone());
                let mut all: Vec<_> = names.collect();
                let ids = self.options.iter().map(|o| o.id.clone());
                all.extend(ids.filter(|id| self.options.iter().all(|o| o.name != *id)));
                Holds::OneOf(all)
            };
            let holds = match self.kind {
                Type::Status | Type::OneOf => chosen(),
                Type::SeveralOf => Holds::Many(Box::new(chosen())),
                _ => holds,
            };
            let name = match self.kind {
                _ if key == self.end() => format!("{}, end", self.name),
                _ if key == self.about() => format!("{}, names", self.name),
                Type::Percent => format!("{} (0.25 is 25%)", self.name),
                Type::Relation if self.inside() => format!("{} (IDs of rows)", self.name),
                _ => self.name.clone(),
            };
            out.push(FieldDef::new(&key, &name, holds));
        }
        out
    }

    pub(crate) fn choice(&self, id: &str) -> Option<&Choice> {
        self.options.iter().find(|o| o.id == id)
    }
    /// A choice by what somebody typed: its ID, its name, or what its name was
    /// once.
    pub(crate) fn choose(&self, typed: &str) -> Option<&Choice> {
        let typed = typed.trim();
        let low = typed.to_lowercase();
        let named = self.options.iter().find(|o| o.name.to_lowercase() == low);
        let old = slug(typed);
        named
            .or_else(|| self.choice(typed))
            .or_else(|| self.choice(&old))
    }
    /// The first choice in a group.
    pub(crate) fn first_in(&self, group: &str) -> Option<&Choice> {
        self.options.iter().find(|o| o.group == group)
    }
    pub(crate) fn finished(&self, id: &str) -> bool {
        self.choice(id).is_some_and(|c| c.group == DONE)
    }
    /// The options as they are stored.
    pub(crate) fn written_options(options: &[Choice]) -> Value {
        options.iter().map(Choice::write).collect()
    }
}

/// Colors for choices that were made without one, in the order of the theme. Any
/// other word, such as `gray`, is shown without a color.
pub(crate) const COLORS: &[&str] = &[
    "blue", "orange", "teal", "yellow", "pink", "green", "purple", "red",
];

/// Reads a list of choices: plain names, or names with a color and a group.
/// Choices that were there keep their ID.
pub(crate) fn read_options(value: &Value, before: &[Choice], status: bool) -> Result<Vec<Choice>> {
    let wrong = |why: &str| Error::bad_input("options", why);
    let given = value.as_array().ok_or_else(|| wrong("must be a list"))?;
    if given.len() > 500 {
        return Err(wrong("can be 500 at most"));
    }
    let mut out: Vec<Choice> = Vec::new();
    for one in given {
        let name = one.as_str().or_else(|| one["name"].as_str());
        let name = name.map(str::trim).filter(|n| !n.is_empty());
        let name = name.ok_or_else(|| wrong("each needs a name"))?;
        let old = one["id"]
            .as_str()
            .and_then(|id| before.iter().find(|o| o.id == id));
        let old = old.or_else(|| before.iter().find(|o| o.name == name));
        let old = old.filter(|old| one["id"] == old.id || out.iter().all(|o| o.id != old.id));
        let taken = |id: &str| {
            out.iter().any(|o| o.id == id) || old.is_none() && before.iter().any(|o| o.id == id)
        };
        let id = old.map_or_else(|| free(&slug(name), taken), |o| o.id.clone());
        let pick = |key: &str, was: fn(&Choice) -> &String, other: String| {
            let given = one[key].as_str().map(str::to_owned);
            given
                .or_else(|| old.map(|o| was(o).clone()))
                .unwrap_or(other)
        };
        let group = match status {
            true => pick("group", |o| &o.group, guess_group(name).into()),
            false => String::new(),
        };
        let color = match group.as_str() {
            "todo" => "gray",
            "doing" => "blue",
            DONE => "green",
            _ => COLORS[out.len() % COLORS.len()],
        };
        let choice = Choice {
            color: pick("color", |o| &o.color, color.into()),
            name: name.to_owned(),
            id,
            group,
        };
        let same = |o: &&Choice| o.id == choice.id || o.name.to_lowercase() == name.to_lowercase();
        if let Some(twice) = out.iter().find(same) {
            return Err(wrong(&format!("has {} twice", twice.name)));
        }
        out.push(choice);
    }
    Ok(out)
}

/// The group a status most likely belongs to.
pub(crate) fn guess_group(name: &str) -> &'static str {
    let low = name.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| low.contains(w));
    if any(&[
        "not started",
        "to do",
        "todo",
        "backlog",
        "open",
        "new",
        "idea",
        "planned",
        "later",
    ]) {
        "todo"
    } else if any(&[
        "done",
        "complete",
        "closed",
        "finished",
        "shipped",
        "published",
        "fixed",
        "resolved",
        "cancel",
        "won't",
        "wont",
        "merged",
        "released",
    ]) {
        DONE
    } else if any(&[
        "doing", "progress", "review", "started", "active", "draft", "testing", "block",
    ]) {
        "doing"
    } else {
        "todo"
    }
}

/// What a row has whether or not there is a column for it, and what actions
/// take next to the columns. None of these can be the ID of somebody's column.
const TAKEN: &[&str] = &[
    "title",
    "text",
    "pos",
    "parent",
    "done",
    "status",
    "repeats",
    "archived",
    "made_by",
    "made_at",
    "changed_by",
    "changed_at",
    "after",
    "before",
    "template",
    "on",
    "id",
    "subtasks",
];

/// An ID made from a name: `Due date` becomes `due_date`. It never changes
/// afterwards, however often the name does.
pub(crate) fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        match c {
            c if c.is_ascii_alphanumeric() => out.push(c),
            'æ' | 'ä' => out.push_str("ae"),
            'à'..='å' | 'ā' | 'ą' | 'ă' => out.push('a'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'è'..='ë' | 'ę' | 'ě' | 'ē' => out.push('e'),
            'ì'..='ï' | 'ī' | 'ı' => out.push('i'),
            'ñ' | 'ń' | 'ň' => out.push('n'),
            'ò'..='õ' | 'ō' | 'ő' => out.push('o'),
            'ö' | 'ø' | 'œ' => out.push_str("oe"),
            'ù'..='û' | 'ū' | 'ů' | 'ű' => out.push('u'),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            'ś' | 'š' | 'ş' => out.push('s'),
            'ł' => out.push('l'),
            'ź' | 'ż' | 'ž' => out.push('z'),
            'ý' | 'ÿ' => out.push('y'),
            '\'' | '’' => {}
            _ if out.ends_with('_') || out.is_empty() => {}
            _ => out.push('_'),
        }
        if out.len() >= 30 {
            break;
        }
    }
    let out = out.trim_end_matches('_');
    if out.is_empty() {
        return format!("x{}", hash(name) % 1_000_000_007);
    }
    out.to_owned()
}

/// The same ID, or with a number behind it if it is taken.
pub(crate) fn free(id: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut out = id.to_owned();
    let mut n = 2;
    while taken(&out) {
        out = format!("{id}_{n}");
        n += 1;
    }
    out
}

/// The ID for a new column. There is one status at most, and what is done
/// follows from it.
pub(crate) fn new_id(name: &str, kind: Type, fields: &[Field]) -> String {
    let used = |id: &str| fields.iter().any(|f| f.id == id);
    let low = slug(name);
    let known = match kind {
        Type::Status => "status",
        Type::Checkbox if low == DONE && !used("status") => DONE,
        _ => "",
    };
    if !known.is_empty() && !used(known) {
        return known.to_owned();
    }
    let taken = |id: &str| used(id) || TAKEN.contains(&id);
    free(&low, taken)
}

/// A number that is always the same for the same text.
pub(crate) fn hash(text: &str) -> u64 {
    let start = 0xcbf2_9ce4_8422_2325;
    text.bytes().fold(start, |hash, b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_come_from_names() {
        assert_eq!(slug("Due date"), "due_date");
        assert_eq!(slug("  Größe (m²)!"), "groesse_m");
        assert_eq!(slug("don’t"), "dont");
        assert!(slug("名前").starts_with('x'));
        assert_ne!(slug("名前"), slug("住所"));
        assert!(!slug("a very long name that goes on and on and on").contains("__"));
    }

    #[test]
    fn a_new_column_never_takes_an_id_a_row_needs() {
        assert_eq!(new_id("Title", Type::Text, &[]), "title_2");
        assert_eq!(new_id("State", Type::Status, &[]), "status");
        let due = Field::read(&Record::new("field", "due"));
        assert_eq!(new_id("Due!", Type::Date, &[due]), "due_2");
    }

    #[test]
    fn options_keep_their_id_when_renamed() {
        let first = read_options(&json!(["To do", "Doing", "Done"]), &[], true).unwrap();
        let groups: Vec<_> = first.iter().map(|o| o.group.as_str()).collect();
        assert_eq!(groups, ["todo", "doing", "done"]);
        let renamed = json!([{ "id": "done", "name": "Finished" }, "Done"]);
        let second = read_options(&renamed, &first, true).unwrap();
        assert_eq!(
            (second[0].id.as_str(), second[0].name.as_str()),
            ("done", "Finished")
        );
        assert!(read_options(&json!(["A", "a"]), &[], false).is_err());
    }
}
