//! "When this happens, do that."
//!
//! A rule runs at most once for a row in one step. A row that a rule made does
//! not set off rules for new rows. So whatever the rules say, a step ends: two
//! rules that undo each other both run once, and that is it.
//!
//! What a rule does is saved with what set it off, and undone with it.

use crate::dates::{self, Clock, DAY};
use crate::field::{Field, Type};
use crate::filter::Filter;
use crate::formula::{self, Work, needs_rows};
use crate::look::{meet_all, shown_text};
use crate::reach::Known;
use crate::step::{Step, values};
use crate::table::{Input, Sheet};
use crate::value::Val;
use nbk_driver::*;
use std::collections::BTreeSet;

/// A rule that was read.
#[derive(Debug, Clone)]
struct Rule {
    id: String,
    when: Trigger,
    /// Only for rows that pass this.
    only: Filter,
    does: Vec<Does>,
    /// What stopped it last time.
    trouble: String,
    since: Time,
}

#[derive(Debug, Clone)]
enum Trigger {
    Added,
    /// A column got another value, or a certain one.
    Changed(usize, Option<Filter>),
    Date(Date),
    /// A row did not match a view and now it does.
    Enters(Filter),
}

/// When a date counts as reached.
#[derive(Debug, Clone)]
struct Date {
    field: usize,
    days: i64,
    minutes: i64,
    hour: i8,
    minute: i8,
    clock: Clock,
}

#[derive(Debug, Clone)]
enum Does {
    Set(usize, Value),
    Tell(Whom, String),
    Add(Fields, bool),
}

#[derive(Debug, Clone)]
enum Whom {
    Everyone,
    Admins,
    User(String),
    /// Whoever is in a column of people.
    In(usize),
}

/// How often one rule tells people something in one step. Somebody who changes
/// a thousand rows does not want to send a thousand notices.
const TELLS: usize = 20;
/// How many rows one rule adds in one step.
const ADDS: usize = 200;

fn wrong(field: &str, why: impl Into<String>) -> Error {
    Error::bad_input(field, why)
}

impl Rule {
    fn read(record: &Record, views: &[Record], sheet: &Sheet) -> Result<Self> {
        let fields = &record.fields;
        let field = || {
            let name = fields
                .str("field")
                .ok_or_else(|| wrong("field", "is needed"))?;
            sheet.find(name)
        };
        let when = match record.text("when") {
            "added" => Trigger::Added,
            "changed" => {
                let at = field()?;
                if sheet.fields[at].kind.worked_out() || sheet.fields[at].mirror() {
                    return Err(wrong("field", "is worked out, so nobody changes it"));
                }
                let to = fields.there("value").map(|value| {
                    let test = json!({ "field": sheet.fields[at].id, "is": "is", "value": value });
                    Filter::read(&test, sheet, false)
                });
                Trigger::Changed(at, to.transpose()?)
            }
            "date" => {
                let at = field()?;
                if sheet.fields[at].kind != Type::Date {
                    return Err(wrong("field", "is not a date"));
                }
                let time = fields.str("at").unwrap_or("09:00");
                let time = time.split_once(':').and_then(|(h, m)| {
                    let (h, m) = (h.parse().ok()?, m.parse().ok()?);
                    ((0..24).contains(&h) && (0..60).contains(&m)).then_some((h, m))
                });
                let (hour, minute) = time.ok_or_else(|| wrong("at", "is a time such as 09:00"))?;
                let number = |key: &str, most: i64| match record.number(key).unwrap_or_default() {
                    n if n.abs() <= most => Ok(n),
                    _ => Err(wrong(key, "is too many")),
                };
                Trigger::Date(Date {
                    field: at,
                    days: number("days", 3660)?,
                    minutes: number("minutes", 1_000_000)?,
                    hour,
                    minute,
                    clock: Clock::new(sheet.clock.now, fields.str("zone"))?,
                })
            }
            "enters" => {
                let id = fields
                    .str("view")
                    .ok_or_else(|| wrong("view", "is needed"))?;
                let view = views.iter().find(|v| v.id == id);
                let view = view.ok_or_else(|| wrong("view", "is gone"))?;
                let filter = view.fields.there("filter");
                let filter =
                    filter.ok_or_else(|| wrong("view", "has no filter, so every row is in it"))?;
                Trigger::Enters(Filter::read(filter, sheet, true)?)
            }
            _ => return Err(wrong("when", "is added, changed, date or enters")),
        };
        let nothing = Value::Null;
        let does = fields.get("do").and_then(Value::as_array);
        let does = does.filter(|d| !d.is_empty() && d.len() <= 20);
        let does = does.ok_or_else(|| wrong("do", "needs a list of things to do"))?;
        let does: Vec<Does> = does
            .iter()
            .map(|d| Does::read(d, sheet))
            .collect::<Result<_>>()?;
        if let Trigger::Date(date) = &when
            && does
                .iter()
                .any(|d| matches!(d, Does::Set(at, _) if *at == date.field))
        {
            return Err(wrong("do", "cannot change the date it waits for"));
        }
        Ok(Self {
            id: record.id.clone(),
            when,
            only: Filter::read(fields.get("only").unwrap_or(&nothing), sheet, false)?,
            does,
            trouble: record.text("trouble").into(),
            since: record.number("since").unwrap_or(sheet.clock.now),
        })
    }
}

