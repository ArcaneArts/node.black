# Computers

A computer is a node, like a folder or a calendar. A program on it, `nbk worker`, dials out to the server and stays connected, so nobody opens a port. What people get from it is a terminal, its files, its screen, and jobs that run on it. The decision is [S55](DECISIONS.md#2026-12-25-round-6-answers-after-trying-it), from `BLA-21`.

| Part | State |
| --- | --- |
| Joining, the connection, the settings, who may do what, the log | Built |
| Jobs | Being built on this |
| Terminal, files, remote desktop | Not begun. [Where to start](#adding-something-a-computer-can-give) |
| Workflows written for GitHub Actions | Not begun. They run as jobs |

## Trying it

```sh
nbk serve                                   # and sign in
nbk op create in=/ name=workshop kind=computer
nbk op join_code ref=/workshop              # a code, for 15 minutes and once
nbk worker join http://localhost:4747 7K3Q-M2ZD-81VX-R9TA-CW5E
```

After that, `nbk worker run` is enough. `nbk worker show` says where the computer has joined and what it gives. Somebody who wants to give away only a container runs the worker inside one.

## Who may do what

Two places decide, and both have to say yes.

**The organization.** Access is the same as everywhere. Read sees that the computer exists, whether it is there, its system, its tags and what it allows. Write uses all of it. Moving a computer into a shared folder shares it. There are no other grants.

**The computer.** `settings.toml`, in the folder of the worker, says what it gives and to which avatars. The worker looks into it for every single thing somebody asks for. Whoever wrote the file wins, also over an Admin.

```toml
cores = 4
memory = "8 GB"
tags = ["office"]

[jobs]
to = ["*"]            # everybody who has Write
containers = true
commands = ["sam"]    # who may also run commands without a container

[terminal]
to = ["sam"]

[files]
to = ["sam"]
folders = ["~", { path = "/data", change = false }]

[desktop]
on = false
```

- A computer that just joined gives everything to whoever made the code, and jobs in containers to everybody else with Write.
- What is not in the file is not given. A word nobody knows is a mistake, and while there is one, nobody gets anything. A typing mistake must not leave something open.
- The file is read again every second. Closing something also ends what is open.
- A name is the handle of an avatar. The first time one asks, the computer remembers the ID behind the handle. Somebody else who gets that handle later is refused. An ID works as well.

**In the middle of it**, the server looks at everybody who uses a computer once a second. Whoever lost Write, was signed out, or was turned off is cut off, and so is everybody when the computer goes to the trash.

## Who is who

A computer is a pair of keys (X25519) that it makes itself when it joins. The secret half never leaves it. The server has a pair as well, the same for the whole organization, encrypted with its other secrets and in the backups. Names are for people and decide nothing.

Everything on the line is [Noise](https://noiseprotocol.org/noise.html), inside TLS where there is TLS. Many servers are at home without a certificate, and whoever stood in between there could otherwise run programs on every computer.

| | Joining | Coming back |
| --- | --- | --- |
| Pattern | `XXpsk0` | `IK` |
| The computer shows | That it knows the code | That it has the key that joined |
| The server shows | That it knows the code | That it has the key the computer remembers |

**A code** is `7K3Q-M2ZD-81VX-R9TA-CW5E`. The first four signs say which one it is. The other sixteen are 80 random bits. They are mixed into the keys and are never sent. A code works for 15 minutes and once, a new one for the same computer ends the old one, and it stops working when whoever made it loses Write. Codes are only in memory, so a restart of the server ends them.

**A second computer that joins** at the same node takes the place of the first, which is thrown out and cannot come back.

Both ends show a short form of both keys, such as `ab12-cd34-ef56-7890`, for whoever wants to compare.

## The line

`GET /dial` is a WebSocket that carries binary messages. The first ones are the handshake:

```text
computer   version (1), way in (1 comes back, 2 joins), [4 signs of the code], Noise message
server     Noise message, or "no:" and why
computer   Noise message, only when joining
```

From then on each message is one frame, encrypted: a byte for what it is, four for the stream, and the rest.

| Frame | Holds |
| --- | --- |
| `1` open | JSON: what for, who asks, and the rest |
| `2` data | Up to 16 KB of bytes |
| `3` note | JSON, up to 60 KB. It arrives whole and in its place among the data |
| `4` more | How many bytes more the other side may send |
| `5` end | Nothing more comes from this side |
| `6` stop | It is over in both directions, and why |
| `7` say | JSON that is about no stream |
| `8` `9` | Are you there, and yes |
| `10` bye | The whole connection is over, and why |

**Room.** A stream may have 256 KB on its way. The other side gives more as it takes things in. So a slow reader slows down its own stream and no other, and a key somebody pressed waits behind one small piece at most. Whoever sends more than there is room for is thrown out.

**Being there.** Each side says something every 10 seconds. After 35 seconds of silence the connection is over. The worker dials again after a second, then two, four, up to a minute, each time a little different, so a server that comes back does not hear from everybody at once.

**First words.** The computer says what it is and what it gives (`Hello`), and the server says which node that is (`Welcome`). The computer says it again whenever something changes. Everything in it is shortened and cleaned, because whoever wrote the program can say anything.

Only the server opens streams. The types are in [`nbk_link::words`](../crates/nbk-link/src/words.rs).

## Adding something a computer can give

Terminal, files, desktop and jobs are the same four steps.

1. **On the computer**, implement [`Gives`](../crates/nbk-worker/src/run.rs) in a module of `nbk-worker`, and add it with `Worker::giving` in [`crates/nbk-cli/src/worker.rs`](../crates/nbk-cli/src/worker.rs).
2. **On the server**, nothing. Access, the check of the computer, cutting people off and the log are done for every stream.
3. **In the browser**, open `GET /v1/program`, a WebSocket.
4. **Fine rules** are settings that exist already: `terminal.shell`, `files.folders` with `change`, `desktop.control`. They are in `asked.allowed.settings`.

```rust
#[async_trait]
impl Gives for Terminal {
    async fn give(&self, asked: Asked, stream: &mut Stream) -> Result<()> {
        let size = Size::read(&asked.open.ask)?;      // an error here refuses, in words for whoever asked
        let mut shell = Shell::start(&asked, size)?;
        stream.out.note(&json!({})).await…            // the first note says yes
        // then bytes both ways, and notes such as {"rows": 50}
    }
}
```

What it has to keep to:

- By the time `give` is called, both sides have said yes. Do not ask again who somebody is.
- The first thing it sends is a note. Until then the person sees that it is being opened.
- When `give` ends **or is dropped**, everything it started is over as well. It is dropped when somebody loses access, the settings close it, or the line ends.
- A path from the other side is hostile. Links can lead out of a folder that is given, and can change between looking and opening.
- `asked.home` is the folder with the key of this computer. Nobody ever gets to see it, whatever `folders` says.

What a browser says and hears:

```text
{"ref": "node:k29x", "what": "terminal", "ask": {"rows": 24, "cols": 80}}
                                {"ready": {…}, "id": "…"}, or {"error": {…}}
bytes in binary messages, both ways
{"note": {"rows": 50}}          {"note": {…}}
{"end": true}                   {"end": true}
                                {"over": "access was taken away"}
```

For a terminal, bytes are what is typed and what is printed, and a note is a new size. For files, a note can be a question or its answer, with the contents as bytes after it. For a desktop, bytes are the picture, and notes the mouse and the keyboard.

## What the server does

| Crate | Does |
| --- | --- |
| [`nbk-link`](../crates/nbk-link/src/lib.rs) | The line, for both ends |
| [`nbk-worker`](../crates/nbk-worker/src/lib.rs) | The program on the computer |
| [`nbk-dial`](../crates/nbk-dial/src/lib.rs) | Holds the connections, stands around the tree, and does the operations below |
| [`drivers/computer`](../drivers/computer/src/lib.rs) | Keeps what a computer says about itself, and its tags |

| Operation | Needs | Does |
| --- | --- | --- |
| `join_code` | Write | Makes a code |
| `programs` | Sign in | Which computers are there right now. With Write also who uses them |
| `uses` | Write | Who used it for what, and how it ended |
| `end_use` | Write | Ends something somebody is doing |
| `cut_off` | Write | Forgets the key and hangs up |

The driver contract has one addition. `Kind::dials` says that nodes of a kind are programs somewhere else, and names a runner that hears what such a program says about itself. The core does everything else, so another kind of thing that dials in needs no new connection.

Which key belongs to which node is kept next to the tree and not in the node. No action, device or undo can write it.

**The log** is kept in two places. The server writes down every use before it begins, for a year, in `programs.db`. The computer writes its own in `log.jsonl`, so its owner does not have to believe the server.

## What this is built against

| Somebody | Gets |
| --- | --- |
| Reads a code over a shoulder, after it was used | Nothing |
| Reads one and is faster | A computer that joined in the place of the real one. The real one fails with "somebody used it already", and the page shows who joined and when |
| Records the line, or stands in between | Nothing, also without TLS. Saying the same again later gives nothing either |
| Has a worker and says it is another computer | Nothing without its key |
| Takes over the server | What each computer's file gives, to the names in the file, because the server says who asks. What is off stays off |
| Changes the program on their own computer | Their own node. Everything it says is cleaned, and what does not follow the protocol ends the line |
| Loses access with a terminal open | Cut off within about a second |

A server that was taken over can say that Sam is asking when it is not Sam. The computer cannot know. So what nobody should ever get from a computer has to be off in its file, and not only be missing for some names.
