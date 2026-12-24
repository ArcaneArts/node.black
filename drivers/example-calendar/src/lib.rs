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
        Manifest {
            id: "example_calendar".into(),
            version: "0.1.0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                extensions: vec!["ics".into()],
                records: vec![
                    RecordDef::new(
                        "event",
                        vec![
                            title().required(),
                            start().required().indexed(),
                            end().required(),
                            place(),
                        ],
                    )
                    .file("ics"),
                    // Everyone has their own, and only sees their own.
                    RecordDef::new("star", vec![]).personal(),
                ],
                actions: vec![
                    ActionDef::new("add", "Add event").input(vec![
                        title().required(),
                        start().required(),
                        end().required(),
                        place(),
                    ]),
                    ActionDef::new("move", "Move")
                        .on("event")
                        .input(vec![start().required()]),
                    ActionDef::new("remove", "Remove").on("event"),
                    ActionDef::new("star", "Star")
                        .on("event")
                        .needs(Level::Read),
                ],
                activity: vec![
                    ActivityDef::new("added", "added {title}"),
                    ActivityDef::new("moved", "moved {title} to {start}"),
                    ActivityDef::new("changed", "changed {title}"),
                    ActivityDef::new("removed", "removed {title}"),
                ],
                notices: vec![NoticeDef::new("soon", "{title} starts soon")],
                runners: vec![RunnerDef {
                    id: "remind".into(),
                    when: When::Every(60),
                }],
                provides: vec![Provides {
                    shape: "events".into(),
                    record: "event".into(),
                    fields: ["title", "start", "end", "place"]
                        .map(|f| (f.into(), f.into()))
                        .into(),
                }],
                ..Kind::records("example_calendar", "Calendar")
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
            ("remove", Some(event)) => Ok(Outcome::default().say("removed", event).remove(event)),
            ("star", Some(event)) => Ok(match cx.find("star", &event.id).await? {
                Some(star) => Outcome::default().remove(&star),
                None => Outcome::default().put(Record::new("star", &event.id)),
            }),
            (other, _) => Err(Error::unsupported(format!("action {other}"))),
        }
    }

    async fn check(&self, _cx: &Cx, kind: &str, after: Option<&Record>) -> Result<()> {
        let Some(event) = after.filter(|_| kind == "event") else {
            return Ok(());
        };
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
        let soon =
            Query::of("event", 0)
                .only("start", Is::AtLeast, from)
                .only("start", Is::Below, to);
        let mut out = Outcome {
            memo: to.into(),
            ..Outcome::default()
        };
        for event in cx.all(soon).await? {
            out = out.tell(To::Everyone, "soon", &event);
        }
        Ok(out)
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
        if event.kind != "event" {
            return Ok(vec![]);
        }
        let (title, text) = (
            event.text("title").to_owned(),
            event.text("place").to_owned(),
        );
        Ok(vec![Piece {
            title,
            text,
            when: event.number("start"),
            ..Piece::default()
        }])
    }

    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        let upcoming = Query::of("event", 0).only("start", Is::AtLeast, cx.now);
        let count = cx.count(&upcoming).await?;
        Ok(vec![Stat {
            id: "upcoming".into(),
            name: "Upcoming events".into(),
            count,
        }])
    }
}