impl Does {
    fn read(value: &Value, sheet: &Sheet) -> Result<Self> {
        if let Some(name) = value["set"].as_str() {
            let at = sheet.find(name)?;
            let field = &sheet.fields[at];
            if !field.typed() || field.id == "parent" {
                return Err(wrong(name, "cannot be set"));
            }
            let value = &value["to"];
            check(sheet, at, value)?;
            return Ok(Self::Set(at, value.clone()));
        }
        if let Some(whom) = value.get("tell") {
            let named = whom.as_str().or_else(|| whom["field"].as_str());
            let whom = match (named, whom["user"].as_str()) {
                (_, Some(user)) => Whom::User(user.into()),
                (Some("everyone"), _) => Whom::Everyone,
                (Some("admins"), _) => Whom::Admins,
                (Some(name), _) => {
                    let at = sheet.find(name)?;
                    if !sheet.fields[at].of_people() {
                        return Err(wrong("tell", format!("{name} does not hold people")));
                    }
                    Whom::In(at)
                }
                _ => return Err(wrong("tell", "needs somebody to tell")),
            };
            let text = value["text"].as_str().unwrap_or("{title}").trim();
            if text.is_empty() || text.len() > 1000 {
                return Err(wrong("text", "needs a few words"));
            }
            return Ok(Self::Tell(whom, text.into()));
        }
        if let Some(row) = value["add"].as_object() {
            for (name, value) in row {
                let at = sheet.find(name)?;
                if !value.as_str().is_some_and(|text| text.contains('{')) {
                    check(sheet, at, value)?;
                }
            }
            return Ok(Self::Add(row.clone(), value["under"] == true));
        }
        Err(wrong("do", "can set, tell or add"))
    }
}

/// Whether a value fits a column.
fn check(sheet: &Sheet, at: usize, value: &Value) -> Result<()> {
    let field = &sheet.fields[at];
    let read = crate::value::read(field, value, &sheet.reader());
    read.map(|_| ())
        .map_err(|no| wrong(&field.id, no.why(field)))
}

