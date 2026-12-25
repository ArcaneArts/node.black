//! Telling guests what changed. People here get a notice with a calendar file.
//! An address gets a letter, which waits until the mail account of whoever
//! invites takes it along.

use crate::ics::{self, Guest, Sheet};
use crate::series::Occurrence;
use crate::timing::Timing;
use crate::whole::Whole;
use nbk_driver::*;

/// What there is to tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    Invited,
    Moved,
    Changed,
    Cancelled,
}

impl News {
    fn notice(self) -> &'static str {
        match self {
            Self::Invited => "invited",
            Self::Moved => "moved",
            Self::Changed => "changed",
            Self::Cancelled => "cancelled",
        }
    }
    fn method(self) -> (&'static str, &'static str) {
        match self {
            Self::Cancelled => ("cancel", "CANCEL"),
            _ => ("request", "REQUEST"),
        }
    }
}

/// Title and time, for a sentence.
pub fn sentence(whole: &Whole, one: &Occurrence) -> Fields {
    let mut out = Fields::new();
    // Never the private title. Everybody can read this.
    let fields = whole.series.fields(one);
    out.insert(
        "title".into(),
        fields.get("title").cloned().unwrap_or("Untitled".into()),
    );
    when(&one.timing, &mut out);
    out
}

/// When something starts: `first` is a moment, which everybody sees on their own
/// clock, and `day` is a whole day in words.
pub fn when(timing: &Timing, out: &mut Fields) {
    match timing {
        Timing::Days { first, .. } => {
            let day = first.strftime("%a %-d %b %Y").to_string();
            out.insert("day".into(), day.into());
        }
        Timing::Clock { .. } => {
            let start = timing.span(&crate::zones::Zone::utc()).0;
            out.insert("first".into(), start.into());
        }
    }
}

