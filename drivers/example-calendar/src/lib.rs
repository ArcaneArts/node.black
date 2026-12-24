//! A small calendar. The example to copy for anything made of records.
//!
//! It leaves out what a real calendar needs, such as repeating events and time
//! zones, and refuses files that use them. Refusing is better than dropping
//! something quietly.

mod ics;

use nbk_driver::*;

/// Adds the `example_calendar` kind.
pub struct Calendars;

const SOON: Time = 10 * 60 * 1000;

#[async_trait]
impl Driver for Calendars {
    fn manifest(&self) -> Manifest {
        let title = || FieldDef::new("title", "Title", Holds::Text);
        let start = || FieldDef::new("start", "Starts", Holds::Time);
        let end = || FieldDef::new("end", "Ends", Holds::Time);
        let place = || FieldDef::new("place", "Place", Holds::Text);
        let action = |id: &str, name: &str, on: Option<&str>, input| ActionDef {
            id: id.into(),
            name: name.into(),
            needs: Level::Write,
            on: on.map(Into::into),
            input,
            undo: Undo::Automatic,
            can_wait: true,
        };
        let line = |id: &str, text: &str| ActivityDef {
            id: id.into(),
            text: text.into(),
        };
        Manifest {
            id: "example_calendar".into(),
            version: "0.1.0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                id: "example_calendar".into(),
                name: "Calendar".into(),
                backing: Backing::Owned,
                sync: SyncWay::Records,
                extensions: vec!["ics".into()],
                records: vec![RecordDef {
                    id: "event".into(),
                    fields: vec![
                        title().required(),
                        start().required().indexed(),
                        end().required(),
                        place(),
                    ],
                }],
                actions: vec![
                    action(
                        "add",
                        "Add event",
                        None,
                        vec![
                            title().required(),
                            start().required(),
                            end().required(),
                            place(),
                        ],
                    ),
                    action("move", "Move", Some("event"), vec![start().required()]),
                    action("remove", "Remove", Some("event"), vec![]),
                ],
                activity: vec![
                    line("added", "added {title}"),
                    line("moved", "moved {title} to {start}"),
                    line("changed", "changed {title}"),
                    line("removed", "removed {title}"),
                    line("soon", "{title} starts soon"),
                ],
                runners: vec![RunnerDef {
                    id: "remind".into(),
                    when: When::Every(60),
                }],
                provides: vec![Provides {
                    shape: "events".into(),
                    record: "event".into(),
                    fields: ["title", "start", "end"]
                        .map(|f| (f.into(), f.into()))
                        .into(),
                }],
            }],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        match (call.action.as_str(), &call.on) {
            ("add", None) => {
                let event = Record {
                    kind: "event".into(),
                    id: cx.new_id(),
                    fields: call.input.clone(),
                };
                Ok(Outcome::default()
                    .reply(json!({ "id": event.id }))
                    .say("added", &event)
                    .change(Change::Put(event)))
            }
            ("move", Some(event)) => {
                let start = call
                    .input
                    .get("start")
                    .and_then(Value::as_i64)
                    .unwrap_or_default();
                let end = event
                    .number("end")
                    .zip(event.number("start"))
                    .and_then(|(end, old)| start.checked_add(end.checked_sub(old)?));
                let end = end.ok_or_else(|| Error::bad_input("start", "is too far away"))?;
                let mut moved = event.clone();
                moved.fields.insert("start".into(), start.into());
                let mut patch = Record {
                    fields: Fields::new(),
                    ..event.clone()
                };
                patch.fields.insert("start".into(), start.into());
                patch.fields.insert("end".into(), end.into());
                Ok(Outcome::default()
                    .say("moved", &moved)
                    .change(Change::Patch(patch)))
            }
            ("remove", Some(event)) => {
                let gone = Change::Remove {
                    kind: event.kind.clone(),
                    id: event.id.clone(),
                };
                Ok(Outcome::default().say("removed", event).change(gone))
            }
            (other, _) => Err(Error::unsupported(format!("action {other}"))),
        }
    }

    async fn check(&self, _cx: &Cx, _kind: &str, after: Option<&Record>) -> Result<()> {
        let Some(event) = after else { return Ok(()) };
        let (start, end) = (
            event.number("start").unwrap_or_default(),
            event.number("end").unwrap_or_default(),
        );
        if end < start {
            return Err(Error::bad_input("end", "is before the start"));
        }
        for field in ["title", "place"] {
            if event
                .text(field)
                .chars()
                .any(|c| c.is_control() && c != '\n')
            {
                return Err(Error::bad_input(field, "has invisible characters in it"));
            }
        }
        for (field, time) in [("start", start), ("end", end)] {
            if ics::stamp(time).is_none() || time % 1000 != 0 {
                return Err(Error::bad_input(
                    field,
                    "must be a whole second in a year up to 9999",
                ));
            }
        }
        Ok(())
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Result<Outcome> {
        if runner != "remind" {
            return Err(Error::unsupported(format!("runner {runner}")));
        }
        // From where the last run stopped, so nobody is reminded twice.
        let to = cx.now + SOON;
        let from = memo.as_i64().unwrap_or(cx.now);
        let mut query = Query {
            kind: "event".into(),
            by: Some("start".into()),
            from: Some(from),
            to: Some(to),
            after: None,
            limit: 100,
        };
        let mut out = Outcome {
            memo: to.into(),
            ..Outcome::default()
        };
        loop {
            let page = cx.records(&query).await?;
            for event in &page {
                out = out.say("soon", event);
            }
            match page.last() {
                Some(last) if page.len() == query.limit => query.after = Some(query.place(last)),
                _ => return Ok(out),
            }
        }
    }

    async fn export(&self, _cx: &Cx, record: &Record) -> Result<File> {
        ics::write(record)
    }

    async fn import(&self, cx: &Cx, file: &File, existing: Option<&Record>) -> Result<Outcome> {
        let fields = ics::read(&file.bytes)?;
        let id = existing.map_or_else(|| cx.new_id(), |e| e.id.clone());
        let event = Record {
            kind: "event".into(),
            id,
            fields,
        };
        Ok(Outcome::default()
            .say(
                if existing.is_some() {
                    "changed"
                } else {
                    "added"
                },
                &event,
            )
            .change(Change::Put(event)))
    }

    async fn scrape(&self, _cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        let Item::Record(event) = item else {
            return Ok(vec![]);
        };
        let (title, text) = (
            event.text("title").to_owned(),
            event.text("place").to_owned(),
        );
        Ok(vec![Piece {
            title,
            text,
            when: event.number("start"),
            facts: Fields::new(),
        }])
    }

    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        let query = Query {
            kind: "event".into(),
            by: Some("start".into()),
            from: Some(cx.now),
            limit: 1000,
            ..Query::default()
        };
        let count = cx.records(&query).await?.len() as u64;
        Ok(vec![Stat {
            id: "upcoming".into(),
            name: "Upcoming events".into(),
            count,
        }])
    }
}
