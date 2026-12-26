//! What a channel is, as data.

use crate::calls::RUNNER;
use nbk_driver::*;

/// The ID of a channel in the tree.
pub const CHANNEL: &str = "channel";
/// The ID of a conversation between a few people.
pub const DIRECT: &str = "direct";

fn text(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Text)
}
fn number(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Number)
}
fn time(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Time)
}
fn yes(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::Bool)
}
fn user(id: &str, name: &str) -> FieldDef {
    FieldDef::new(id, name, Holds::User)
}
fn many(id: &str, name: &str, of: Holds) -> FieldDef {
    FieldDef::new(id, name, Holds::Many(Box::new(of)))
}

/// What somebody writes, in the input of an action and while it waits.
fn written() -> Vec<FieldDef> {
    vec![
        text("text", "Message, in Markdown"),
        text("thread", "The message whose thread it goes in"),
        text("answers", "The message it answers"),
        yes("also", "Also show it in the channel"),
        many("mentions", "Whom to mention", Holds::User),
        many("files", "Files in the tree", Holds::Node),
        many("blobs", "Files from a device", Holds::Blob),
        // For each blob, in the same order: `name`, and if known `bytes`,
        // `width` and `height`, so a page does not jump when a picture loads.
        FieldDef::new("attached", "About the files from a device", Holds::Any),
    ]
}

fn records() -> Vec<RecordDef> {
    vec![
        // One of these, with the ID `about`.
        RecordDef::new(
            "about",
            vec![
                text("topic", "Topic"),
                text("description", "Description"),
                // Whose conversation this is. Who can open it is up to the core.
                many("people", "People", Holds::User),
                // Its place in the Chat app, chosen by an Admin.
                text("section", "Section"),
                number("position", "Position"),
                yes("main", "The channel of the folder it is in"),
                yes("lines", "Show what happens in the folder"),
            ],
        ),
        RecordDef::new(
            "message",
            vec![
                user("from", "From").required(),
                // Which app or AI they used.
                text("through", "Through"),
                yes("ai", "Written by an AI"),
                yes("by_itself", "Written by an automation"),
                time("at", "Sent").required().indexed(),
                // Counts up with every message. This is the order for everyone.
                number("n", "Number").required().indexed(),
                // The same number, if it is shown in the channel itself.
                number("line", "Place in the channel").indexed(),
                text("text", "Text").required(),
                text("thread", "In the thread of"),
                // The thread and the number as one text, `m1/000000000042`. Only
                // one index is used for a question, and this one finds a thread
                // and sorts it.
                text("spot", "Place in the thread").indexed(),
                text("answers", "Answers"),
                many("mentions", "Mentions", Holds::User),
                // Whom it calls: users, `everyone`, `here`.
                many("calls", "Calls", Holds::Text),
                // `link`, `file`, `picture`, `poll`.
                many("has", "Has", Holds::Text),
                many("files", "Files in the tree", Holds::Node),
                many("blobs", "Files", Holds::Blob),
                FieldDef::new("attached", "About the files", Holds::Any),
                // The same number, if it has any files.
                number("filed", "Place among files").indexed(),
                // A poll has options. Its text is the question.
                many("options", "Options", Holds::Text),
                yes("many", "More than one answer"),
                time("until", "Open until").indexed(),
                time("closed", "Closed"),
                time("edited", "Edited"),
                // Set if somebody else wrote it, in another service, and `from`
                // only brought it here: `name`, `service` and `reactions`.
                FieldDef::new("brought", "Brought in", Holds::Any),
                time("gone", "Deleted"),
                user("gone_by", "Deleted by"),
                time("pinned", "Pinned").indexed(),
                user("pinned_by", "Pinned by"),
                // For a call that is over: `started`, `ended`, and `people` with
                // `user` and `time`. Such a message has no text.
                FieldDef::new("call", "Call", Holds::Any),
                // On the message a thread hangs from.
                number("replies", "Replies"),
                number("last_n", "Number of the last reply").indexed(),
                time("last_at", "Last reply"),
                many("people", "People in the thread", Holds::User),
            ],
        )
        .file("md"),
        RecordDef::new(
            "reaction",
            vec![
                text("message", "Message").required().indexed(),
                // The number of the message, so a stretch of the channel and what
                // people think of it can be asked for at the same time.
                number("n", "Number of the message").required().indexed(),
                user("user", "Who").required(),
                text("emoji", "Emoji").required(),
                time("at", "When"),
                yes("ai", "Made by an AI for them"),
            ],
        )
        .of("user"),
        RecordDef::new(
            "vote",
            vec![
                text("message", "Poll").required().indexed(),
                number("n", "Number of the message").required().indexed(),
                user("user", "Who").required(),
                many("picks", "Options, counted from 0", Holds::Number).required(),
                yes("ai", "Made by an AI for them"),
            ],
        )
        .of("user"),
        // How far somebody has read: `channel`, `threads` for all threads
        // together, or the message a thread hangs from.
        RecordDef::new(
            "read",
            vec![
                number("n", "Up to"),
                time("at", "When"),
                yes("follows", "Follows the thread"),
                // Set by "mark as unread" in a thread. It then counts from here,
                // whatever the mark for all threads says.
                yes("back", "Marked as unread"),
            ],
        )
        .personal(),
        // One of these, with the ID `hear`.
        RecordDef::new("hear", hears()).personal(),
        // What somebody has not sent yet: `channel`, or a thread.
        RecordDef::new(
            "draft",
            vec![text("text", "Text").required(), time("at", "When")],
        )
        .personal(),
        // A message somebody wants to come back to, by its ID.
        RecordDef::new(
            "saved",
            vec![
                time("at", "Saved").indexed(),
                time("remind", "Remind me").indexed(),
            ],
        )
        .personal(),
        // A message that is sent later. Nobody else sees it until then.
        RecordDef::new("later", {
            let mut fields = written();
            fields.extend([
                time("at", "Send").indexed(),
                yes("ai", "Written by an AI"),
                yes("by_itself", "Written by an automation"),
                text("through", "Through"),
                text(MARK, "How they came in"),
                text("why", "Why it was not sent"),
            ]);
            fields
        })
        .personal(),
    ]
}

