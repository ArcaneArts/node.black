//! What an inbox is, as plain data.

use nbk_driver::*;
use std::collections::BTreeMap;

fn text(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Text)
}
fn time(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Time)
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
fn texts(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Many(Box::new(Holds::Text)))
}
fn one_of(id: &str, name: &str, all: &[&str]) -> FieldDef {
    let all = all.iter().map(|a| (*a).to_owned()).collect();
    FieldDef::new(id, name, Holds::OneOf(all))
}

/// What a folder is for.
pub(crate) const ROLES: &[&str] = &[
    "inbox", "archive", "sent", "drafts", "spam", "trash", "other",
];

const TLS: &[&str] = &["always", "later", "never"];

/// The addresses and the text of something being written.
fn letter() -> Vec<FieldDef> {
    vec![
        text("from", "From"),
        texts("to", "To"),
        texts("cc", "Copy"),
        texts("bcc", "Hidden copy"),
        text("subject", "Subject"),
        text("text", "Text, in Markdown"),
        yes("plain", "Plain text only"),
        FieldDef::new("files", "Files", Holds::Many(Box::new(Holds::Blob))),
        texts("names", "File names"),
    ]
}

/// What it answers.
fn answers() -> Vec<FieldDef> {
    vec![
        text("answers", "Answers this message"),
        one_of("how", "How", &["reply", "all", "forward"]),
        yes("quote", "Include the original"),
    ]
}

