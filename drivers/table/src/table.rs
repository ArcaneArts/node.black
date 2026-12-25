//! One table as a driver call sees it: its columns, who is asking, and what
//! time it is for them.

use crate::dates::{Clock, Habit};
use crate::field::{DONE, Field, Type};
use crate::formula::{self, Gives, Ready};
use crate::people::People;
use crate::value::Reader;
use nbk_driver::*;
use std::sync::Arc;

/// The columns of a table, ready for use.
#[derive(Debug, Clone)]
pub(crate) struct Sheet {
    /// Every column in the order people gave them, then what every row has
    /// without one. Removed ones too.
    pub fields: Vec<Arc<Field>>,
    pub ready: Vec<Ready>,
    pub gives: Vec<Gives>,
    pub clock: Clock,
    pub people: People,
    pub habit: Habit,
    pub comma: bool,
}

impl Sheet {
    /// Reads the columns. "Today" is where the caller is.
    pub(crate) async fn load(cx: &Cx) -> Result<Self> {
        let records = cx.all(Query::of("field", 0)).await?;
        // A zone nobody knows is no reason to show nothing.
        let clock = Clock::new(cx.now, Some(&cx.caller.zone));
        let clock = clock.unwrap_or_else(|_| Clock::utc(cx.now));
        let mut sheet = Self::new(records.iter().map(Field::read).collect(), clock);
        if let Some(user) = &cx.caller.user {
            sheet.people.me(user, &cx.caller.name);
        }
        Ok(sheet)
    }

    pub(crate) fn new(fields: Vec<Field>, clock: Clock) -> Self {
        let mut sheet = Self {
            fields: fields.into_iter().map(Arc::new).collect(),
            ready: Vec::new(),
            gives: Vec::new(),
            clock,
            people: People::default(),
            habit: Habit::default(),
            comma: false,
        };
        sheet.settle();
        sheet
    }

    /// Works everything out again after a column changed.
    pub(crate) fn settle(&mut self) {
        self.fields.retain(|f| !f.hidden);
        self.fields
            .sort_by(|a, b| (&a.pos, &a.id).cmp(&(&b.pos, &b.id)));
        for own in Field::own() {
            if self.fields.iter().all(|f| f.id != own.id || f.removed) {
                self.fields.push(Arc::new(own));
            }
        }
        (self.ready, self.gives) = formula::prepare(&self.fields);
    }

    /// The columns people see, in order.
    pub(crate) fn columns(&self) -> impl Iterator<Item = usize> + '_ {
        let shown = |i: &usize| !self.fields[*i].removed && !self.fields[*i].hidden;
        (0..self.fields.len()).filter(shown)
    }

    /// A column by its ID.
    pub(crate) fn at(&self, id: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.id == id && !f.removed)
    }

    /// A column by its name or ID, or an error that helps.
    pub(crate) fn find(&self, name: &str) -> Result<usize> {
        if let Some(at) = self.at(name) {
            return Ok(at);
        }
        let low = name.trim().to_lowercase();
        let named = |f: &Arc<Field>| !f.removed && f.name.to_lowercase() == low;
        let found = self.fields.iter().position(named);
        found.ok_or_else(|| {
            let columns = self.columns().map(|i| self.fields[i].name.as_str());
            Error::bad_input(name, formula::unknown("field", name, columns))
        })
    }

    pub(crate) fn status(&self) -> Option<&Field> {
        self.at("status").map(|i| &*self.fields[i])
    }

    /// The date or the person that counts, if there are several.
    pub(crate) fn main(&self, kind: Type) -> Option<&Arc<Field>> {
        main(self.fields.iter(), kind)
    }

    /// Whether a row in this table can be done.
    pub(crate) fn has_done(&self) -> bool {
        self.status().is_some() || self.columns().any(|i| self.fields[i].id == DONE)
    }

    /// The relation on the other side, if both are in this table.
    pub(crate) fn other_side(&self, field: &Field) -> Option<&Field> {
        let back = self.at(&field.back).filter(|_| field.inside())?;
        Some(&*self.fields[back]).filter(|f| f.inside() && f.back == field.id)
    }

    pub(crate) fn reader(&self) -> Reader<'_> {
        Reader {
            clock: &self.clock,
            habit: self.habit,
            comma: self.comma,
            people: &self.people,
        }
    }
}

fn main<'a>(
    mut fields: impl Iterator<Item = &'a Arc<Field>>,
    kind: Type,
) -> Option<&'a Arc<Field>> {
    fields.find(|f| f.main && f.kind == kind && !f.removed)
}