fn hears() -> Vec<FieldDef> {
    let levels = ["all", "mentions", "nothing"].map(str::to_owned).into();
    vec![
        FieldDef::new("notices", "Tell me about", Holds::OneOf(levels)),
        time("quiet_until", "Quiet until"),
    ]
}

fn actions(direct: bool) -> Vec<ActionDef> {
    // Made by whoever sends, so that sending twice is the same as once.
    let id = || text("id", "An ID for the message");
    let thread = || text("thread", "The message the thread hangs from");
    let on = || yes("on", "On");
    let mut send = written();
    send.push(id());
    let mut later = written();
    later.push(time("at", "Send at").required());
    let mut out = vec![
        ActionDef::new("send", "Send").input(send),
        ActionDef::new("poll", "Start a poll").input(vec![
            text("question", "Question").required(),
            many("options", "Options", Holds::Text).required(),
            yes("many", "More than one answer"),
            time("until", "Open until"),
            thread(),
            id(),
        ]),
        ActionDef::new("bring_in", "Bring in from another service").input(vec![
            text("service", "Where they are from, such as Slack").required(),
            FieldDef::new(
                "messages",
                "Up to 500 messages, the oldest first, each with id, name (who wrote it), at (when, in milliseconds since 1970), text, and if needed thread, also, edited and reactions: { emoji, count, names }",
                Holds::Any,
            )
            .required(),
        ]),
        ActionDef::new("vote", "Vote")
            .on("message")
            .needs(Level::Read)
            .input(vec![
                many("picks", "Options, counted from 0", Holds::Number).required(),
            ]),
        ActionDef::new("close", "Close the poll").on("message"),
        ActionDef::new("react", "React")
            .on("message")
            .needs(Level::Read)
            .input(vec![text("emoji", "Emoji").required(), on()]),
        ActionDef::new("edit", "Edit")
            .on("message")
            .input(vec![text("text", "Message, in Markdown").required()]),
        ActionDef::new("delete", "Delete").on("message"),
        ActionDef::new("pin", "Pin").on("message").input(vec![on()]),
        ActionDef::new("topic", "Change the topic").input(vec![
            text("topic", "Topic"),
            text("description", "Description"),
        ]),
        ActionDef::new("later", "Send later").input(later),
        ActionDef::new("cancel", "Do not send")
            .on("later")
            .needs(Level::Read),
        ActionDef::new("read", "Mark as read")
            .needs(Level::Read)
            .input(vec![
                number("to", "Up to this message"),
                thread(),
                yes("threads", "All threads"),
            ]),
        ActionDef::new("unread", "Mark as unread")
            .on("message")
            .needs(Level::Read),
        ActionDef::new("follow", "Follow the thread")
            .on("message")
            .needs(Level::Read)
            .input(vec![on()]),
        ActionDef::new("hear", "Change what I hear")
            .needs(Level::Read)
            .input(hears()),
        ActionDef::new("draft", "Keep a draft")
            .needs(Level::Read)
            .input(vec![text("text", "Text"), thread()]),
        ActionDef::new("save", "Save for later")
            .on("message")
            .needs(Level::Read)
            .input(vec![time("remind", "Remind me")]),
        ActionDef::new("unsave", "Do not save")
            .on("message")
            .needs(Level::Read),
    ];
    if direct {
        out.push(
            ActionDef::new("people", "Change whose conversation this is")
                .needs(Level::Admin)
                .input(vec![many("people", "People", Holds::User).required()]),
        );
    } else {
        out.push(
            ActionDef::new("arrange", "Arrange")
                .needs(Level::Admin)
                .input(vec![
                    text("section", "Section"),
                    number("position", "Position"),
                    yes("main", "The channel of the folder it is in"),
                    yes("lines", "Show what happens in the folder"),
                ]),
        );
    }
    out
}