/// Checks a rule somebody wrote, and puts IDs in the place of names, so that it
/// still works after something was renamed.
pub(crate) fn settle(record: &mut Record, views: &[Record], sheet: &Sheet) -> Result<()> {
    Rule::read(record, views, sheet)?;
    if let Some(name) = record.fields.str("field") {
        let id = sheet.fields[sheet.find(name)?].id.clone();
        if let Some(value) = record.fields.there("value").cloned() {
            let test = json!({ "field": id, "is": "is", "value": value });
            let settled = crate::views::with_ids(&test, sheet, true);
            record
                .fields
                .insert("value".into(), settled["value"].clone());
        }
        record.fields.insert("field".into(), id.into());
    }
    if let Some(only) = record.fields.there("only") {
        let only = crate::views::with_ids(only, sheet, true);
        record.fields.insert("only".into(), only);
    }
    let Some(Value::Array(does)) = record.fields.get_mut("do") else {
        return Ok(());
    };
    let id = |name: &str| sheet.find(name).map(|at| sheet.fields[at].id.clone());
    for one in does {
        if let Some(name) = one["set"].as_str() {
            let at = sheet.find(name)?;
            let field = &sheet.fields[at];
            if let Some(choice) = one["to"].as_str().and_then(|to| field.choose(to))
                && field.kind.chosen()
            {
                one["to"] = choice.id.clone().into();
            }
            if field.of_people() {
                let ids = crate::value::texts(&one["to"]).unwrap_or_default();
                one["to"] = ids.iter().filter_map(|n| sheet.people.find(n)).collect();
            }
            one["set"] = field.id.clone().into();
        }
        for name in ["tell", "text"] {
            if let Some(text) = one[name].as_str() {
                let text = match name {
                    "text" => text_with_ids(text, sheet),
                    _ if ["everyone", "admins"].contains(&text) => continue,
                    _ => id(text)?,
                };
                one[name] = text.into();
            }
        }
        if let Some(row) = one["add"].as_object() {
            let mut out = Fields::new();
            for (name, value) in row {
                let value = match value.as_str() {
                    Some(text) => text_with_ids(text, sheet).into(),
                    None => value.clone(),
                };
                out.insert(id(name)?, value);
            }
            one["add"] = out.into();
        }
    }
    Ok(())
}

/// Every `{name}` in a text, through a function.
fn each_name(text: &str, with: impl Fn(&str) -> String) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((before, after)) = rest.split_once('{') {
        let Some((name, after)) = after.split_once('}') else {
            break;
        };
        out += before;
        out += &with(name.trim());
        rest = after;
    }
    out + rest
}

fn text_with_ids(text: &str, sheet: &Sheet) -> String {
    each_name(text, |name| match sheet.find(name) {
        Ok(at) => format!("{{{}}}", sheet.fields[at].id),
        Err(_) => format!("{{{name}}}"),
    })
}

/// Finds out who the people are that a rule or a filter mentions.
pub(crate) async fn meet(cx: &Cx, sheet: &mut Sheet, rule: &Record) -> Result<()> {
    let mut names = Vec::new();
    if let Some(only) = rule.fields.there("only") {
        Filter::names(only, sheet, &mut names);
    }
    // Whatever else could be a name. Asking about one that is not costs little.
    let does = rule.fields.get("do").and_then(Value::as_array);
    for one in does.into_iter().flatten() {
        let set = one["set"].as_str().and_then(|name| sheet.find(name).ok());
        if set.is_some_and(|at| sheet.fields[at].of_people()) {
            names.extend(crate::value::texts(&one["to"]).unwrap_or_default());
        }
        for (name, value) in one["add"].as_object().into_iter().flatten() {
            if sheet
                .find(name)
                .is_ok_and(|at| sheet.fields[at].of_people())
            {
                names.extend(crate::value::texts(value).unwrap_or_default());
            }
        }
    }
    if let Some(value) = rule.fields.there("value") {
        let of_people = |name: &str| {
            sheet
                .find(name)
                .is_ok_and(|at| sheet.fields[at].of_people())
        };
        if rule.fields.str("field").is_some_and(of_people) {
            names.extend(crate::value::texts(value).unwrap_or_default());
        }
    }
    sheet.people.meet(cx, &names).await
}