fn records() -> Vec<RecordDef> {
    let servers = ["imap", "smtp"].iter().flat_map(|s| {
        let name = s.to_uppercase();
        vec![
            text(&format!("{s}_host"), &format!("{name} server")),
            number(&format!("{s}_port"), &format!("{name} port")),
            one_of(&format!("{s}_tls"), &format!("{name} protection"), TLS),
        ]
    });
    let account = [
        vec![
            text("address", "Address").required(),
            text("name", "Name"),
            text("user", "Signs in as").required(),
        ],
        servers.collect(),
        vec![
            one_of(
                "state",
                "State",
                &["new", "fetching", "fine", "stuck", "refused", "away"],
            )
            .required(),
            text("problem", "Problem"),
            time("since", "Since"),
            number("total", "Messages on the server"),
            number("here", "Messages here"),
            yes("gmail", "Labels in place of folders"),
        ],
    ]
    .concat();
    let draft = [
        letter(),
        answers(),
        vec![time("changed", "Changed").indexed()],
    ]
    .concat();
    let outgoing = [
        letter(),
        answers(),
        vec![
            one_of(
                "state",
                "State",
                &["waiting", "sending", "sent", "unknown", "failed", "stopped"],
            )
            .required()
            .indexed(),
            time("at", "Goes out").required(),
            FieldDef::new("who", "Written by", Holds::User),
            text("through", "Through"),
            yes("ai", "Written by an AI"),
            text("rule", "Because of a rule"),
            text("problem", "Problem"),
            number("tries", "Tries"),
            text("mid", "Message ID"),
            text("thread", "Conversation"),
            FieldDef::new("raw", "The message", Holds::Blob).required(),
            // From an address of our own, where each of them gets it by itself: who
            // has not got it yet, who did not take it and why, whom somebody is
            // talking to right now, whether anybody has it, and since when.
            texts("left", "Still to get it"),
            any("refused", "Did not get it"),
            texts("trying", "Being told"),
            yes("some", "Reached somebody"),
            time("since", "First tried"),
            yes("late", "Takes long"),
        ],
    ]
    .concat();
    vec![
        RecordDef::new("account", account),
        RecordDef::new(
            "identity",
            vec![
                text("address", "Address").required(),
                text("name", "Name"),
                text("signature", "Signature, in Markdown"),
                yes("first", "Used unless you choose"),
                yes("own", "Of a domain that is kept here"),
            ],
        ),
        RecordDef::new(
            "folder",
            vec![
                text("name", "Name").required(),
                one_of("role", "Role", ROLES).required(),
                yes("label", "Is a label"),
                text("path", "Name on the server"),
            ],
        ),
        RecordDef::new(
            "message",
            vec![
                text("thread", "Conversation").required().indexed(),
                time("at", "Arrived").required().indexed(),
                time("sent", "Written"),
                text("from", "From"),
                text("name", "Name of the sender"),
                texts("to", "To"),
                texts("cc", "Copy"),
                texts("bcc", "Hidden copy"),
                texts("reply_to", "Answers go to"),
                text("subject", "Subject"),
                text("start", "How it starts"),
                texts("folders", "Folders"),
                texts("labels", "Labels"),
                yes("unread", "Unread").indexed(),
                yes("starred", "Starred").indexed(),
                yes("answered", "Answered"),
                yes("forwarded", "Forwarded"),
                yes("bulk", "Sent to many"),
                yes("mine", "Sent from here"),
                any("files", "Files"),
                yes("invites", "Has an invitation"),
                number("bytes", "Size"),
                text("mid", "Message ID"),
                texts("refs", "Conversation so far"),
                FieldDef::new("raw", "The message", Holds::Blob),
                // Not here yet, and how recent it is.
                time("wanted", "Still to be fetched").indexed(),
                yes("too_big", "Too large to keep here"),
                // What the server last said: its places there, with flags.
                any("there", "On the server"),
                yes("upload", "Not on the server yet"),
                // Not received here, but taken from a file. See `brought` below.
                text("brought", "Brought in"),
                // For one that came in at our own door.
                text("came_to", "Came to"),
                text("doubt", "Why it is among the spam"),
                text("taught", "What was learned from it"),
            ],
        )
        .file("eml"),
        // Somebody said whether a message is junk, which was not learned yet. It has
        // the ID of the message.
        RecordDef::new("lesson", vec![yes("junk", "Is junk")]),
        RecordDef::new(
            "thread",
            vec![
                text("subject", "Subject"),
                time("at", "Last message").required().indexed(),
                texts("who", "People"),
                text("start", "How it starts"),
                number("count", "Messages"),
                number("unread", "Unread").indexed(),
                time("starred", "Starred").indexed(),
                number("files", "Files"),
                texts("folders", "Folders"),
                texts("labels", "Labels"),
                yes("bulk", "Sent to many"),
                yes("invites", "Has an invitation"),
                yes("answered", "Answered"),
                // When it belongs in the inbox, and where in it.
                time("inbox", "In the inbox").indexed(),
                time("waiting", "Waiting for an answer since"),
                time("snoozed", "Comes back").indexed(),
                FieldDef::new("snoozed_by", "Put off by", Holds::User),
                time("back", "Came back"),
                FieldDef::new("assigned", "Handled by", Holds::User).indexed(),
                yes("muted", "Muted"),
            ],
        ),
        RecordDef::new("draft", draft).personal(),
        RecordDef::new("outgoing", outgoing),
        // Who took messages from a file, and what they said it was.
        RecordDef::new(
            "brought",
            vec![
                text("source", "From").required(),
                FieldDef::new("who", "Brought in by", Holds::User),
                time("at", "Since").required(),
                number("count", "Messages"),
            ],
        ),
        RecordDef::new(
            "rule",
            [
                vec![
                    text("name", "Name"),
                    yes("off", "Switched off"),
                    number("order", "Order"),
                    yes("ai", "Made by an AI"),
                ],
                rule_fields(),
            ]
            .concat(),
        ),
        RecordDef::new(
            "person",
            vec![
                text("email", "Address").required(),
                text("name", "Name"),
                number("written", "Times written to").indexed(),
                time("last", "Last written to"),
                yes("pictures", "Always show pictures"),
                yes("blocked", "Goes to spam"),
            ],
        ),
        // Which message has which number in a folder on the server.
        RecordDef::new(
            "page",
            vec![
                text("of", "Folder").required().indexed(),
                any("uids", "Numbers"),
            ],
        ),
        // Which conversation a message ID belongs to, where that does not follow
        // from the ID itself.
        RecordDef::new("link", vec![text("thread", "Conversation").required()]),
        RecordDef::new(
            "choices",
            vec![
                text("name", "Your name on what you send"),
                text("signature", "Your signature, in Markdown"),
                text("from", "Address you send from"),
                number("undo", "Seconds to undo sending"),
                one_of("tell", "Tell me about", &["all", "people", "mine", "none"]),
                one_of("left", "Swipe left", SWIPES),
                one_of("right", "Swipe right", SWIPES),
                any("view", "How it looks"),
            ],
        )
        .personal(),
    ]
}

const SWIPES: &[&str] = &["archive", "trash", "read", "star", "snooze", "none"];

