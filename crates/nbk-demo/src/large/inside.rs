//! One node with a great deal in it, of each kind.

use super::{Hand, Yard, mix, prose, rare, word};
use crate::{Error, Result};
use jiff::Timestamp;
use jiff::fmt::rfc2822;
use jiff::tz::TimeZone;
use nbk_core::{Core, Time};
use nbk_driver::{Ask, Body, Value, json};
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};
use tokio::io::AsyncReadExt;

/// How many messages a device sends at once.
const MESSAGES: usize = 1000;
/// How many rows are added at once.
const ROWS: usize = 5_000;
/// How many events are in one calendar file.
const EVENTS: usize = 1_000;
/// How many rows the other table has, which every row leads to.
const BOATS: usize = 500;
/// How many files there are in the repository.
const SOURCES: usize = 5_000;

const STATUS: [&str; 3] = ["To do", "Doing", "Done"];
const PRIORITY: [&str; 4] = ["Urgent", "High", "Normal", "Low"];
const PLACES: [&str; 4] = ["Workshop", "Office", "Harbor", "Away"];
const TAGS: [&str; 5] = ["wood", "metal", "paint", "paper", "outside"];

const MINUTE: Time = 60_000;
const DAY: Time = 24 * 60 * MINUTE;

fn wrong(e: impl std::fmt::Display) -> Error {
    Error::Script(e.to_string())
}

fn moment(at: Time) -> Result<Timestamp> {
    Timestamp::from_millisecond(at).map_err(wrong)
}

async fn field(hand: &Hand, table: &str, field: Value) -> Result<()> {
    hand.act(table, "add_field", field).await?;
    Ok(())
}

/// A list of tasks with 20 columns. Every task belongs to a boat in another
/// table, and each table counts something in the other.
pub(super) async fn rows(yard: &Yard, count: usize) -> Result<String> {
    let dana = &yard.dana;
    let empty = json!({ "template": "empty" });
    let boats = dana.make_with(&yard.top, "boats", "table", empty).await?;
    let price = json!({ "name": "Price", "type": "money", "currency": "EUR" });
    field(dana, &boats, price).await?;
    let new = |n: usize| json!({ "title": format!("{} {n}", rare(n, 20)), "price": 900 + n });
    let new: Vec<_> = (0..BOATS.min(count)).map(new).collect();
    let made = dana.act(&boats, "add_many", json!({ "rows": new })).await?;
    let made = made["reply"]["ids"].as_array().cloned().unwrap_or_default();
    let boat = |n: usize| {
        let id = made[mix(n, 21) % made.len()].as_str().unwrap_or_default();
        format!("{boats}#row/{id}")
    };

    let tasks = json!({ "template": "tasks" });
    let table = dana.make_with(&yard.top, "many rows", "table", tasks);
    let table = table.await?;
    for new in [
        json!({ "name": "Boat", "type": "relation", "to": boats }),
        json!({ "name": "Hours", "type": "number" }),
        json!({ "name": "Rate", "type": "money", "currency": "EUR" }),
        json!({ "name": "Place", "type": "one_of", "options": PLACES }),
        json!({ "name": "Tags", "type": "several_of", "options": TAGS }),
        json!({ "name": "Paid", "type": "checkbox" }),
        json!({ "name": "Customer", "type": "text" }),
        json!({ "name": "Email", "type": "email" }),
        json!({ "name": "Page", "type": "web" }),
        json!({ "name": "Phone", "type": "phone" }),
        json!({ "name": "Ordered", "type": "date" }),
        json!({ "name": "Stars", "type": "rating", "max": 5 }),
        json!({ "name": "Notes", "type": "long_text" }),
        json!({ "name": "Cost", "type": "formula", "formula": "{Hours} * {Rate}" }),
        json!({ "name": "Boats", "type": "rollup", "over": "Boat", "how": "count" }),
    ] {
        field(dana, &table, new).await?;
    }
    let who = [
        dana.who.user.to_string(),
        yard.sam.who.user.to_string(),
        yard.lee.who.user.to_string(),
    ];
    let day = |n: usize| format!("2027-{:02}-{:02}", n / 28 % 12 + 1, n % 28 + 1);
    let one = |n: usize| {
        json!({
            "title": format!("{} {} {n}", word(n, 22), rare(n, 23)),
            "status": (STATUS[n % 3]),
            "priority": (PRIORITY[n / 3 % 4]),
            "due": day(mix(n, 24)),
            "who": if n.is_multiple_of(5) { json!([]) } else { json!([who[n % 3]]) },
            "boat": [boat(n)],
            "hours": n % 40,
            "rate": 20 + n % 60,
            "place": (PLACES[mix(n, 25) % 4]),
            "tags": (TAGS[n % 4..n % 4 + 2]),
            "paid": n.is_multiple_of(2),
            "customer": format!("{} {}", rare(n, 26), rare(n, 27)),
            "email": format!("{}@example.com", rare(n, 26)),
            "page": format!("https://example.com/{n}"),
            "phone": format!("+49 40 {:07}", mix(n, 28) % 10_000_000),
            "ordered": day(mix(n, 29)),
            "stars": n % 5 + 1,
            "notes": prose(n, 200, 12),
        })
    };
    for from in (0..count).step_by(ROWS) {
        let rows: Vec<_> = (from..count.min(from + ROWS)).map(one).collect();
        dana.act(&table, "add_many", json!({ "rows": rows }))
            .await?;
    }
    for new in [
        json!({ "name": "Tasks", "type": "relation", "to": table, "back": "boat" }),
        json!({ "name": "How many", "type": "rollup", "over": "Tasks", "how": "count" }),
    ] {
        field(dana, &boats, new).await?;
    }
    Ok(table)
}