async fn load(step: &mut Step<'_>) -> Result<Vec<Rule>> {
    let on = Query::of("rule", 0).only("on", Is::Equal, true).up("pos");
    let rules = step.cx.all(on).await?;
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let views = step.cx.all(Query::of("view", 0)).await?;
    // One that does not make sense any more, because a column is gone, waits
    // until somebody looks at it. `health` says so.
    for record in rules.iter().chain(&views) {
        meet(step.cx, &mut step.sheet, record).await?;
        let mut names = Vec::new();
        if let Some(filter) = record.fields.there("filter") {
            Filter::names(filter, &step.sheet, &mut names);
        }
        step.sheet.people.meet(step.cx, &names).await?;
    }
    let read = rules.iter().map(|r| Rule::read(r, &views, &step.sheet));
    Ok(read.flatten().collect())
}

/// Runs the rules for everything that changed in this step.
pub(crate) async fn follow(step: &mut Step<'_>) -> Result<()> {
    let rules = load(step).await?;
    let mut done = BTreeSet::new();
    let mut told = vec![0; rules.len()];
    let mut added = vec![0; rules.len()];
    loop {
        let mut anything = false;
        for (n, rule) in rules.iter().enumerate() {
            for id in step.touched.clone() {
                if done.contains(&(n, id.clone())) || !sets_off(step, rule, &id).await? {
                    continue;
                }
                done.insert((n, id.clone()));
                anything = true;
                run(step, rule, &id, &mut told[n], &mut added[n]).await?;
            }
        }
        if !anything {
            return Ok(());
        }
    }
}

/// Whether a row passes a filter, now or before this step.
async fn passes(step: &Step<'_>, filter: &Filter, id: &str, row: &Fields) -> Result<bool> {
    let mut used = Vec::new();
    filter.fields(&mut used);
    let mut known = Known::default();
    if used.iter().any(|at| needs_rows(&step.sheet, *at)) {
        known = step.known_rows();
        known.rows.insert(id.to_owned(), row.clone());
        known
            .reach(step.cx, &step.sheet, &[id.to_owned()], &used)
            .await?;
    }
    let work = Work::new(&step.sheet, &known);
    Ok(filter.holds(&work, id, row))
}

async fn sets_off(step: &Step<'_>, rule: &Rule, id: &str) -> Result<bool> {
    let Some(draft) = step.drafts.get(id) else {
        return Ok(false);
    };
    let Some(now) = &draft.now else {
        return Ok(false);
    };
    let new = draft.before.is_none();
    let fits = match (&rule.when, &draft.before) {
        (Trigger::Added, before) => before.is_none() && !draft.made_by_rule,
        (Trigger::Changed(at, to), Some(before)) => {
            let field = &step.sheet.fields[*at];
            let keys = [field.key().to_owned(), field.end()];
            let changed = keys.iter().any(|key| before.get(key) != now.get(key));
            changed
                && match to {
                    Some(to) => passes(step, to, id, now).await?,
                    None => true,
                }
        }
        (Trigger::Enters(filter), before) => {
            let was = match before {
                Some(before) => passes(step, filter, id, before).await?,
                None => draft.made_by_rule,
            };
            (new || draft.before != draft.now) && !was && passes(step, filter, id, now).await?
        }
        _ => false,
    };
    Ok(fits && passes(step, &rule.only, id, now).await?)
}

