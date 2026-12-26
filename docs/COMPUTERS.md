# Computers

A computer is a node, like a folder or a calendar. A program on it, `nbk worker`, dials out to the server and stays connected, so nobody opens a port. What people get from it is a terminal, its files, its screen, and jobs that run on it. The decision is [S55](DECISIONS.md#2026-12-25-round-6-answers-after-trying-it), from `BLA-21`.

| Part | State |
| --- | --- |
| Joining, the connection, the settings, who may do what, the log | Built |
| Jobs, the page of a computer, the Computers app | Built |
| Terminal, in the browser and with `nbk shell` | Built |
| Files, in the app and with every command that works on files | Built |
| Screen, with mouse, keyboard and clipboard | Built for X11, macOS and Windows. [Only X11 was tried](#which-systems) |
| Workflows written for GitHub Actions | Not begun. They run as jobs, see [Starting one from a driver](#starting-one-from-a-driver) |

## Trying it

```sh
nbk serve                                   # and sign in
nbk op create in=/ name=workshop kind=computer
nbk op join_code ref=/workshop              # a code, for 15 minutes and once
nbk worker join http://localhost:4747 7K3Q-M2ZD-81VX-R9TA-CW5E
```

In the app, add a computer to a folder. Its page makes the code. Then run something on it, from that page or like this:

```sh
nbk job run /workshop --image alpine:3 -- uname -a
```

After joining, `nbk worker run` is enough. `nbk worker show` says where the computer has joined and what it gives. Somebody who wants to give away only a container runs the worker inside one:

```sh
docker run -d --restart unless-stopped --cpus 4 --memory 8g \
  -v nbk-worker:/worker -v ./nbk:/usr/local/bin/nbk:ro \
  debian:bookworm-slim nbk worker --folder /worker/me run
```

The worker is root in there and runs commands as nobody, so that they cannot read its key. `user` below `[jobs]` names somebody else.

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
full = ["sam"]        # who gets everything you can do yourself, such as sudo
ssh = 22              # where the SSH server of this computer listens

[files]
to = ["sam"]
folders = ["~", { path = "/data", change = false }]

[desktop]
to = ["sam"]
control = true        # false is only looking
clipboard = true      # whether a copied text goes both ways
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
| `6` stop | It is over in both directions, and why. Null if the other side only let go, such as because it is ending. A job goes on after that, and ends after a reason |
| `7` say | JSON that is about no stream |
| `8` `9` | Are you there, and yes |
| `10` bye | The whole connection is over, and why |

**Room.** A stream may have 256 KB on its way. The other side gives more as it takes things in. So a slow reader slows down its own stream and no other, and a key somebody pressed waits behind one small piece at most. Whoever sends more than there is room for is thrown out.

**Being there.** Each side says something every 10 seconds. After 35 seconds of silence the connection is over. The worker dials again after a second, then two, four, up to a minute, each time a little different, so a server that comes back does not hear from everybody at once.

**First words.** The computer says what it is and what it gives (`Hello`), and the server says which node that is (`Welcome`). The computer says it again whenever something changes. Everything in it is shortened and cleaned, because whoever wrote the program can say anything.

Only the server opens streams. The types are in [`nbk_link::words`](../crates/nbk-link/src/words.rs).

## Jobs

A job is an image or a command that runs on whichever computer is free, a bit like Google Cloud Tasks. It says which tags it needs, how many cores and how much memory, how long it may take, and how often it is tried.

**It belongs to a node**: a folder, a computer, a repository. Whoever can read that sees the job with all it printed, and whoever can write there starts and stops it. Moving the node takes its jobs along. In the trash they end, and when it is gone for good they are gone as well. There is no queue to make first, and no other access to think about.

**It runs for whoever started it.** A computer gets it if

- that person has Write there,
- it has all of the tags, and enough room,
- and its own file allows it. The computer looks again by itself, and may say no. Then it is not asked again for a minute, unless it says something new about itself. Being refused is no try.

Of those that fit, the one with the most free cores gets it. If none does, the job waits and says why, without naming a computer that somebody may not know of.

A computer in somebody's own folder only takes jobs that were started in that same folder, or that name it. Otherwise pushing code that others wrote could run it on your laptop.

### Never twice at once

When the line to a computer breaks in the middle, nobody knows whether the job still runs. So:

1. The server writes down who has a job before that computer hears of it.
2. The computer goes on with the job, and keeps what it prints. If it has not heard of the server for **60 seconds**, it ends the job by itself. It looks at two clocks for that, because one of them stands still while a laptop sleeps.
3. The server waits **90 seconds** before it counts the try as lost. If the computer is back before that, everything goes on where it was and no line is missing.
4. If the computer is back and says that it does not have the job, it is lost at once. A worker only says that once nothing of the job is left.

Then the job is tried again, if it has tries left, and the page shows each try with what became of it. A restart of the server changes nothing about this.

Each job has a **keeper** on the computer, a process of its own that holds a pipe to the worker. If the worker is killed, the pipe ends, and the keeper ends everything the job started.

What this cannot do: a command that runs without a container and leaves its process group on purpose goes on after the job. And a laptop that wakes up after an hour runs the job for up to a second more before it ends it.

### Trying again

`tries` is how often, all in all. Left out, it is once, because a job that sends something should not do it twice unless somebody says so. Ending with anything but 0, taking too long, and a computer that went away all count as a try. The first pause is `wait`, ten seconds if nobody says, and each one after it is twice as long, up to an hour.

### In a container

With `docker` or `podman`, whichever the computer has. The job starts in `/work`, where its files are. No folder of the computer is in there, and no way to Docker. It gets the cores and memory it asked for and cannot become more than it started as. The container is removed at the end, with everything in it. It can reach the network.

### Without one

Only for the names in `commands`. Such a job can read and change everything that whoever runs the worker can, with one exception: it does not see the folder with the key of the computer. On a Mac the system keeps it out (`sandbox-exec`). On Linux the job may open everything but that folder (Landlock, in every kernel since 5.13). It cannot make something new right in a folder that the key is somewhere below, such as the home of whoever runs the worker, and `sudo` does not work in it. Where a system has no Landlock, an empty folder is put over the key, in a view of the disk that only this job has (`unshare`). If neither works, such a job fails and says so. `hide_key = false` turns it off, and then whoever runs a command can become that computer.

This keeps the job itself away from the key, and not what it leaves behind. A command that adds a line to the profile of a shell, or something that starts with the computer, has that run later as whoever runs the worker, with nothing in its way. So `commands` is for people who are trusted with the computer. Started by root, the worker runs commands as somebody else (`[jobs] user`, or `nobody`). What they leave behind runs as them, and they cannot read the key.

### What it prints

It comes as it is printed, and is kept with the job, up to 64 MB for each try. The computer takes secrets out before anything leaves it. The server takes out everything that a terminal would obey, apart from colors, so nobody's screen is taken over by somebody else's job.

### Secrets

They go in as variables. The server encrypts them, gives them to the computer that runs the job, and forgets them once it is over. What prints one shows `***`, also in Base64, in an address or in JSON. A program that wants to give one away can write it in another way, and whoever owns the computer can see it. So a job with a secret should name its computer, or tags that only trusted computers have.

### Starting one from a driver

An outcome can carry jobs. They are saved together with its changes or not at all, and begin after that.

```rust
let job = JobAsk::new(cx.new_id(), "Test")
    .in_image("rust:1.93", "cargo test")
    .then("tested");                       // this runner hears how it went
Ok(Outcome::default().put(run_record).job(job))
```

- It runs for the caller. A runner has none. If somebody stands behind the node, as with an automation, it runs for them: only on computers in the places they gave the node, and only for as long as they stand behind it. Otherwise the runner asks for a run as somebody first (`Wake::mine`).
- `secrets` take stand-ins from `Cx::secret`. The driver never sees the real one.
- `files` are blobs of the node. What the job leaves goes in a folder, `into`.
- The runner gets a `JobOver` with the ID, and perhaps twice.

To run something that is neither a container nor a command, such as a whole workflow with its steps, add a `How` in [`keeper.rs`](../crates/nbk-worker/src/jobs/keeper.rs) and what it needs to `Spec`. Everything around it stays: the queue, trying again, the keeper, output and secrets.

### Where it is

| | |
| --- | --- |
| [`nbk-jobs`](../crates/nbk-jobs/src/lib.rs) | The queue on the server. `attend.rs` is one try, from a computer being chosen to its end |
| [`nbk-worker/src/jobs`](../crates/nbk-worker/src/jobs/mod.rs) | Running one on the computer |
| `jobs/` in the folder of the server | A database, and a folder for each job. Not in the backups: a job that waited then must not run because somebody restores one |
| `worker-jobs/` next to the folder of a worker | What runs right now. Empty otherwise |

Jobs that are over are kept for 90 days, and at most 2,000 for each node.

| Operation | Needs | `nbk` |
| --- | --- | --- |
| `start_job` | Write at the node | `nbk job run` |
| `jobs`, `get_job` | Read there | `nbk job list`, `nbk job show` |
| `job_output` | Read there. It can wait for more | `nbk job log` |
| `stop_job`, `run_job_again` | Write there | `nbk job stop`, `nbk job again` |

## Terminal

On the page of a computer, or from another terminal:

```sh
nbk shell /workshop                         # a terminal. A new line, ~ and . leave it, and it stays open
nbk shell /workshop --list                  # the ones you have open there
nbk shell /workshop --again ID              # back to one of them
nbk shell /workshop 'make test' > log.txt   # a command: pipes, complaints apart, and its exit code
nbk shell -t /workshop htop                 # a command that fills the screen
```

For `ssh`, `scp`, `git` and everything built on them, if the computer runs an SSH server:

```text
# ~/.ssh/config
Host workshop
  ProxyCommand nbk shell --ssh /workshop
```

Over the API and MCP, `run_command` gives back what a command printed and how it ended, for up to ten minutes. `terminals` lists your open ones, and `end_use` ends one. What takes longer is a [job](#jobs).

### It stays

The shell is on the computer, and the last 2 MB it printed are kept there. Every byte has a place, so whoever comes back says how much they have and gets the rest. Somebody on a new device gets all of it, with what was switched on before that, such as the second screen of an editor.

| What happens | The shell |
| --- | --- |
| The browser is closed, or a phone goes to sleep | Stays for a day. The server holds its stream, and looks every second whether they still have access |
| The line between the computer and the server breaks | Stays. The server takes it up again when the computer is back, also if nobody looks |
| The server is started again, or stays away | Stays for 10 minutes after the line broke, for whoever comes back |
| The same person opens it on another device | Goes there. The older one says so, and can take it back |
| Somebody types `exit` | Ends. What they left running on purpose, with `nohup` or `tmux`, goes on, as with SSH |
| They lose access, sign out on that device, somebody ends it, or the settings close it | Ends within seconds, with everything it started, and with what that person left running before |

Only who opened it can come back to it. Not somebody else with Write, and not an Admin.

A program that ends right after its last words loses none of them. The computer keeps what it printed and how it ended until the other side has said that it knows, for as long as it would have kept the shell.

To end everything, the computer looks every second who came from whom. On Linux, what was started carries a mark in its environment as well. What cannot be found is in [KNOWN.md](KNOWN.md#computers).

### Quick on a slow line

At most 64 KB are on their way to somebody who has not said that they saw them. So Ctrl+C is never behind more than that, whatever a program prints. A program waits three seconds for somebody who says nothing, and then goes on without them.

### Whose account

A terminal is the account that runs `nbk worker`. For those below `full` there is nothing between them and it. From the others in `to`, the folder with the key of the computer is hidden, the same way as for [commands without a container](#without-one), and so `sudo`, `ps` and `top` do not work for them on a Mac, and `sudo` not on Linux. If the worker runs as root, only those in `full` get one.

### What a program in it cannot do

What is printed can come from anywhere, such as a file that somebody shows with `cat`.

| It tries to | What happens |
| --- | --- |
| Show one address and lead to another | A link whose words are not its address asks first and shows where it leads. Only `http` and `https` open at all |
| Put something in the clipboard, or read it | Nothing |
| Have the terminal type something, by asking it a question | It answers a program that asks right now. When somebody comes back, old questions are not answered again |
| Turn a title around, or put lines in it | Titles are cleaned and short |

What is pasted can come from a page that put something else in the clipboard than what one sees. Everything a terminal would obey is taken out, also the sign that ends a paste. If the program does not know what a paste is, a new line at the end is left out, and several lines are shown before they run.

## Files

The folders that a computer gives are in the tree, below the computer. Everything that works on a file works there:

```sh
nbk ls /workshop/sam/notes
nbk get /workshop/sam/notes/plan.md
nbk put film.mp4 /workshop/sam
nbk cp /workshop/sam/notes /projects        # into the tree, with everything in it
nbk cp /projects/plan /workshop/sam         # and onto the computer
```

In the app it is the `Files` side of the computer, and files open in our viewers. `Copy to` is in the menu of every file and folder. Over MCP it is `node_list`, `node_read` and `node_write` with such a path.

These are no nodes. Nothing of them is kept here, not even a name: each folder is asked for on the computer. So nobody finds them in the search, nobody has a history or comments on them, and Read on the computer shows none of them. Write there and a word of the computer do, as for everything else.

### What can be reached

`folders` in the settings, with everything in them, and nothing else.

| Somebody tries | What happens |
| --- | --- |
| `..` in a path, or a path that begins at the top | Nothing is there |
| A link that leads out of a folder that is given | It is listed, and cannot be opened. Nobody hears where it leads |
| A link that leads to somewhere inside | Works, also with a whole path |
| Swapping a folder for a link in the moment between looking and opening | Nothing. Each folder on the way is opened from the one before, never through a link, and stays open |
| A pipe, a socket or a device | Listed, and not opened, because opening alone can wait for ever or do something |
| The folder with the key of the computer, or the one with its jobs | Not there, under no name and through no link. They are known by what they are, so moving a folder above them does not help |
| Moving or throwing away a folder that has those in it | Refused |

A name that is no text, which Linux allows, gets a sign of its own for each byte that is none, and leads back to the same file.

**Whoever may change files in somebody's home folder can make things run there**, by writing to `.zshrc` for example. To let somebody look around and no more, give a folder with `change = false`.

What somebody changes is in `log.jsonl` on the computer, with the path.

### Large files

- **From the computer.** If it goes away in the middle, the server waits up to five minutes and goes on where it was. If the file is another one by then, it stops, because two halves are no whole. A browser can go on with a broken download.
- **To the computer.** What somebody sends is on the disk of the server first. On the computer it goes into a file beside the real one, which takes its place once all of it is there. The next try goes on where the last one ended. What nobody goes on with is gone after a day.
- **Copying folders** goes on by itself, and ends when whoever started it loses access. `copies` says how far it is, and what was left out and why.

Something goes into the trash of the computer's own system. It is taken out again there, and not here.

## Screen

The `Screen` side of a computer: what is on it, with the mouse and the keyboard, and every screen it has. On a phone, one finger moves the pointer, two scroll or make it larger, a tap clicks, and holding drags. A row of keys has those that a phone does not.

An AI and a script use the same thing one picture at a time:

```sh
nbk op see_screen ref=/workshop                    # a PNG in Base64, and what the screens are called
nbk op use_screen ref=/workshop acts='[{"do":"click","x":300,"y":200},{"do":"type","text":"hello"},{"do":"press","keys":"Control+s"}]'
```

Over MCP they get the picture to look at.

### Whoever sits there

- A red bar at the top says who looks, and whether they control it. It is above everything, also above a window that fills the screen. Each person who looks has their own.
- `End it` in that bar ends it at once, and nobody gets the screen for a minute.
- If the bar cannot be shown, or somebody closes it another way, nobody sees anything.
- The bar is there before the first picture is taken.

With `control = false` in the settings, people only look. Whoever has a terminal there has the account, and with it the screen, bar or no bar. So give a terminal only to somebody you would let sit down at the computer.

### The clipboard

With `clipboard = true`, a text goes both ways, up to 8 KB. Only what is copied while somebody looks goes to them. What was in the clipboard before could be a password, and stays. Pictures and files do not go over. `clipboard = false` keeps both sides apart, and so does `control = false`.

### Which systems

| | Sees and controls | What it takes |
| --- | --- | --- |
| Linux with X11 | Built, and tried on a real desktop | `nbk worker` started by whoever is signed in, or with their `DISPLAY` |
| Linux with Wayland | Not yet. It says so | |
| macOS | Built, never tried on a real screen | Whoever owns the Mac allows two things under System Settings, Privacy & Security: `Screen & System Audio Recording`, and for the mouse and the keyboard `Accessibility`. For the app that runs `nbk`, which is Terminal if it was started there |
| Windows | Built. It compiles, and was never tried | `nbk worker` started by whoever is signed in |

Until macOS allows it, the picture has only the wallpaper in it, or people can look and do nothing. The page says which of the two is missing and where it is. If the app is not in the list there, `+` adds it. A Mac whose display sleeps is woken, and stays awake as long as somebody looks.

Each person who looks has a program of their own on the computer, `nbk worker-screen`, which `nbk worker` starts and which ends with them. macOS ends a program that asks for its keyboard from two places at once. Like this it takes only that one look, and no jobs or terminals. It also lets go of every key when the line breaks.

### How a picture gets across

A computer sends what is different, in tiles of 32 dots. Before that it looks where things went: if somebody scrolls or moves a window, it sends the way and not the dots. What is new goes as PNG, so text is sharp from the first moment. Only what looks like a photo or a film goes as JPEG, and is sent again without any loss once it stands still. At most two pictures are on their way to somebody who has not drawn them, so a slow line shows fewer pictures and never old ones.

This was measured against the H.264 encoder of a Mac, with a made-up desktop of 1920 by 1080 dots. The numbers are for one picture:

| | H.264 | Tiles alone | Tiles, and where things went |
| --- | --- | --- | --- |
| Typing | 3 KB | 1 KB | Under 1 KB |
| Scrolling a page | 9 to 11 KB | 122 KB | 15 KB |
| Dragging a window | 2 to 3 KB | 137 KB | 4 KB |
| A film, 1280 by 720 | 16 to 49 KB | 109 KB | 83 KB |

From a key to the letter on the other screen it took about 80 ms in the middle and 100 ms at worst. That was a browser and a server on one Mac and a Linux desktop in a container on it, in a build that is not optimized. A real line adds its own time.

So the tiles are as good as a video for what people do at a computer, always sharp, and only films are heavier. For that they need:

- no codec that somebody holds patents on, and none of the system's, which is another one on each and missing in some Linux distributions
- nothing in the browser but a canvas
- no second connection. WebRTC would find a direct way between the two, and would need a server that helps with it, and a second way around the access that is checked for every stream

[`measure_screen`](../crates/nbk-worker/examples/measure_screen.rs) measures the last column again, with pictures of your own.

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
- When `give` ends **or is dropped**, everything it started is over as well. It is dropped when somebody loses access, the settings close it, or the line ends. Only jobs go on without their stream, see `look` and `closed`.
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

For a terminal, bytes are what is typed and what is printed, and a note is a new size. For files, a note can be a question or its answer, with the contents as bytes after it. For a screen, a note says what is different and how many bytes of a picture follow it, and the mouse and the keyboard are notes. [`screen.rs`](../crates/nbk-link/src/screen.rs) has all of them.

## What the server does

| Crate | Does |
| --- | --- |
| [`nbk-link`](../crates/nbk-link/src/lib.rs) | The line, for both ends |
| [`nbk-worker`](../crates/nbk-worker/src/lib.rs) | The program on the computer |
| [`nbk-hands`](../crates/nbk-hands/src/lib.rs) | Holds a terminal while nobody looks, answers what is asked about files on a computer, and copies |
| [`nbk-dial`](../crates/nbk-dial/src/lib.rs) | Holds the connections, stands around the tree, and does the operations below |
| [`nbk-jobs`](../crates/nbk-jobs/src/lib.rs) | Jobs, around both |
| [`drivers/computer`](../drivers/computer/src/lib.rs) | Keeps what a computer says about itself, and its tags |

| Operation | Needs | Does |
| --- | --- | --- |
| `join_code` | Write | Makes a code |
| `programs` | Sign in | Which computers are there right now. With Write also who uses them |
| `uses` | Write | Who used it for what, and how it ended |
| `end_use` | Write | Ends something somebody is doing |
| `cut_off` | Write | Forgets the key and hangs up |

The driver contract has two additions. `Outcome::jobs` is [above](#starting-one-from-a-driver). `Kind::dials` says that nodes of a kind are programs somewhere else, and names a runner that hears what such a program says about itself. The core does everything else, so another kind of thing that dials in needs no new connection.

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
| Loses access with a terminal open | Cut off within about a second. Everything they started there ends, and half a line that they typed does not run |
| Changes the program on their own computer to say odd things about its files | A list with only what is in that folder, and a file that stops where it said it would |
| Has an old browser tab, after signing out or losing access | Nothing. The tab cannot come back to a terminal, and says why |
| Loses access while they control a screen | Cut off within about a second, and every key and button they held goes up |
| Hangs up just when somebody presses `End it`, to be back at once | Nothing for a minute. The button counts |
| Has only Read, or is not in the settings, and asks for a picture of the screen | Nothing, not even what the screens are called, and no bar appears |
| Loses access with a job running | The job is ended within a few seconds |
| Runs a command on a computer that allows it | What its owner can do there, and not the key of the computer. A link to the key among the files to keep is not followed |
| Plants a link where the program writes what a job printed, or in what a container leaves, so that it leads to the key or its settings | Nothing. The program never writes or reads a job's files through a link, in no part of a path |
| Puts `PATH`, `LD_PRELOAD` or `DOCKER_HOST` in the variables of a job | Has them in the job, and nowhere before it |
| Is killed together with its keeper, the hard way, with a command still running | The command is ended at the next start, before the computer takes anything new, so the server's second try does not run next to it |
| Opens many streams it may not, and reads none of the refusals | Thrown off the line, so the refusals it is owed cannot pile up |
| Says a job left thousands of files, or a page of a list is asked for again after access is lost | Thousands of empty files are refused; the list shows nothing of a job that cannot be seen, whatever mark is sent |
| Prints signs that a terminal obeys | Colors |

A server that was taken over can say that Sam is asking when it is not Sam. The computer cannot know. So what nobody should ever get from a computer has to be off in its file, and not only be missing for some names.