/// Three people take turns, each with a device that sends what it has.
pub(super) async fn messages(yard: &Yard, count: usize) -> Result<String> {
    let channel = yard.dana.make(&yard.top, "a long talk", "channel").await?;
    for (turn, from) in (0..count).step_by(MESSAGES).enumerate() {
        let hand = yard.hands()[turn % 3];
        let one = |n: usize| {
            // One a minute, up to now.
            let at = yard.start - (count - n) as i64 * MINUTE;
            let fields = json!({
                "from": hand.who.user, "at": at, "n": n + 1, "line": n + 1,
                "text": prose(n, 300, 4 + mix(n, 30) % 24),
            });
            json!({ "put": { "kind": "message", "id": format!("large{n:08}"), "fields": fields } })
        };
        let changes: Vec<_> = (from..count.min(from + MESSAGES)).map(one).collect();
        let entry = hand.run("get", json!({ "ref": channel })).await?;
        let base = entry["inside"].as_i64().unwrap_or(0);
        let merge = json!({ "ref": channel, "base": base, "changes": changes });
        hand.run("merge", merge).await?;
    }
    Ok(channel)
}

/// Two years back and one ahead. One in fifty repeats, and one in twenty takes
/// whole days.
fn event(n: usize, count: usize, start: Time) -> Result<String> {
    let at = start - 730 * DAY + 1095 * DAY / count as i64 * n as i64;
    let at = at - at % (30 * MINUTE);
    let write = |at: Time, how: &str| Ok::<_, Error>(moment(at)?.strftime(how).to_string());
    let (from, to) = if n % 20 == 7 {
        let day = |at| write(at, "%Y%m%d");
        let days = 1 + mix(n, 31) as i64 % 3;
        (
            format!(";VALUE=DATE:{}", day(at)?),
            format!(";VALUE=DATE:{}", day(at + days * DAY)?),
        )
    } else {
        let time = |at| write(at, "%Y%m%dT%H%M%SZ");
        let long = (1 + mix(n, 31) as i64 % 4) * 30 * MINUTE;
        (format!(":{}", time(at)?), format!(":{}", time(at + long)?))
    };
    let repeats = match n % 50 {
        3 if n % 500 == 3 => "RRULE:FREQ=WEEKLY\r\n",
        3 => "RRULE:FREQ=WEEKLY;COUNT=20\r\n",
        _ => "",
    };
    Ok(format!(
        "BEGIN:VEVENT\r\nUID:large{n}@tidewater.example\r\nDTSTAMP:20260101T000000Z\r\n\
         DTSTART{from}\r\nDTEND{to}\r\n{repeats}SUMMARY:{} {}\r\nLOCATION:{}\r\n\
         DESCRIPTION:{}\r\nEND:VEVENT\r\n",
        word(n, 32),
        rare(n, 33),
        word(n, 34),
        prose(n, 400, 11),
    ))
}