/// Does what a rule says for one row. Something that does not work is noted on
/// the rule and never stops what people were doing.
async fn run(
    step: &mut Step<'_>,
    rule: &Rule,
    id: &str,
    told: &mut usize,
    added: &mut usize,
) -> Result<()> {
    let mut trouble = String::new();
    let when = match &rule.when {
        Trigger::Date(date) => {
            let key = date.key(&step.sheet.fields[date.field]);
            let value = step.row(id).await?.get(&key).cloned();
            value.and_then(|value| date.said(&value))
        }
        _ => None,
    };
    let when = when.unwrap_or_default();
    for does in &rule.does {
        match does {
            Does::Set(at, value) => {
                let value = filled(step, id, value, &when).await?;
                let by_hand = step.drafts.get(id).is_some_and(|d| d.by_hand);
                if let Err(why) = step.try_set(id, *at, &value).await? {
                    trouble = format!("{}: {why}", step.sheet.fields[*at].name);
                }
                // The person who set it off did not type this.
                if let Some(draft) = step.drafts.get_mut(id) {
                    draft.by_hand = by_hand;
                }
            }
            Does::Tell(whom, text) => {
                *told += 1;
                if *told > TELLS {
                    continue;
                }
                let text = filled(step, id, &text.clone().into(), &when).await?;
                let to: Vec<To> = match whom {
                    Whom::Everyone => vec![To::Everyone],
                    Whom::Admins => vec![To::Admins],
                    Whom::User(user) => vec![To::User(user.clone())],
                    Whom::In(at) => {
                        let key = step.sheet.fields[*at].key().to_owned();
                        let row = step.row(id).await?;
                        let mut all = row.list(&key);
                        all.extend(row.str(&key).map(str::to_owned));
                        all.into_iter().map(To::User).collect()
                    }
                };
                let about = Some(format!("#row/{id}"));
                for to in to {
                    step.out.notices.push(Notice {
                        to,
                        id: "rule".into(),
                        values: values(json!({ "text": text })),
                        about: about.clone(),
                        file: None,
                    });
                }
            }
            Does::Add(row, under) => {
                *added += 1;
                if *added > ADDS {
                    trouble = format!("it would have added more than {ADDS} rows at once");
                    continue;
                }
                let place = step.gap(None, None).await?;
                let place = step.places(place, 1).remove(0);
                let new = step.add(under.then_some(id), place).await?;
                for (name, value) in row {
                    let value = filled(step, id, value, &when).await?;
                    let Ok(at) = step.sheet.find(name) else {
                        trouble = format!("there is no field called {name} any more");
                        continue;
                    };
                    if let Err(why) = step.try_set(&new, at, &value).await? {
                        trouble = format!("{}: {why}", step.sheet.fields[at].name);
                    }
                }
                if let Some(draft) = step.drafts.get_mut(&new) {
                    (draft.made_by_rule, draft.by_hand) = (true, false);
                }
            }
        }
    }
    if trouble != rule.trouble {
        let mut patch = Record::new("rule", &rule.id);
        let trouble = Some(trouble).filter(|t| !t.is_empty());
        patch
            .fields
            .insert("trouble".into(), trouble.map_or(Value::Null, Value::from));
        let id = rule.id.clone();
        let mine = |c: &Change| matches!(c, Change::Patch(r) if r.kind == "rule" && r.id == id);
        step.out.changes.retain(|c| !mine(c));
        step.out.changes.push(Change::Patch(patch));
    }
    Ok(())
}

/// A value with what the row says in the place of every `{name}`, and the day a
/// rule waited for in the place of `{when}`.
async fn filled(step: &mut Step<'_>, id: &str, value: &Value, when: &str) -> Result<Value> {
    let Some(text) = value.as_str().filter(|t| t.contains('{')) else {
        return Ok(value.clone());
    };
    let row = Record {
        kind: "row".into(),
        id: id.to_owned(),
        fields: step.row(id).await?.clone(),
    };
    let every: Vec<usize> = (0..step.sheet.fields.len()).collect();
    let mut known = step.known_rows();
    known
        .reach(step.cx, &step.sheet, &[id.to_owned()], &every)
        .await?;
    meet_all(step.cx, &mut step.sheet, std::iter::once(&row.fields)).await?;
    let work = Work::new(&step.sheet, &known);
    let text = each_name(text, |name| match step.sheet.at(name) {
        Some(at) if step.sheet.fields[at].id == "title" => formula::title(&row.fields).into(),
        // What cannot be worked out is left out, and not explained in the text.
        Some(at) => match work.value(&row.id, &row.fields, at) {
            Val::Bad(_) => String::new(),
            _ => shown_text(&work, &row, at),
        },
        None if name.eq_ignore_ascii_case("when") => when.to_owned(),
        None => String::new(),
    });
    Ok(text.into())
}