/// When a rule applies, and what it does then.
fn rule_fields() -> Vec<FieldDef> {
    vec![
        text("if_from", "From has"),
        text("if_to", "To has"),
        text("if_subject", "Subject has"),
        text("if_words", "Has the words"),
        yes("if_files", "Has files"),
        text("folder", "Move to"),
        texts("labels", "Label"),
        yes("archive", "Archive"),
        yes("star", "Star"),
        yes("read", "Mark as read"),
        yes("trash", "Move to trash"),
        FieldDef::new("assign", "Give to", Holds::User),
        text("forward", "Forward to"),
    ]
}

/// For actions on a conversation: others to do the same with, or one message in
/// it.
fn more() -> Vec<FieldDef> {
    vec![
        texts("also", "The same with these conversations"),
        text("only", "Only this message in it"),
    ]
}

fn on_thread(id: &str, name: &str, input: Vec<FieldDef>) -> ActionDef {
    let input = [input, more()].concat();
    ActionDef::new(id, name).on("thread").input(input)
}

fn actions() -> Vec<ActionDef> {
    let secret = |id: &str, name: &str| FieldDef::new(id, name, Holds::Secret);
    vec![
        // The account.
        ActionDef::new("connect", "Connect an address")
            .needs(Level::Admin)
            .input(vec![
                text("address", "Address").required(),
                secret("password", "Password").required(),
                text("name", "Your name"),
                text("user", "User name, if it is not the address"),
                text("imap_host", "IMAP server"),
                number("imap_port", "IMAP port"),
                one_of("imap_tls", "IMAP protection", TLS),
                text("smtp_host", "SMTP server"),
                number("smtp_port", "SMTP port"),
                one_of("smtp_tls", "SMTP protection", TLS),
            ])
            .outside(),
        ActionDef::new("disconnect", "Disconnect").needs(Level::Admin),
        ActionDef::new("check_now", "Check for mail").now(),
        ActionDef::new("save_identity", "Save a sender address")
            .needs(Level::Admin)
            .input(vec![
                text("id", "Which one"),
                text("address", "Address").required(),
                text("name", "Name"),
                text("signature", "Signature, in Markdown"),
                yes("first", "Used unless you choose"),
            ]),
        ActionDef::new("remove_identity", "Remove this address")
            .on("identity")
            .needs(Level::Admin),
        // Conversations.
        on_thread("archive", "Archive", vec![]),
        on_thread("to_inbox", "Move to inbox", vec![]),
        on_thread("trash", "Move to trash", vec![]),
        on_thread("spam", "This is spam", vec![]),
        on_thread("move", "Move", vec![text("folder", "Folder").required()]),
        on_thread(
            "label",
            "Label",
            vec![texts("add", "Add"), texts("remove", "Take away")],
        ),
        on_thread("read", "Mark as read", vec![]),
        on_thread("unread", "Mark as unread", vec![]),
        on_thread("star", "Star", vec![]),
        on_thread("unstar", "Remove star", vec![]),
        on_thread("snooze", "Snooze", vec![time("until", "Until").required()]),
        on_thread("bring_back", "Bring back now", vec![]),
        on_thread(
            "assign",
            "Assign",
            vec![FieldDef::new("who", "Who, or nobody", Holds::User)],
        ),
        on_thread("mute", "Mute", vec![]),
        on_thread("unmute", "Stop muting", vec![]),
        on_thread("delete", "Delete for good", vec![]).outside(),
        // Folders.
        ActionDef::new("add_folder", "Add folder").input(vec![
            text("name", "Name").required(),
            yes("label", "As a label"),
        ]),
        ActionDef::new("rename_folder", "Rename")
            .on("folder")
            .input(vec![text("name", "Name").required()]),
        ActionDef::new("remove_folder", "Remove folder").on("folder"),
        // A mailbox can be a piece of a larger one, with whole messages in it. It
        // answers with how many were `added`, `known` and `left_out`.
        ActionDef::new("bring_in", "Add messages from a file").input(vec![
            FieldDef::new("file", "A message, or a mailbox", Holds::Blob),
            text("text", "The message, if it is short"),
            text("folder", "Folder"),
            text("source", "Where a mailbox is from, such as Google"),
        ]),
        // Writing.
        ActionDef::new("save_draft", "Save draft")
            .needs(Level::Read)
            .input([vec![text("id", "Which draft")], letter(), answers()].concat()),
        ActionDef::new("answer", "Answer")
            .on("message")
            .needs(Level::Read)
            .input(vec![
                one_of("how", "How", &["reply", "all", "forward"]).required(),
                text("text", "Text, in Markdown"),
            ]),
        ActionDef::new("drop_draft", "Throw away")
            .on("draft")
            .needs(Level::Read),
        ActionDef::new("send_draft", "Send")
            .on("draft")
            // Written on a train, it goes out when there is a connection again.
            .input(vec![time("at", "Later, at")]),
        ActionDef::new("send", "Write and send")
            .input(
                [
                    letter(),
                    answers(),
                    vec![
                        FieldDef::new("invite", "Invitation", Holds::Blob),
                        time("at", "Later, at"),
                    ],
                ]
                .concat(),
            )
            .now(),
        ActionDef::new("stop", "Do not send").on("outgoing").now(),
        ActionDef::new("edit", "Change and send again")
            .on("outgoing")
            .now(),
        ActionDef::new("retry", "Send again").on("outgoing").now(),
        ActionDef::new("it_arrived", "It did go out")
            .on("outgoing")
            .now(),
        // Special mail.
        ActionDef::new("reply_invite", "Answer the invitation")
            .on("message")
            .input(vec![
                one_of("answer", "Answer", &["yes", "maybe", "no"]).required(),
                text("text", "A few words"),
            ])
            .now(),
        ActionDef::new("unsubscribe", "Unsubscribe")
            .on("message")
            .outside(),
        ActionDef::new("sender", "What to do with a sender").input(vec![
            text("email", "Address").required(),
            yes("pictures", "Always show pictures"),
            yes("blocked", "Goes to spam"),
        ]),
        // Rules.
        ActionDef::new("save_rule", "Save rule").input(
            [
                vec![
                    text("id", "Which one"),
                    text("name", "Name"),
                    yes("off", "Switched off"),
                    number("order", "Order"),
                ],
                rule_fields(),
            ]
            .concat(),
        ),
        ActionDef::new("remove_rule", "Remove rule").on("rule"),
        ActionDef::new("apply_rule", "Apply to the inbox now").on("rule"),
        // For one person.
        ActionDef::new("choose", "Choose")
            .needs(Level::Read)
            .input(vec![
                text("name", "Your name on what you send"),
                text("signature", "Your signature, in Markdown"),
                text("from", "Address you send from"),
                number("undo", "Seconds to undo sending"),
                one_of("tell", "Tell me about", &["all", "people", "mine", "none"]),
                one_of("left", "Swipe left", SWIPES),
                one_of("right", "Swipe right", SWIPES),
                any("view", "How it looks"),
            ]),
        ActionDef::new("find", "Find")
            .needs(Level::Read)
            .input(vec![
                text("text", "Words, or from:dana has:file after:2026-01-01").required(),
                number("limit", "How many"),
            ])
            .now(),
    ]
}