/// The kind of one particular table: what everybody has, the columns of this
/// one, and what it is to other apps.
pub(crate) fn kind(base: &Kind, defined: &[Record]) -> Kind {
    let mut kind = base.clone();
    let clock = Clock::utc(0);
    let sheet = Sheet::new(defined.iter().map(Field::read).collect(), clock);
    let own = || sheet.fields.iter().enumerate().filter(|(_, f)| !f.hidden);
    for record in kind.records.iter_mut().filter(|r| r.id == "row") {
        for (at, field) in own() {
            for (id, holds) in field.holds() {
                match record.fields.iter_mut().find(|f| f.id == id) {
                    // Every row has this. Only its name is up to the table.
                    Some(known) => known.name = field.name.clone(),
                    None => {
                        let mut def = FieldDef::new(&id, &field.name, holds);
                        // A calendar asks for days, and every new row asks for
                        // the highest number.
                        def.indexed = matches!(field.kind, Type::Date | Type::Counter);
                        record.fields.push(def);
                    }
                }
            }
            let worked_out = field.kind.worked_out() || field.mirror();
            if worked_out && !field.removed {
                let holds = match sheet.gives[at] {
                    _ if field.mirror() => Holds::Many(Box::new(Holds::Node)),
                    Gives::Num => Holds::Number,
                    Gives::Text => Holds::Text,
                    Gives::Yes => Holds::Bool,
                    Gives::Day => Holds::Date,
                    Gives::Time => Holds::Time,
                    Gives::Any | Gives::List => Holds::Any,
                };
                let def = FieldDef::new(&field.id, &field.name, holds);
                record.fields.push(def.worked_out());
            }
        }
    }
    let typed = own().filter(|(_, f)| f.typed() && !f.removed);
    let inputs: Vec<FieldDef> = typed.flat_map(|(_, f)| f.input()).collect();
    for action in &mut kind.actions {
        if ["add", "set"].contains(&action.id.as_str()) {
            action
                .input
                .retain(|own| inputs.iter().all(|i| i.id != own.id));
            action.input.splice(0..0, inputs.iter().cloned());
        }
    }
    kind.provides = provides(&sheet);
    kind
}

/// What other apps can see in this table: tasks if something can be done,
/// events if it has a date that counts, and people if it has their addresses.
fn provides(sheet: &Sheet) -> Vec<Provides> {
    let shape = |shape: &str, fields: Vec<(&str, Option<String>)>| Provides {
        shape: shape.into(),
        record: "row".into(),
        fields: fields
            .into_iter()
            .filter_map(|(name, own)| Some((name.to_owned(), own?)))
            .collect(),
    };
    let same = |id: &str| Some(id.to_owned());
    let date = sheet.main(Type::Date);
    let who = sheet.main(Type::Person).map(|f| f.id.clone());
    let end = date.map(|d| if d.has_end() { d.end() } else { d.id.clone() });
    let first = |fits: &dyn Fn(&Field) -> bool| {
        let found = sheet.columns().find(|at| fits(&sheet.fields[*at]));
        found.map(|at| sheet.fields[at].id.clone())
    };
    let mut out = Vec::new();
    if let Some(date) = date {
        let places = ["place", "location", "address", "where", "room"];
        let place = first(&|f| f.kind == Type::Text && places.contains(&f.id.as_str()));
        out.push(shape(
            "events",
            vec![
                ("title", same("title")),
                ("start", Some(date.id.clone())),
                ("end", end.clone()),
                ("repeats", same("repeats")),
                ("place", place),
                ("who", who.clone()),
            ],
        ));
    }
    if sheet.has_done() {
        out.push(shape(
            "tasks",
            vec![
                ("title", same("title")),
                ("done", same(DONE)),
                ("due", end),
                ("who", who),
            ],
        ));
    }
    let email = first(&|f| f.kind == Type::Email);
    let phone = first(&|f| f.kind == Type::Phone);
    if email.is_some() || phone.is_some() {
        let name = same("title");
        out.push(shape(
            "people",
            vec![("name", name), ("email", email), ("phone", phone)],
        ));
    }
    out
}

/// Whether a name can be the name of a column.
pub(crate) fn check_name(name: &str) -> Result<()> {
    let wrong = |why: &str| Err(Error::bad_input("name", why));
    if name.trim().is_empty() {
        return wrong("is empty");
    }
    if name.chars().count() > 200 {
        return wrong("is longer than 200 letters");
    }
    // Formulas put names in braces.
    if name.contains(['{', '}']) || name.contains(char::is_control) {
        return wrong("cannot have { or } or invisible characters in it");
    }
    Ok(())
}

/// Reading what an action was given.
pub(crate) trait Input {
    fn str(&self, key: &str) -> Option<&str>;
    fn yes(&self, key: &str) -> bool;
    fn list(&self, key: &str) -> Vec<String>;
    fn there(&self, key: &str) -> Option<&Value>;
}

impl Input for Fields {
    fn str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Value::as_str)
    }
    fn yes(&self, key: &str) -> bool {
        self.get(key).and_then(Value::as_bool) == Some(true)
    }
    fn list(&self, key: &str) -> Vec<String> {
        let all = self.get(key).and_then(Value::as_array);
        let all = all.into_iter().flatten().filter_map(Value::as_str);
        all.map(str::to_owned).collect()
    }
    fn there(&self, key: &str) -> Option<&Value> {
        self.get(key).filter(|v| !v.is_null())
    }
}