/// `moved`, or its twin for something that takes whole days.
pub fn worded(word: &'static str, values: &Fields) -> &'static str {
    match word {
        "moved" if values.contains_key("day") => "moved_day",
        word => word,
    }
}

/// Tells the guests of an event. `sheets` is what they should have in their own
/// calendars, one for each part.
pub async fn guests(
    cx: &Cx,
    mut out: Outcome,
    event: &str,
    news: News,
    (to, sheets): (&[Guest], &[Sheet]),
    mut values: Fields,
) -> Result<Outcome> {
    let me = cx.caller.user.as_deref();
    let here: Vec<&str> = to
        .iter()
        .filter_map(|g| g.user.as_deref())
        .filter(|u| Some(*u) != me)
        .collect();
    let away: Vec<&str> = to
        .iter()
        .filter(|g| g.user.is_none())
        .filter_map(|g| g.email.as_deref())
        .collect();
    if (here.is_empty() && away.is_empty()) || sheets.is_empty() {
        return Ok(out);
    }
    let (method, word) = news.method();
    let title = values
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if !here.is_empty() {
        let file = cx
            .put_blob(
                "invitations",
                ics::write_all(sheets, Some(word), None).into_bytes(),
            )
            .await?;
        values.insert("who".into(), me.unwrap_or_default().into());
        for user in here {
            out.notices.push(Notice {
                to: To::User(user.to_owned()),
                id: worded(news.notice(), &values).into(),
                values: values.clone(),
                about: Some(format!("#event/{event}")),
                file: Some(file.clone()),
            });
        }
    }
    if away.is_empty() {
        return Ok(out);
    }
    let subject = match news {
        News::Invited => format!("Invitation: {title}"),
        News::Moved | News::Changed => format!("Changed: {title}"),
        News::Cancelled => format!("Cancelled: {title}"),
    };
    for sheet in sheets {
        let id = &sheet.series.parts[0].id;
        out = letter(
            cx,
            out,
            (id, event),
            (method, &subject),
            &away,
            ics::write(sheet, Some(word)),
        )
        .await?;
    }
    Ok(out)
}

/// How a line about guests is worded: for somebody here, for somebody with only
/// an address, and for a crowd.
pub struct Line {
    here: &'static str,
    away: &'static str,
    many: &'static str,
}

pub const INVITED: Line = Line {
    here: "invited_user",
    away: "invited",
    many: "invited_many",
};
pub const UNINVITED: Line = Line {
    here: "uninvited_user",
    away: "uninvited",
    many: "uninvited_many",
};

/// Notes in the history what happened to guests.
pub fn note(out: &mut Outcome, line: &Line, guests: &[Guest], values: &Fields) {
    if guests.len() > 3 {
        let mut values = values.clone();
        values.insert("count".into(), guests.len().into());
        out.activity.push(Activity::new(line.many, values));
        return;
    }
    for guest in guests {
        out.activity
            .push(about(guest, (line.here, line.away), values));
    }
}

/// A line about one guest. Somebody here is kept by their ID, and whoever shows
/// the line puts in the name they have by then.
pub fn about(
    guest: &Guest,
    (here, away): (&'static str, &'static str),
    values: &Fields,
) -> Activity {
    let mut values = values.clone();
    match &guest.user {
        Some(user) => {
            values.insert("user".into(), user.clone().into());
            Activity::new(here, values)
        }
        None => {
            values.insert("who".into(), guest.called().into());
            Activity::new(away, values)
        }
    }
}

/// Puts a letter in the calendar, for whoever brings it to the mail. A newer one
/// about the same thing takes the place of one that is still waiting.
pub async fn letter(
    cx: &Cx,
    mut out: Outcome,
    (part, event): (&str, &str),
    (method, subject): (&str, &str),
    to: &[&str],
    file: String,
) -> Result<Outcome> {
    let id = format!("{part}_{method}");
    let mut to: Vec<String> = to.iter().map(|t| (*t).to_owned()).collect();
    if let Some(waiting) = cx.find("letter", &id).await? {
        let more = waiting.texts("to").into_iter().map(str::to_owned);
        to.extend(more.filter(|t| !to.contains(t)).collect::<Vec<_>>());
    }
    let file = cx.put_blob("invitations", file.into_bytes()).await?;
    let mut record = Record::new("letter", &id)
        .with("to", to)
        .with("method", method)
        .with("title", subject)
        .with("file", file.id)
        .with("event", event)
        .with("made", cx.now);
    if let Some(me) = &cx.caller.user {
        record = record.with("by", me.clone());
    }
    let mut letters = out
        .reply
        .get("letters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    letters.push(id.into());
    if !out.reply.is_object() {
        out.reply = json!({});
    }
    out.reply["letters"] = letters.into();
    Ok(out.put(record))
}

/// Who somebody means: a name or an ID here, or a mail address.
pub async fn who(cx: &Cx, text: &str) -> Result<Guest> {
    let text = text.trim();
    let (name, address) = match text.strip_suffix('>').and_then(|t| t.split_once('<')) {
        Some((name, address)) => (name.trim().trim_matches('"'), address.trim()),
        None => ("", text),
    };
    let wrong = |why: String| Error::bad_input("guests", why);
    if let Some((before, after)) = address.split_once('@') {
        let fits = |part: &str| {
            !part.is_empty() && !part.contains(|c: char| c.is_whitespace() || c.is_control())
        };
        if !fits(before) || !fits(after) || address.len() > 254 {
            return Err(wrong(format!("{address:?} is not a mail address")));
        }
        let known = cx.people(address).await?;
        if let Some(person) = known
            .into_iter()
            .find(|p| p.email.eq_ignore_ascii_case(address))
        {
            return crate::whole::somebody(cx, &person.id).await;
        }
        return Ok(Guest {
            email: Some(address.to_owned()),
            name: Some(name.to_owned()).filter(|n| !n.is_empty()),
            ..Guest::default()
        });
    }
    if cx.person(address).await?.is_some() {
        return crate::whole::somebody(cx, address).await;
    }
    let found = cx.people(address).await?;
    let exact = found.iter().find(|p| p.name.eq_ignore_ascii_case(address));
    match (exact, found.as_slice()) {
        (Some(person), _) | (None, [person]) => crate::whole::somebody(cx, &person.id).await,
        (None, []) => Err(wrong(format!(
            "nobody here is called {address:?}. Use a mail address for people outside"
        ))),
        (None, all) => {
            let names: Vec<_> = all.iter().take(5).map(|p| p.name.as_str()).collect();
            Err(wrong(format!("{address:?} could be {}", names.join(", "))))
        }
    }
}
