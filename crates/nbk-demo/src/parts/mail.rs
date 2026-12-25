//! Inboxes. The letters are in `content/mail` and start out on the mail server
//! of the demo. Everything here happens to them once they have arrived.

use super::content;
use super::domain::DOMAIN;
use crate::letter::{self, Letter, address};
use crate::make::paper::Paper;
use crate::make::pdf;
use crate::script::Script;
use crate::when::When;
use nbk_core::Level::{Admin, Write};
use nbk_driver::{Arrival, Value, json};

/// What is in the inboxes before anybody writes in the demo.
pub const LETTERS: [&str; 4] = [
    content!("mail/support.txt"),
    content!("mail/dana.txt"),
    content!("mail/sam.txt"),
    content!("mail/lee.txt"),
];

/// What came to the address of the new boat, straight to this server.
pub const HELLO: &str = content!("mail/hello.txt");
/// That inbox, for everybody who works on the launch.
const BOAT: &str = "/launch/hello";
const BOAT_ADDRESS: &str = "hello@plover.example";

/// The page of the one newsletter, by the name it has in a letter.
pub const PAGES: [(&str, &str); 1] = [("news.html", content!("mail/news.html"))];

const SUPPORT: &str = "/support";

/// Whose inbox is where: who has it, its address, and the name on it.
const INBOXES: [(&str, &str, &str, &str); 4] = [
    ("dana", SUPPORT, "support", "Tidewater"),
    ("dana", "/avatars/dana/mail", "dana", "Dana"),
    ("sam", "/avatars/sam/mail", "sam", "Sam"),
    ("lee", "/avatars/lee/mail", "lee", "Lee"),
];

/// The files that came with a letter.
pub fn enclosed(letter: &Letter, when: &When) -> Vec<(String, Vec<u8>)> {
    let paper = |text: &str| pdf::pdf(&Paper::read(&letter.from, &when.fill(text)));
    // Kell about the oarlocks: the invoice, and a reminder.
    if address(&letter.from) == "hello@kell.example" && letter.is("new") {
        let invoice = paper(
            "# Invoice 131\n\nFrom Kell and Daughters, to Tidewater. {{date -48}} {{year -48}}.\n\n\
             | What | How many | Each | Together |\n|--|--|--|--|\n\
             | Oarlocks, bronze, pair | 12 | 61.00 | 732.00 |\n\
             | Screws, bronze, 4 x 25 | 1,400 | 0.09 | 126.00 |\n| Together | | | 858.00 |",
        );
        let account = paper(
            "# Our new account\n\nWe changed banks in the summer. Please use the new account for \
             everything from now on. The old one is open until the end of {{year 0}}, so nothing \
             is lost.\n\nIf you are not sure whether this letter is from us, ring us. You have \
             the number.",
        );
        return vec![
            ("invoice 131.pdf".into(), invoice),
            ("our new account.pdf".into(), account),
        ];
    }
    // The insurer wants to see the jetty, and sends it as an invitation too.
    if address(&letter.from) == "anna@harbor-mutual.example" && !letter.is("new") {
        let day = when.work(5).strftime("%Y%m%d");
        let sent = when.work(-9).strftime("%Y%m%d");
        let invitation = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Harbor Mutual//EN\r\nMETHOD:REQUEST\r\n\
             BEGIN:VEVENT\r\nUID:jetty-{sent}@harbor-mutual.example\r\nDTSTAMP:{sent}T142200Z\r\n\
             DTSTART;TZID={zone}:{day}T110000\r\nDTEND;TZID={zone}:{day}T120000\r\n\
             SUMMARY:A look at the jetty\r\nLOCATION:Tidewater\\, the old slip\r\n\
             ORGANIZER;CN=Anna Roos:mailto:anna@harbor-mutual.example\r\n\
             ATTENDEE;CN=Dana;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:dana@tidewater.example\r\n\
             END:VEVENT\r\nEND:VCALENDAR\r\n",
            zone = when.zone()
        );
        return vec![("invite.ics".into(), invitation.into_bytes())];
    }
    vec![]
}

/// The day somebody connected each inbox. The letters come later, when the
/// program has time for it.
pub fn write(s: &mut Script, (imap, smtp): (u16, u16)) {
    let host = "127.0.0.1";
    let servers = json!([format!("{host}:{imap}"), format!("{host}:{smtp}")]);
    // A server that is not on the internet has to be allowed by an Admin.
    let allow = json!({ "servers": servers });
    s.run(s.at(-57, 9, 0), "dana", "allow_servers", allow);
    for (n, (who, path, name, called)) in INBOXES.into_iter().enumerate() {
        let at = s.at(-57, 9, 10 + n as i8 * 5);
        s.make(at, who, path, "inbox", json!({}));
        let connect = json!({
            "address": format!("{name}@tidewater.example"), "password": crate::MAIL_PASSWORD,
            "name": called,
            "imap_host": host, "imap_port": imap, "imap_tls": "never",
            "smtp_host": host, "smtp_port": smtp, "smtp_tls": "never",
        });
        let connect = json!({ "ref": path, "action": "connect", "input": connect });
        s.run(at + 60_000, who, "call", connect);
    }
    if s.has("domain") {
        boat(s, host, smtp);
    }
    // One address, and several who look after it.
    s.share(s.at(-57, 9, 40), "dana", SUPPORT, "jo", Admin);
    s.share(s.at(-20, 9, 57), "jo", SUPPORT, "claude", Write);
    super::automation::letters(s);
}