impl Date {
    /// The key a row keeps this date under. A meeting is reached when it
    /// starts, and a task when it is due.
    fn key(&self, field: &Field) -> String {
        match field.has_end() && !field.time {
            true => field.end(),
            false => field.id.clone(),
        }
    }

    /// The day of a row the way somebody would say it now: `today`, or `23 Dec`.
    /// A rule runs late when the server was off, and then a text that always
    /// says "today" would not be true.
    fn said(&self, value: &Value) -> Option<String> {
        let day = match value.as_i64() {
            Some(at) => self.clock.day_of(at)?,
            None => dates::day(value.as_str()?)?,
        };
        let today = self.clock.today();
        Some(match dates::days_between(today, day) {
            0 => "today".into(),
            1 => "tomorrow".into(),
            -1 => "yesterday".into(),
            _ if day.year() == today.year() => day.strftime("%-d %b").to_string(),
            _ => day.strftime("%-d %b %Y").to_string(),
        })
    }

    fn moment(&self, value: &Value) -> Option<Time> {
        let minutes = self.minutes * 60_000;
        if let Some(at) = value.as_i64() {
            return at.checked_add(self.days * DAY + minutes);
        }
        let day = dates::add_days(dates::day(value.as_str()?)?, self.days)?;
        self.clock
            .at(day, self.hour, self.minute)?
            .checked_add(minutes)
    }

    /// A value no later than any whose moment is after this time.
    fn earliest(&self, after: Time, field: &Field) -> Option<Value> {
        let shift = self.days * DAY + self.minutes * 60_000;
        let at = after.checked_sub(shift)?;
        Some(match field.time {
            true => at.into(),
            // Two days to spare, for the time of day and the zone.
            false => dates::add_days(self.clock.day_of(at)?, -2)?
                .to_string()
                .into(),
        })
    }

    async fn next(&self, step: &Step<'_>, after: Time) -> Result<Option<Time>> {
        let field = &step.sheet.fields[self.field];
        let key = self.key(field);
        let Some(mut from) = self.earliest(after, field) else {
            return Ok(None);
        };
        // At most a few days are past already.
        for _ in 0..6 {
            let next = Query::of("row", 1).only(&key, Is::AtLeast, from).up(&key);
            let Some(row) = step.cx.records(&next).await?.pop() else {
                return Ok(None);
            };
            let value = row.fields.get(&key).cloned().unwrap_or_default();
            match (self.moment(&value), &value) {
                (Some(at), _) if at > after => return Ok(Some(at)),
                (_, Value::String(day)) => {
                    let next = dates::day(day).and_then(|day| dates::add_days(day, 1));
                    let Some(next) = next else {
                        return Ok(None);
                    };
                    from = next.to_string().into();
                }
                (_, at) => from = (at.as_i64().unwrap_or_default() + 1).into(),
            }
        }
        Ok(None)
    }
}

/// Asks to be woken when the next date is reached, if this step could have
/// changed that.
pub(crate) async fn wake(step: &mut Step<'_>) -> Result<()> {
    let mut next: Option<Time> = None;
    for rule in load(step).await? {
        let Trigger::Date(date) = &rule.when else {
            continue;
        };
        let key = date.key(&step.sheet.fields[date.field]);
        for draft in step.drafts.values() {
            let now = draft.now.as_ref().and_then(|now| now.there(&key));
            let was = draft.before.as_ref().and_then(|before| before.there(&key));
            if let Some(now) = now.filter(|now| Some(*now) != was) {
                let at = date.moment(now).filter(|at| *at > step.cx.now);
                next = [next, at].into_iter().flatten().min();
            }
        }
    }
    if let Some(at) = next {
        step.out = std::mem::take(&mut step.out).wake("dates", at);
    }
    Ok(())
}