/// Lines for one conversation and for several.
fn lines() -> Vec<ActivityDef> {
    let both = [
        ("archived", "archived"),
        ("inboxed", "moved to the inbox:"),
        ("trashed", "moved to the trash:"),
        ("spammed", "marked as spam:"),
        ("read", "marked as read:"),
        ("unread", "marked as unread:"),
        ("starred", "starred"),
        ("unstarred", "removed the star from"),
        ("labelled", "changed the labels of"),
        ("returned", "brought back"),
        ("muted", "muted"),
        ("unmuted", "stopped muting"),
        ("deleted", "deleted for good:"),
    ];
    let mut out: Vec<_> = both
        .iter()
        .flat_map(|(id, text)| {
            [
                ActivityDef::new(id, &format!("{text} {{subject}}")),
                ActivityDef::new(
                    &format!("{id}_many"),
                    &format!("{text} {{count}} conversations"),
                ),
            ]
        })
        .collect();
    out.extend([
        ActivityDef::new("connected", "connected {address}"),
        ActivityDef::new("disconnected", "disconnected {address}"),
        ActivityDef::new("identity", "changed the sender address {address}"),
        ActivityDef::new("no_identity", "removed the sender address {address}"),
        ActivityDef::new("moved", "moved {subject} to {folder}"),
        ActivityDef::new("moved_many", "moved {count} conversations to {folder}"),
        ActivityDef::new("snoozed", "put off {subject} until {until}"),
        ActivityDef::new(
            "snoozed_many",
            "put off {count} conversations until {until}",
        ),
        ActivityDef::new("assigned", "gave {subject} to {assigned}"),
        ActivityDef::new("assigned_many", "gave {count} conversations to {assigned}"),
        ActivityDef::new("unassigned", "gave {subject} to nobody"),
        ActivityDef::new("unassigned_many", "gave {count} conversations to nobody"),
        ActivityDef::new("folder_added", "added the folder {name}"),
        ActivityDef::new("folder_renamed", "renamed a folder to {name}"),
        ActivityDef::new("folder_removed", "removed the folder {name}"),
        ActivityDef::new("brought_in", "added {subject}"),
        ActivityDef::new(
            "brought_in_many",
            "brought in {count} messages from {source}",
        ),
        ActivityDef::new("sending", "is sending {subject}"),
        ActivityDef::new("later", "will send {subject} at {at}"),
        ActivityDef::new("stopped", "stopped {subject} from going out"),
        ActivityDef::new("edited", "took back {subject} to change it"),
        ActivityDef::new("retried", "is sending {subject} again"),
        ActivityDef::new("arrived", "said that {subject} did go out"),
        ActivityDef::new("answered_yes", "accepted {subject}"),
        ActivityDef::new("answered_maybe", "said maybe to {subject}"),
        ActivityDef::new("answered_no", "declined {subject}"),
        ActivityDef::new("unsubscribed", "unsubscribed from {name}"),
        ActivityDef::new("sender", "changed what happens with mail from {email}"),
        ActivityDef::new("rule", "changed the rule {name}"),
        ActivityDef::new("no_rule", "removed the rule {name}"),
        ActivityDef::new("ruled", "applied the rule {name} to {count} messages"),
    ]);
    out
}