/// The boat has an address on its own domain. Nothing may leave this computer, so
/// what is written there goes out through the mail server of the demo.
fn boat(s: &mut Script, host: &str, smtp: u16) {
    let at = s.at(-10, 16, 0);
    s.make(at, "mika", BOAT, "inbox", json!({}));
    let mut call = |minutes: i64, node: &str, action: &str, input: Value| {
        let call = json!({ "ref": node, "action": action, "input": input });
        s.run(at + minutes * 60_000, "mika", "call", call);
    };
    let to = json!({ "name": "hello", "to": BOAT });
    call(5, DOMAIN, "add_address", to);
    let through = json!({
        "relay_host": host, "relay_port": smtp, "relay_tls": "never",
        "relay_user": "support@tidewater.example", "relay_password": crate::MAIL_PASSWORD,
    });
    call(10, DOMAIN, "mail_settings", through);
    call(12, BOAT, "check_now", json!({}));
    for letter in letter::read(s.when(), HELLO) {
        let arrival = Arrival {
            from: address(&letter.from).to_owned(),
            to: BOAT_ADDRESS.into(),
            doubt: letter
                .is("doubt")
                .then(|| "It is not from harbor-bank.example, whatever it says".into()),
            ..Arrival::default()
        };
        s.arrive(letter.at, arrival, letter.raw(|_| String::new()));
    }
}

/// Every inbox, with whoever can say how it is doing.
pub fn inboxes() -> impl Iterator<Item = (&'static str, &'static str)> {
    INBOXES.iter().map(|(who, path, ..)| (*who, *path))
}

/// What people did with the mail, once it is here.
pub fn sort(s: &mut Script) {
    let now = s.ago(0);
    let act = |s: &mut Script, who: &str, at: &str, action: &str, on: Value, input: Value| {
        let call = json!({ "ref": at, "action": action, "on": on, "input": input });
        s.run(now, who, "call", call);
    };
    // Finds a conversation or a message by its subject, for the steps below.
    let find = |s: &mut Script, who: &str, at: &str, kind: &str, subject: &str, name: &str| {
        let only = json!([{ "field": "subject", "is": "equal", "value": subject }]);
        let query = json!({ "kind": kind, "only": only, "limit": 1 });
        s.run(now, who, "query", json!({ "ref": at, "query": query }))
            .keep(name, "/items/0/id");
    };
    let got = |name: &str| json!(format!("{{{{got {name}}}}}"));

    let signature = json!({ "signature": "Jo, Tidewater\nThe boathouse at the old slip" });
    act(s, "jo", SUPPORT, "choose", Value::Null, signature);
    let label = json!({ "name": "Kit", "label": true });
    act(s, "jo", SUPPORT, "add_folder", Value::Null, label);
    s.keep("label kit", "/reply/id");
    let school = "A class of 24 and one boat";
    find(s, "jo", SUPPORT, "thread", school, "school");
    act(
        s,
        "jo",
        SUPPORT,
        "assign",
        got("school"),
        json!({ "who": "{{user lee}}" }),
    );
    act(
        s,
        "jo",
        SUPPORT,
        "label",
        got("school"),
        json!({ "add": ["{{got label kit}}"] }),
    );
    find(s, "jo", SUPPORT, "message", school, "school letter");
    // A note between colleagues, which can never end up in a mail.
    let note = json!({
        "ref": format!("{{{{ref {SUPPORT}}}}}#message/{{{{got school letter}}}}"),
        "text": "[@Lee]({{ref /avatars/lee}}) could they have hull 5 to look at? We cannot sell it anyway.",
    });
    s.run(now, "jo", "comment", note);
    let kit = "Building the kit in a living room";
    find(s, "jo", SUPPORT, "thread", kit, "kit");
    act(
        s,
        "jo",
        SUPPORT,
        "label",
        got("kit"),
        json!({ "add": ["{{got label kit}}"] }),
    );
    find(s, "jo", SUPPORT, "thread", "Mud", "mud");
    act(
        s,
        "jo",
        SUPPORT,
        "assign",
        got("mud"),
        json!({ "who": "{{user jo}}" }),
    );
    // Claude has answered, and it waits. So somebody can still say no.
    let mud = json!({
        "to": ["Ola Brandt <ola@brandt.example>"], "subject": "Re: Mud",
        "text": "Hello Ola,\n\nthere will be water. At 14:00 it is about two hours after high \
                 tide, and we stay where it is deep. Bring boots all the same, the slip is \
                 wet.\n\nClaude, an AI that works for Tidewater",
        "at": now + 5 * 3_600_000,
    });
    act(s, "claude", SUPPORT, "send", Value::Null, mud);

    let dana = "/avatars/dana/mail";
    let folder = json!({ "name": "Bank" });
    act(s, "dana", dana, "add_folder", Value::Null, folder);
    s.keep("folder bank", "/reply/id");
    let rule = json!({
        "name": "The bank", "if_from": "harbor-bank.example", "folder": "{{got folder bank}}",
    });
    act(s, "dana", dana, "save_rule", Value::Null, rule);
    find(s, "dana", dana, "thread", "Your appointment", "bank");
    let tomorrow = s.at(1, 9, 0);
    act(
        s,
        "dana",
        dana,
        "snooze",
        got("bank"),
        json!({ "until": tomorrow }),
    );
}