fn kind(id: &str, name: &str) -> Kind {
    let say = ActivityDef::new;
    let tell = NoticeDef::new;
    Kind {
        records: records(),
        actions: actions(id == DIRECT),
        // Nothing that was said is repeated here. These lines are kept after a
        // message is deleted.
        activity: vec![
            say("started", "started talking here"),
            say("wrote", "wrote a message"),
            say("replied", "replied in a thread"),
            say("brought_in", "brought in {count} messages from {service}"),
            say("asked", "started a poll"),
            say("closed", "closed a poll"),
            say("voted", "voted in a poll"),
            say("reacted", "reacted with {emoji}"),
            say("unreacted", "took back {emoji}"),
            say("edited", "edited a message"),
            say("deleted", "deleted a message"),
            say("pinned", "pinned a message"),
            say("unpinned", "took down a pinned message"),
            say("topic", "changed the topic"),
            say("arranged", "changed how this channel is set up"),
            say("people", "changed whose conversation this is"),
            say("called", "a call ended"),
        ],
        // The most particular comes first, because each person hears of a
        // message only once. Who it is from stands above the words already.
        notices: vec![
            tell("mentioned", "mentioned you: {text}"),
            tell("answered", "answered you: {text}"),
            tell("everyone", "to everyone: {text}"),
            tell("here", "to everyone here: {text}"),
            tell("replied", "replied in a thread: {text}"),
            tell("said", "{text}"),
            tell("reminder", "You wanted to come back to this: {text}"),
            tell("not_sent", "Your message was not sent. {why}"),
            tell("poll_over", "Your poll is over: {text}"),
            tell("missed", "{from} called you"),
        ],
        runners: ["later", "remind", "polls", RUNNER]
            .map(|id| RunnerDef::new(id, When::Asked))
            // These give their messages the next numbers.
            .map(|def| match &*def.id {
                "later" | RUNNER => def.whole(),
                _ => def,
            })
            .into(),
        // Sent with the thread somebody is typing in, if it is one.
        live: vec![LiveDef {
            id: "typing".into(),
            needs: Level::Write,
        }],
        provides: vec![Provides {
            shape: "messages".into(),
            record: "message".into(),
            fields: ["text", "from", "at"].map(|f| (f.into(), f.into())).into(),
        }],
        // Speaking needs Write, and joining those who speak does not. It rings for
        // a few people, and never for a whole channel.
        calls: Some(CallDef {
            needs: Level::Write,
            rings: id == DIRECT,
            over: RUNNER.into(),
        }),
        tucked: id == DIRECT,
        ..Kind::records(id, name)
    }
}

/// Both kinds. They hold the same and differ in where they are, whom they tell
/// by default, and who arranges them.
pub fn manifest() -> Manifest {
    Manifest {
        id: "chat".into(),
        version: "0.1.0".into(),
        contract: CONTRACT,
        kinds: vec![kind(CHANNEL, "Channel"), kind(DIRECT, "Conversation")],
    }
}