pub(super) async fn events(yard: &Yard, count: usize) -> Result<String> {
    let dana = &yard.dana;
    let calendar = dana.make(&yard.top, "many events", "calendar").await?;
    for from in (0..count).step_by(EVENTS) {
        let mut file =
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Tidewater//Large//EN\r\n".to_owned();
        for n in from..count.min(from + EVENTS) {
            file += &event(n, count, yard.start)?;
        }
        file += "END:VCALENDAR\r\n";
        let file = dana.upload(file.into_bytes()).await?;
        dana.act(&calendar, "receive", json!({ "file": file }))
            .await?;
    }
    Ok(calendar)
}

/// A letter. Three make a conversation, and it is seldom the same who writes.
fn letter(n: usize, count: usize, start: Time) -> Result<String> {
    let at = moment(start - (count - n) as i64 * 8 * MINUTE)?;
    let sent = rfc2822::to_string(&at.to_zoned_datetime(TimeZone::UTC)).map_err(wrong)?;
    let (first, turn) = (n - n % 3, n % 3);
    let who = mix(first, 40) % 3_000 + turn;
    let mut head = format!(
        "Message-ID: <large{n}@mail.example>\r\nDate: {sent}\r\n\
         From: {} {} <person{who}@example.com>\r\nTo: Office <office@tidewater.example>\r\n\
         Subject: {}{} {}\r\n",
        rare(who, 41),
        rare(who, 42),
        if turn > 0 { "Re: " } else { "" },
        word(first, 43),
        rare(first, 44),
    );
    if turn > 0 {
        let before = n - 1;
        head += &format!(
            "In-Reply-To: <large{before}@mail.example>\r\nReferences: <large{first}@mail.example> <large{before}@mail.example>\r\n"
        );
    }
    let words = 30 + mix(n, 45) % 200;
    let text = prose(n, 500, words).replace('\n', "\r\n");
    Ok(format!(
        "{head}MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{text}\r\n"
    ))
}

/// One after the other, because a conversation is put together from what is there
/// already.
pub(super) async fn mail(yard: &Yard, count: usize) -> Result<String> {
    let dana = &yard.dana;
    let inbox = dana.make(&yard.top, "much mail", "inbox").await?;
    let began = std::time::Instant::now();
    for n in 0..count {
        yard.clock
            .set(yard.start - (count - n) as i64 * 8 * MINUTE + MINUTE);
        let text = letter(n, count, yard.start)?;
        dana.act(&inbox, "bring_in", json!({ "text": text }))
            .await?;
        if n % 20_000 == 19_999 {
            println!("{n} letters after {:.0} s", began.elapsed().as_secs_f32());
        }
    }
    Ok(inbox)
}