pub(crate) fn manifest() -> Manifest {
    let runner = |id: &str, when| RunnerDef::new(id, when);
    let message: BTreeMap<_, _> = [
        ("text", "start"),
        ("from", "from"),
        ("at", "at"),
        ("title", "subject"),
    ]
    .map(|(a, b)| (a.into(), b.into()))
    .into();
    let person = ["name", "email"].map(|f| (f.into(), f.into())).into();
    Manifest {
        id: "mail".into(),
        version: "0.1.0".into(),
        contract: CONTRACT,
        kinds: vec![Kind {
            backing: Backing::Reference,
            records: records(),
            actions: actions(),
            activity: lines(),
            runners: vec![
                // Brings both sides in line, and fetches what is older.
                runner("sync", When::Every(300)),
                // Waits for news from the server.
                runner("listen", When::Always),
                // Notices what an undo or a device changed.
                runner("notice", When::Changed),
                runner("send", When::Every(60)),
                runner("return", When::Asked),
                // For addresses of our own: takes in what came, learns what is junk,
                // and looks which ones there are.
                runner("arrive", When::Arrives),
                runner("learn", When::Asked),
                runner("own", When::Every(60)),
            ],
            provides: vec![
                Provides {
                    shape: "messages".into(),
                    record: "message".into(),
                    fields: message,
                },
                Provides {
                    shape: "people".into(),
                    record: "person".into(),
                    fields: person,
                },
            ],
            notices: vec![
                NoticeDef::new("new", "{name}: {subject}"),
                NoticeDef::new("given", "{subject} is yours to answer"),
                NoticeDef::new("back", "{subject} is back"),
                NoticeDef::new(
                    "ai",
                    "{by} sends {subject} to {to} in a minute, unless you stop it",
                ),
                NoticeDef::new(
                    "ai_later",
                    "{by} sends {subject} to {to} later, unless you stop it",
                ),
                NoticeDef::new(
                    "held",
                    "{by} wrote {subject} to {to}. It waits until somebody sends it",
                ),
                NoticeDef::new("failed", "{subject} did not go out: {problem}"),
                NoticeDef::new("unknown", "It is not known whether {subject} went out"),
                NoticeDef::new("late", "{subject} is still on its way to {to}"),
                NoticeDef::new("partly", "{subject} did not reach everybody: {problem}"),
                NoticeDef::new("stuck", "{address} is not working: {problem}"),
            ],
            live: vec![LiveDef {
                id: "replying".into(),
                needs: Level::Write,
            }],
            ..Kind::records("inbox", "Inbox")
        }],
    }
}