/// The next moment any rule waits for.
async fn next(step: &mut Step<'_>, after: Time) -> Result<Option<Time>> {
    let mut next = None;
    for rule in load(step).await? {
        if let Trigger::Date(date) = &rule.when {
            next = [next, date.next(step, after).await?]
                .into_iter()
                .flatten()
                .min();
        }
    }
    Ok(next)
}

/// Runs the rules whose date has come since the last time.
pub(crate) async fn reached(cx: &Cx, memo: &Value) -> Result<Outcome> {
    let sheet = Sheet::load(cx).await?;
    let mut step = Step::new(cx, sheet);
    let last = memo.as_i64();
    for rule in load(&mut step).await? {
        let Trigger::Date(date) = &rule.when else {
            continue;
        };
        // A new rule does not look back at everything that ever was.
        let from = last.unwrap_or(rule.since).max(rule.since);
        let field = &step.sheet.fields[date.field];
        let key = date.key(field);
        let Some(first) = date.earliest(from, field) else {
            continue;
        };
        let due = Query::of("row", 0)
            .only(&key, Is::AtLeast, first)
            .only("archived", Is::Not, true)
            .up(&key);
        let mut query = Query { limit: 500, ..due };
        let (mut told, mut added) = (0, 0);
        'rows: loop {
            let page = cx.records(&query).await?;
            query.after = page.last().map(|last| query.place(last));
            let full = page.len() == query.limit;
            for row in page {
                let at = row.fields.get(&key).and_then(|v| date.moment(v));
                match at {
                    Some(at) if at > cx.now => break 'rows,
                    Some(at) if at > from => {}
                    _ => continue,
                }
                let id = row.id.clone();
                if !step.drafts.contains_key(&id) {
                    step.take(row);
                }
                let now = step.row(&id).await?.clone();
                if passes(&step, &rule.only, &id, &now).await? {
                    run(&mut step, &rule, &id, &mut told, &mut added).await?;
                }
            }
            if !full {
                break;
            }
        }
    }
    let next = next(&mut step, cx.now).await?;
    let mut out = step.finish().await?;
    out.memo = cx.now.into();
    if let Some(at) = next {
        out = out.wake("dates", at);
    }
    // Nobody did this, so it is not news. What it changed is in the history.
    out.activity.clear();
    Ok(out)
}

/// What is wrong with the rules, in words.
pub(crate) async fn trouble(cx: &Cx) -> Result<Option<String>> {
    let rules = cx
        .all(Query::of("rule", 0).only("on", Is::Equal, true))
        .await?;
    if rules.is_empty() {
        return Ok(None);
    }
    let mut sheet = Sheet::load(cx).await?;
    let views = cx.all(Query::of("view", 0)).await?;
    for rule in &rules {
        let name = rule.text("name");
        meet(cx, &mut sheet, rule).await?;
        let why = match Rule::read(rule, &views, &sheet) {
            Err(why) => why.to_string(),
            Ok(_) if !rule.text("trouble").is_empty() => rule.text("trouble").to_owned(),
            Ok(_) => continue,
        };
        return Ok(Some(format!("The rule {name} does not work: {why}")));
    }
    Ok(None)
}

/// The next moment one rule waits for, before it is saved.
pub(crate) async fn next_of(
    cx: &Cx,
    sheet: Sheet,
    rule: &Record,
    views: &[Record],
) -> Result<Option<Time>> {
    let read = Rule::read(rule, views, &sheet)?;
    let Trigger::Date(date) = &read.when else {
        return Ok(None);
    };
    let step = Step::new(cx, sheet);
    date.next(&step, cx.now).await
}