/// Writes a history into an empty repository, and gives what `git push` would
/// send of it. Every commit changes one file, and every tenth is a merge.
fn history(folder: &Path, count: usize, start: Time) -> Result<Vec<u8>> {
    let git = || {
        let mut git = Command::new("git");
        git.current_dir(folder)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
        git
    };
    let ran = |done: std::io::Result<std::process::ExitStatus>| match done {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(wrong(format!("git ended with {status}"))),
        Err(e) => Err(wrong(format!("git: {e}"))),
    };
    ran(git().args(["init", "--quiet", "--bare", "."]).status())?;
    let import = git()
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn();
    let mut import = import.map_err(|e| wrong(format!("git: {e}")))?;
    let to = import
        .stdin
        .take()
        .ok_or_else(|| wrong("git does not listen"))?;
    let mut to = std::io::BufWriter::new(to);
    let files = SOURCES.min(count);
    for n in 1..=count {
        let who = mix(n, 50) % 50;
        let message = format!(
            "{} {} {n}\n\n{}\n",
            word(n, 51),
            rare(n, 52),
            prose(n, 600, 9)
        );
        let at = start / 1000 - (count - n) as i64 * 900;
        let mut out = format!(
            "commit refs/heads/main\nmark :{n}\ncommitter Person {who} <p{who}@example.com> {at} +0000\n\
             data {}\n{message}",
            message.len()
        );
        if n > 1 {
            out += &format!("from :{}\n", n - 1);
        }
        if n.is_multiple_of(10) {
            out += &format!(
                "merge :{}\n",
                n - 1 - mix(n, 53) % n.min(9).saturating_sub(1).max(1)
            );
        }
        let changed = match n {
            1 => 0..files,
            _ => {
                let one = mix(n, 54) % files;
                one..one + 1
            }
        };
        for file in changed {
            let line = |l: usize| match l == n % 40 {
                true => format!("line {l} of {file} in {n} {}\n", rare(n, 55)),
                false => format!("line {l} of {file}\n"),
            };
            let text: String = (0..40).map(line).collect();
            out += &format!(
                "M 100644 inline dir{}/sub{}/file{file}.rs\ndata {}\n{text}\n",
                file % 40,
                file % 7,
                text.len()
            );
        }
        to.write_all(out.as_bytes()).map_err(wrong)?;
    }
    to.flush().map_err(wrong)?;
    drop(to);
    ran(import.wait())?;
    let said = |args: &[&str]| {
        let out = git().args(args).stdin(Stdio::null()).output();
        let out = out.map_err(|e| wrong(format!("git: {e}")))?;
        ran(Ok(out.status)).map(|()| out.stdout)
    };
    let newest = String::from_utf8(said(&["rev-parse", "refs/heads/main"])?).map_err(wrong)?;
    // One line that makes the branch, an end, and everything there is.
    let line = format!(
        "{} {} refs/heads/main\0 report-status",
        "0".repeat(40),
        newest.trim()
    );
    let mut push = format!("{:04x}{line}0000", line.len() + 4).into_bytes();
    push.extend(said(&["pack-objects", "--all", "--stdout", "--quiet"])?);
    Ok(push)
}

/// An empty repository, and then one push with all of it, as somebody does who
/// moves here.
pub(super) async fn commits(yard: &Yard, count: usize) -> Result<String> {
    let start = yard.start;
    let push = tokio::task::spawn_blocking(move || {
        let folder = tempfile::tempdir().map_err(wrong)?;
        history(folder.path(), count, start)
    });
    let push = push.await.map_err(wrong)??;
    let dana = &yard.dana;
    let code = dana.make(&yard.top, "much code", "repository").await?;
    let ask = Ask {
        method: "POST".into(),
        path: "git-receive-pack".into(),
        query: String::new(),
        headers: vec![],
        body: Body::of(push),
    };
    let answer = dana.tree.answer(&dana.who, &code.parse()?, ask).await?;
    let (mut from, mut said) = (answer.body.from, Vec::new());
    from.read_to_end(&mut said).await.map_err(wrong)?;
    let said = String::from_utf8_lossy(&said);
    if !said.contains("ok refs/heads/main") {
        return Err(wrong(format!("the push did not work: {said}")));
    }
    Ok(code)
}
