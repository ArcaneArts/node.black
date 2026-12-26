# Decisions and notes

The running memory of this project. If you are picking up the work, read this first, then [DESIGN.md](DESIGN.md).

- **Settled** means the owner said so. Changing one needs the owner.
- **Assumed** means nobody objected to a default. Change it if you find a reason, and note it here.
- When a question is answered, move it up to Settled in the same change that updates the design.
- Other ArcaneArts projects are sources of ideas, not foundations. Several are untested prototypes. Do not plan around one without asking.

## Settled

### 2026-12-25, round 6: answers after trying it

From the owner's list in Linear (`BLA-` numbers), written while testing on a computer and an iPhone.

| # | Topic | Decision |
| --- | --- | --- |
| S52 | One kind of account (BLA-22) | There is no user and no AI any more, only avatars. A person signs in to one, an AI connects to one over MCP, or both to the same. Each has at most one way in for a person (several passkeys, one authenticator code) and one for MCP. MCP can do exactly what the avatar can. For different access, make another avatar. A passkey opens one avatar only. Taking a way in off an avatar either destroys it or moves it to another. History shows the name of the avatar, and need not say that it came through MCP. Old data does not have to be carried over. |
| S53 | No passwords (BLA-23) | None, ever. Passkeys first. An authenticator code (TOTP) works as well, also where passkeys do. The first start prints a code in the terminal, and whoever has it makes the organization and then a passkey. Who lost everything gets in with a one-time code they kept, or with a new invitation from an Admin. A phone can scan a QR code to sign in the device that shows it. |
| S54 | Access stays simple | Whoever can write in a folder can write in everything in it, whatever kind it is. No kind gets grants of its own. Moving a thing into a shared folder shares it. |
| S55 | Computers (BLA-21) | A computer is a node. A program on it dials out to the server, so nobody opens a port. Linux, macOS and Windows. Terminal, files, remote desktop, and jobs with containers that computers claim and that are tried again a set number of times, as in Google Cloud Tasks. Workflows written for GitHub Actions run on it, for repositories here and on GitHub. Tags choose computers. Read sees the computer, Write uses all of it. What it allows, and to whom, is set on the computer itself, and it can refuse what the organization would allow. Built in one pass, without a small first version. |
| S56 | Vaults (BLA-15) | Passwords, passkeys, authenticator codes and environment variables. Opening one, copying and exporting ask for proof with a passkey, a fingerprint or the device's PIN, and then not again for 60 seconds, which whoever makes the vault can set up to an hour. A vault with only environment variables can go without. Whoever makes it chooses whether it is encrypted end to end. Then losing the last key loses it, and a file to restore it is offered. Read reveals, copies and exports. |
| S57 | `.env` files (BLA-15) | Stay text files, and are shown like a vault. Never end to end encrypted, never anything but variables, and comments stay. |
| S58 | Forms (BLA-14) | A driver of its own, without an app of its own. Questions with simple conditions, files, and choosing a node, such as one of your calendars. Answers are listed in the form and are not nodes to move. Read sees all of them, Write can delete them. A public link takes answers from anybody, and may offer to change the last one within an hour. Forms of tables stay, and may be merged later. |
| S59 | Notes and documents (BLA-14) | Notes are Markdown and stay a kind. Documents are ordinary files, in more formats over time. |
| S60 | Settings files (BLA-16) | JSON, YAML, TOML, properties and XML open in a visual editor that changes values and simple lists. Everything else is done in the code. Which of the two opens is remembered for each format, on the account. |
| S61 | Logs (BLA-18) | Open at the end and follow it, with a button to follow and one to jump there. `.log.gz` opens like a log. Lines that repeat are folded with a count, also when only the time differs, if that is certain. Search that can be relied on, wrapping on or off, colors for levels. |
| S62 | Archives (BLA-18) | A `.zip` is browsed like a folder. |
| S63 | Pictures (BLA-19) | Whenever one pixel of a picture is larger than one of the screen, it is shown sharp. The server makes a preview when a device cannot show a format. |
| S64 | Recent and pinned (BLA-20) | In the sidebar, under the apps: what was pinned, in an order one drags, and the last five places with a way to more. On the account, not the device. A channel or a calendar counts, a message or an event does not. |
| S65 | Apps for one job (BLA-7) | No bar of tabs on phones. The list is the app, with search and the account at the top. The bell is about that app only. Search finds what belongs to the app, and looking everywhere is a choice that leads to the other app. The main app stays as it is. |
| S66 | Colors (BLA-17) | High contrast is pure black or pure white, easy to switch on, and off at first. Hue and saturation of the accent and the surfaces can be chosen. An Admin chooses the default for everybody, and never light, dark or contrast. Anybody can choose their own. |
| S67 | Mail addresses of our own (BLA-24) | An inbox can be made with a new address on one of our domains. It does not need an account somewhere else. |
| S68 | Domains (BLA-25) | A domain is a node. Its DNS is managed here, on name servers of ours, with when it runs out and what it costs if that can be known. A new mail address picks one of them, and missing records are offered. |
| S69 | Storage elsewhere (BLA-26) | S3, FTP, SFTP and the like as a folder. Only files and folders go in it. Our access works on every folder inside, and so do syncing, logs and whatever files get later. |

### 2026-12-24, round 5 answers

| # | Topic | Decision |
| --- | --- | --- |
| S45 | Scope | Build all of the features discussed, as far as they can go, without waiting for the owner. The owner tests everything afterwards and answers with one long list. Substantial improvements, and no endless fixing. |
| S46 | File formats | More formats that we support directly, without heavy libraries. |
| S47 | Sync | Take it further. |
| S48 | Calendar, mail, Git | More of their features. This moves calendar and mail out of later. |
| S49 | Tables | Tables people define, a bit like Excel and more like ClickUp. |
| S50 | Phone apps | One app per job, such as a full calendar app, a full notes app and a full code app, next to the app that holds everything. |
| S51 | Messaging | What Slack, Microsoft Teams and Discord do. Perhaps a folder is a channel. Its own app, and also inside the main one. |

### 2026-12-24, round 4 answers

| # | Topic | Decision |
| --- | --- | --- |
| S39 | Admins and personal things | Running the organization does not open other people's personal folders or inboxes. An Admin can impersonate a person, for example to add themselves. |
| S40 | Removing a person | Choose the user their things are transferred to, or impersonate them and sort it out by hand. |
| S41 | First editor | What you see is what you get, saving Markdown. RTF as well. |
| S42 | Clients | One web app in React and Vite for now, on phones and in the desktop app too. Native apps for calendars, inboxes and documents are possible later, undecided. |
| S43 | Tray | The desktop app has a tray, since syncing and other work goes on in the background. |
| S44 | Foundation first | Build the core and the driver contract so that several agents can build drivers at the same time. A driver must be able to report storage, access and activity, and offer its text for search and later embeddings. |

### 2026-12-24, round 3 answers

| # | Topic | Decision |
| --- | --- | --- |
| S28 | Sync | Every file and folder syncs, and so does every other kind of node. Using something downloads it, and changes go back. |
| S29 | Always sync | Right-click, or touch and hold, to always sync a whole folder, calendar, inbox or repository. |
| S30 | Drivers | Everything is a virtual file system. A driver adds storage, custom screens, file extensions, actions and runners. The driver decides how its nodes sync. |
| S31 | Repositories in sync | Must be safe for Git, and more like a checkout than like file sync. The repository driver handles it. |
| S32 | Documents | The first pass supports Markdown, RTF and basic formats. Closer to Word later. |
| S33 | Access | Three levels: Read, Write and Admin. Only Admin can change who has access. |
| S34 | AIs | An AI can use your own account over MCP, or have its own avatar account. Adding an avatar to a folder needs Admin. |
| S35 | Organization | The whole tree is an organization. Users sit at that level. Each user is a folder and a virtual file, run by a driver, and all user management happens there. |
| S36 | Apps | Two ways to reach everything. The tree shows it all. Apps such as Calendar, Mail and possibly a Slack-like chat find every node of one kind and show them flat. |
| S37 | Shared services | Access logs, activity, monitoring and storage use work the same for every kind of node. The driver maps its details onto them. An inbox or calendar is shared exactly like a folder or repository. |
| S38 | Drivers made by AIs | Wanted, very far in the future. |

### 2026-12-24, round 2 answers

| # | Topic | Decision |
| --- | --- | --- |
| S15 | Magic Mirror | Keep its ideas, above all right-clicking a folder to start. It stays a separate project and its code is not reused blindly, because it is a prototype the owner has not tested. |
| S16 | Identity for AIs | An AI's identity is an MCP connection with a name, called an avatar. A person can name several. Any AI connected to an avatar's address gets that avatar's access. |
| S17 | Sharing | Like Google Drive. An avatar is added to a folder the same way a person is, with the same access levels. *S33 sets the levels.* |
| S18 | Scope | Start with files, maybe repository hosting. Everything after that is added as drivers to the file system. |
| S19 | Cloud | Undecided and not a worry yet. Parked. |
| S20 | Synced folders | A person can designate a folder as a synced folder and share it. It does what Resilio Sync does, and its contents are actual files. *Widened by S28: everything syncs, and this is one way to use it.* |
| S21 | Server copy | A folder can live on devices, and it is also synced to the server. There are no device-only folders. |
| S22 | Repositories in sync | Sync should work with repositories as well. *S31 says how.* |
| S23 | Documents | New documents use our own format. Our editor also reads and writes `.docx`. *S32 puts both after the first pass.* |
| S24 | Google Docs | Support linking and converting. Suggest converting. |
| S25 | Tasks and classes | Tasks like ClickUp's are objects of a class, as described. That is another driver, dealt with later. |
| S26 | How the UI is made | Start with basic screens and get them close. Then break them into components, and rebuild the screens from only those components. |
| S27 | Order | After files and repositories: sync and documents. |

### 2026-12-24, round 1 answers

| # | Topic | Decision |
| --- | --- | --- |
| S1 | First use | Drive, then code. |
| S2 | Who | The owner, plus invited people they know, hosted by the owner. No public signup. |
| S3 | Projects | A project is an enclosing folder. The repo and its services, databases and docs are separate nodes inside it. |
| S4 | Cloud | If we do it: our own cloud. Rent only CPU, memory, disk and network from any provider, and possibly colocate. *Parked by S19.* |
| S5 | Outside software | Using existing Git and mail servers is fine. |
| S6 | Encryption | Encrypted at rest. Folders can be opened, shallow or deep, for tools such as AI agents, without a stream of "are you sure" prompts. *S16 and S17 say how: by sharing with an avatar.* |
| S7 | Plain layout | Edits made directly on disk are real edits, both directions. |
| S8 | Offline | Supported eventually. Each device can keep a full copy like Resilio Sync or use placeholders like iCloud Drive. |
| S9 | Office files | Edit them directly, including Pages and Google formats, as far as possible. Import and export is the fallback. *S23 narrows Word to our own editor.* |
| S10 | Mail | Both: existing inboxes and addresses on our own domain. *Later.* |
| S11 | Data | People define a class with fields, and its records are real nodes. Visual automation on top, roughly ClickUp plus n8n. *Later, by S25.* |
| S12 | UI tooling | For us first. Components should express intents, not shapes like "button". Applets are a later idea and may be made by agents. |
| S13 | UI style | The existing `$ux` style is right. The problem is that agents do not reproduce it consistently, so it becomes a rigid shared system. |
| S14 | License | No strong preference, and the switch was approved. AGPL-3.0. |

### What round 6 changed

- S52 ends the difference between a user and an avatar that S16 and S34 made. An AI that works as you is no longer held to fewer folders or to Read, and the two addresses for MCP are one. A6, A7, A45, A46, A52, A60, A86, A93, A95 and A111 say how it is now.
- S53 replaces every place that offers a password, for signing in and for proving who one is.
- S55 moves computers out of [LATER.md](LATER.md).

### What round 5 changed

- S45 ends "nothing outside stages 1 to 4". Calendar, mail, chat, tables and the separate apps are being built now. [LATER.md](LATER.md) lists what still waits.
- S45 also moves the owner's approval of screens to the end. The four drafts are taken as the look, and components are made from them now.
- S50 settles what S42 left open.

### What round 4 changed

- The owner asked what was decided for databases. Draft 4 split the tree over many files. That was measured against one central file and dropped. It is now one central database for the tree, a small file for the inside of each node that has one, and a search file that can be rebuilt. [DESIGN.md](DESIGN.md#one-central-database-and-small-ones-for-what-is-inside) has the numbers.
- The driver contract became code, in `crates/nbk-driver`. Its main rule, that a driver returns changes and never saves them, is new and was not discussed with the owner.
- The core measures storage and access itself, where S44 has the driver report them. The driver adds labels and its own numbers.

### What round 3 changed

- S28 removed synced folders as a special kind of folder. Sync moved from stage 3 into the core, and stage 3 is now the desktop app.
- S33 replaced Viewer, Commenter, Editor and Owner.
- S34 replaced avatars that belong to one person. An avatar is now a user, and connecting an AI to your own account is a separate thing.
- S35 replaced separate drives with one organization tree.
- S32 moved Word files and our own format to [LATER.md](LATER.md#word-files).

### What round 2 changed

- S16 and S17 removed "unlocks" as a separate idea. Opening a folder to an AI is sharing it. "Only this folder" and "until" are now options on any share.
- S15 dropped the plan to move Magic Mirror's engine here.
- S18 and S19 cut the first version down to files, repositories, sync and documents. The rest moved to [LATER.md](LATER.md), and the design now centers on drivers.
- S21 removed device-only folders and the setting for how many copies must exist.
- S23 replaced the embedded Office editor for Word files. That editor may still be used for spreadsheets and slides later.
- S26 replaced "design the component system first". Arcane is not the base.

## Assumed

| # | Assumption |
| --- | --- |
| A1 | One central SQLite file, plus one per node that has things inside it. No PGlite. Postgres stays possible for the central one. |
| A2 | The command is `nbk`. |
| A3 | The client and driver kits get a permissive license, so other people's code can use them. |
| A4 | Content is named by SHA-256. |
| A5 | Commenting needs Write, since there is no level between Read and Write. |
| A6 | A key for a script can be held to some folders and to Read, and never has more than its avatar. What comes over MCP has no limits of its own (S52). |
| A7 | Whoever is Admin of the folder of an avatar that no person signs in to looks after it: they can connect to it, and so see what it sees. The sharing dialog names them. |
| A8 | Whoever runs the server can read what is stored on it, and every invite says so. Sealed folders come later. |
| A9 | Unfinished code goes only between one person's own computers, and picking it up takes a click. |
| A10 | Every kind of node with contents has a form on disk that other programs can open, such as `.ics` and `.eml`. |
| A11 | Office and Apple formats are previewed here and edited in their own apps for now. |
| A12 | One server holds one organization, and the first version is one server. |
| A13 | Radix sits underneath the components, decided at the break-apart step. |
| A14 | Syncing needs an account in the organization. A link can open and download in a browser. |
| A15 | The Git host starts with push, pull, browsing and pull requests. CI stays on GitHub through a mirror. *Workflows run here as well since round 6, see [COMPUTERS.md](COMPUTERS.md#workflows).* |
| A16 | Mac first, then Windows, then Linux. |
| A17 | The first server is one rented machine, with encrypted backups in a bucket from another company. |
| A18 | Driver actions that touch the outside world, such as restarting a server, need Admin. |
| A19 | Impersonating needs Admin on the whole organization, is logged as "Dana, as Sam", and Sam can see it. An AI can never do it, because a person has to be named for it. |
| A20 | Transferred things arrive as one folder, "From Sam", in the new person's folder. |
| A21 | The desktop shell is Tauri. |
| A22 | The contract is version 0 until files, records, repositories and tables have all been built on it. |
| A23 | SQLite comes in through `rusqlite`, compiled into our program, so nothing has to be installed. It is MIT and SQLite is public domain. |
| A24 | Storage is plain Rust that waits for the disk, with no async and no threads of its own. The server calls it from threads that are allowed to wait. |
| A25 | A save returns once the central database has heard of it, so saving and then listing shows it. That is two flushes, not one. If the second one fails the save still counts, and says so. |
| A26 | A node with its own file has two revisions, one for its place in the tree and one for what is inside. |
| A27 | A save is refused if anything in the node changed since it was based. Long work such as an import can ask to be refused only if a record it touches changed. |
| A28 | In totals, each record counts its own blobs in full. What only history still has is counted once per node, on its own line. |
| A29 | A runner that only updates its memo leaves no revision and no history. One that runs every minute would otherwise fill the disk. |
| A30 | IDs of nodes are lowercase letters, digits, dashes and underscores, because an ID is also the name of a file and some systems ignore letter case. Two nodes in the same place cannot have exactly the same name. Finer rules for names come with the tree. |
| A31 | A change can only mention blobs that were stored for it, or that the node already had. Knowing the name of another node's blob is not enough. |
| A32 | Request IDs and their answers are kept for good. They are small, and a device may be offline for months. |

| A40 | A channel is a node, and whoever has access to it is in it. A folder of channels works like a server in Discord. Any folder can also have a channel of its own. |
| A41 | Access cannot be changed without a connection, and neither can cutting off an AI. A change that arrives hours late is worse than an error. |
| A42 | "Only this folder" exists on folders, and not on repositories, inboxes or files. |
| A43 | The last Admin of something cannot step down. |
| A44 | Opening a user shows the account. Their folder is one press away. |
| A45 | Someone who manages avatars sees what an AI or a key of somebody can reach and what it did in shared folders, and nothing from the personal folder. The Admins of a folder see what was done in it. |
| A46 | A key that reaches everything and then loses one folder gets a list of folders in its place. New folders are closed to it. |
| A47 | A Markdown file stays the text people wrote. The editor hides the marks and shows the result, and never rewrites what nobody touched. |
| A48 | Web packages live in one pnpm workspace, with each version named once in `pnpm-workspace.yaml`. |
| A49 | GitHub runs the same checks as our own computers: Linux for every pull request, Linux and macOS for `main`. Nothing is blocked by them. |
| A50 | A file from outside is read in a process of its own that can open nothing and reach nothing, with at most 10 seconds, 512 MB of memory and 64 MB of answer. |
| A51 | A change is undone whole or not at all. It is skipped, and listed, if something it touched was changed since. Undo by an Admin may bring back what a driver's own rules would not let somebody else remove. |
| A52 | What an AI does as an avatar, that avatar did. So nobody is told of what an AI did as them. |
| A53 | People may answer for themselves with only Read: whether they come, a vote, a review. Reactions in a channel follow the channel's own rule. |
| A54 | People here without access can use an action such as "when is Dana free" or a form, once an Admin of that node switches it on. Off by default. |
| A55 | Somebody without an account is drawn as an empty ring with their address, and never with the face of a user who has the same name. |
| A56 | The text editor is built on CodeMirror 6, because it works on the text itself. ProseMirror, Tiptap and Lexical write the whole file anew on every save. |
| A57 | A link to a node in a Markdown file is an ordinary link: `[Launch brief](node:k29x)`. HTML in a Markdown file is shown as text and never run. |
| A58 | Git's own program does the serving, merging, history, blame and search, so the answers are the ones people get from their own Git. Our code reads commits, folders and files. The server needs Git installed. |
| A59 | Every app is built with Tauri 2, in a Cargo workspace of its own, with one phone plugin of ours. [APPS.md](APPS.md) has what was tried. This answers A21. |
| A60 | An avatar is Admin of its own folder, whoever is behind it. So an AI can share what it keeps there. |
| A61 | Moving a folder needs Admin of everything inside that is limited, because a move changes who gets in. |
| A62 | A path through a folder you cannot open always answers "no access", whether or not there is something behind it. |
| A63 | When two devices meet and one changed a field of something the other removed, the change wins and the thing comes back. Losing work is worse than seeing something twice. |
| A64 | Somebody without an account sees that this is node.black, and not whose. The organization's name appears once they sign in or open an invitation. |
| A65 | A browser stays signed in for 90 days, counted from signing in. An app stays signed in until somebody cuts it off. |
| A66 | A person who signed in before only gets a new invitation from an Admin of the whole organization, because that link lets whoever has it in. |
| A67 | The bytes of a file are read through the node or record that mentions them, never by their hash alone. Knowing a hash gives nothing. |
| A68 | Everything a person can do is one list of operations. HTTP has an address for each, such as `POST /v1/share`. The command line, MCP and the apps use the same list, so none of them can do more than another. |
| A69 | A file someone brings in stays that file, byte for byte. An `.ics` file does not turn into a calendar by itself, because a synced folder would then change under people's hands. Its page offers to make one from it. |
| A70 | Text has no "Edit" button. Whoever may change it types where they read, and it saves by itself. One person's saves less than ten minutes apart show as one mark in the history. Every save is still kept. |
| A71 | If two people change different lines of a text at once, both changes go in. If they change the same line, the second text becomes a file beside the first, until both edit it live. |
| A72 | Pictures from other servers in mail, Markdown and HTML are not loaded until somebody asks for them. Loading them tells those servers who is reading. |
| A73 | A direct message lives in the folder of whoever started it. If that person is removed, it goes to whoever gets their things, like their files and mail. |
| A74 | A channel only notifies you when you are called. A direct message always does. |
| A75 | AIs that answer each other in a channel pause after 6 messages in a row, longer each time, until a person writes. |
| A76 | A folder's activity, such as "Lee pushed 2 commits", is shown beside the talk from the log. It is never copied into the channel, where people could read about things they cannot open. |
| A77 | One button signs out all other browsers and devices. Keys for scripts and AIs stay connected, and the page lists them with one button to cut them all off. |
| A78 | A driver may say that a runner works beside actions, for things that take minutes, such as copying a repository to another host. What it changes is still saved like everything else. |
| A79 | Moving something gives nobody more access. With Write you can move it to where you have as much or less, and not to where you would be its Admin. Taking back your own move always works. |
| A80 | Results of formulas in a table are worked out each time and never stored, so they are never out of date. Sorting by one reads every row. |
| A81 | Rules in a table never look into other tables, because everyone who can open this one can read what they write. |
| A82 | In a table, the first date column is the one a calendar shows and the first person column is who a task is for, until somebody chooses others. |
| A83 | Several people edit one text without Yjs or Loro. The server puts all changes in one order and keeps nothing beside the file, so an AI, a script or another program can rewrite it at any time. The price: two people without any server cannot work on one text together. |
| A84 | A device that is signed out shows nothing until the same person signs in again, and keeps everything. A device that was cut off, or whose account was turned off, also removes the copies the server has. What was never sent is always set aside. In a real folder on disk, signing out only stops syncing. |
| A85 | A key or connection with Read changes nothing at all, not even what belongs to its owner, such as marking something as read. |
| A86 | What somebody connected to an avatar they look after stops when they are not its Admin any more. |
| A87 | Deleting something for good needs Admin of everything inside it. Putting it in the trash needs Write. |
| A88 | If something came from a folder you cannot open, you see its history and older versions only from the move on. |
| A89 | Folders can be at most 250 deep in each other. |
| A90 | The server does not run as root, because a file made to take over its reader could then reach the whole computer. `NBK_ALLOW_ROOT=1` is for containers that gave up that power. |
| A91 | Your version of something you may not open any more, or that others changed at the same time, stays on your device as a note until you put it somewhere. It is not copied to your own folder by itself. |
| A92 | What you type counts in the time zone of the device you use. What happens by itself, such as reminders, rules and quiet hours, uses the zone of your account. That follows your last device until you choose one. |
| A93 | Something you just changed is found by the search a moment later. What an AI opens as you does not count as used by you, and a notice it reads is still new to you. |
| A94 | On the first start of the desktop app your own folder is already chosen for syncing, unless it takes more than a quarter of the free space. |
| A95 | Only an Admin of the whole organization can let the server connect to private addresses, such as a mail server at home. Adding one asks for a passkey or a code, so neither an AI nor a stolen key can do it alone. |
| A96 | A password for another service only goes to the servers it was tried with when somebody typed it. Pointing an inbox at another server means typing it again. |
| A97 | In a table, Enter begins to change the cell you are on, and Enter again goes to the one below. |
| A98 | Whoever cannot open the top of the organization starts in their own folder. |
| A99 | Only what can be reached from the top has a path. Something shared from inside a closed folder is opened by its ID, so nobody learns the names of the folders around it. |
| A100 | Escape, or no name at all, while you name something new makes nothing. |
| A101 | Sorting by a column or hiding it changes that view for everybody, unless the view is "only for me". |
| A102 | A calendar that follows an address from outside is set up by its Admin, because the server fetches it and everybody there sees it. |
| A103 | If a device was away and removes something that somebody changed meanwhile, the thing stays. The same rule as A63, now also for one request that comes late. |
| A104 | The folder of the server is closed to other accounts on that computer when `nbk` makes it. One that is already there keeps its rights, and `nbk serve` says so if others can get in. |
| A105 | A letter or an answer to an invitation always carries the name of whoever wrote it, also when a device sends the record itself. |
| A106 | Every new Markdown file is a note. One that was there before stays a plain file, and is not in the Notes app. |
| A107 | The file of a note is named after its title, until somebody gives it another name. |
| A108 | An app for one job has no tray, no syncing and no notices on a computer. The main app does that for all of them. |
| A109 | In the phone and desktop apps, the page never talks to the server. The Rust part does, and keeps the key where a page cannot read it. |
| A110 | Git and calendar apps get in with a key made for that one app, never with what a person signs in with. A closed repository and one that does not exist get the same answer. |
| A111 | There is one address for MCP. Whoever lets a program in picks the avatar on that page, and the key says which one it is. A key for a script does not open it. |
| A112 | An automation acts for whoever turned it on, with Write at most and only in the places it names, and only while it is exactly what they turned on. Whoever changes it has to turn it on again, with their own access. An avatar can be chosen instead, for one that should outlive a person. |
| A113 | Every import makes one new folder, and undo puts that folder in the trash. Private channels and direct messages are left out unless somebody asks for them, and then go into a closed folder of their own. |
| A114 | What was brought in from another service shows the name of whoever wrote it there. It never counts as written by an account here, also if the address fits. |
| A115 | A pull request only runs the checks of the side it changes, Rust or the web. `main` runs both. |
| A116 | A message, an event or a row as it was before a change is only for whoever wrote it that way, and for whoever changed it. An Admin can take the change back in the open, and cannot read it in silence. The versions of a file are for everybody who can open it. |
| A117 | Taking something back needs the same level as doing it. What only an Admin may do, only an Admin can undo. |
| A118 | Removing somebody gives nobody their Admin rights. Whoever gets their things gets the things. |
| A119 | A program that does several actions in one step cannot use that for what reaches other people, such as sharing or sending mail. |
| A120 | "Delete for good" asks first. Everything else that is taken away can be brought back, and does not ask. |
| A121 | Somebody who cannot open the top begins at "Shared with me". |
| A122 | "Add" has Note, and no longer Document. A Word file is made by bringing one in. |
| A123 | Changing a signed Word file takes the signature out, because it would be wrong from then on. The app says so. |
| A124 | A new branch with a protected name has to start from a commit that is protected already. |
| A125 | An automation only stops when somebody changes what it does. Another name or another place in the list does not stop it. |
| A126 | Our checks run on our own machine only, never on machines of GitHub, and never for a pull request from a fork. Builds for Mac, Windows and phones are made by hand until that changes. |
| A127 | At most five of our jobs run on our machine at once: two for Rust, one for the web, two that somebody started by hand. The others wait in line on GitHub. A draft pull request runs no checks. |
| A128 | An action of a driver may look around in other nodes if it says so. It sees what whoever uses it can open, only replies to them, and nothing of it is kept. |
| A130 | A link for anybody has no password. S53 ends them everywhere, and the key in the address cannot be guessed. Whoever wants to close a link ends it. |
| A131 | What somebody chose for themselves is kept by name with their account. For each name the later choice stays, by when it was made and not by when it arrived. Whoever acts as somebody sees and changes it as they would. An AI that was given some folders does neither, and one with Read only looks. |
| A132 | A mistake in the settings file of a computer closes everything on it until the mistake is gone. |
| A133 | Which program stands for a computer is a key, made on that computer, and never a name. A code lets one in, for 15 minutes and once. A computer that joins later at the same node takes the place of the first. |
| A134 | A computer that just joined gives everything to whoever made the code, and only jobs in containers to everybody else with Write. Its owner changes that in a file on it. |
| A135 | The line between a computer and its server is encrypted by itself, also inside TLS, because many servers are at home without a certificate. |
| A136 | Who used a computer for what is shown to whoever has Write there. Read sees that it exists, whether it is there, its system, its tags and what it allows. |
| A137 | A notice belongs to the app for the kind of node it happened in. So a comment on a calendar event is told by Calendar and opens at the event, and one on a row of a table is told by Tables. The main app has all of them. Who asks for access stays in the main app alone, whatever they want to open, and so does what somebody cannot open any more. |
| A138 | In an app for one job on a phone, the search, the bell and the account stand at the top right of the first page, and what people add floats at the bottom right. In Mail and Notes the list has a field for searching, so there is no button for it. The account opens a small menu with "What you hear about" and the trash. |
| A139 | There, the arrow goes to the list if that is behind the page, over whatever else was opened in the app since. From a search or a notice it leads back to that first. |
| A140 | The number on the icon of such an app is the one of its bell. The main app has none, because it stays as it is. |
| A141 | Pulling the first page of such an app looks again, and in Mail it asks the mail servers. In Chat a swipe reads or makes quiet, and in Calendar it goes to the next day. |
| A142 | The trash of such an app has the things it is about, with a way to everything. |
| A143 | A log is only read in its viewer. "Show how it is written" opens it as text, to change it. Whether long lines wrap is remembered on the device. |
| A144 | In a log two lines count as the same if only the time differs, and only where that time stands at the start of a line, in the brackets of a web server, or under a name such as `time`. A time anywhere else is part of what the line says. |
| A145 | A log that was replaced while somebody follows its end shows the new one at once. While they read further up, the old one stays until they ask for the new one. |
| A146 | An archive is only looked at. Nothing in it can be changed, moved or added, and a file in it can be downloaded by itself. |
| A147 | A path in an archive with more than 200 folders or 4,096 letters is left out, and the page says that something is missing. |
| A148 | `nbk serve` only answers as a name server if somebody starts it with `--dns`. It opens no port by itself. |
| A149 | There is one of each domain in an organization. Whoever wants to make a second one hears that there is one already, and not where. Everybody can find that out by asking our name server. |
| A150 | A server at home gets a second name server that fetches the domain from it, with a key both know. Setting that up needs Admin, because the key opens all of the records. |
| A151 | The records of a domain need Write, like everything in a folder. What is probably a mistake is said and saved all the same. Only what cannot be sent at all is refused. |
| A152 | Nobody outside is asked about a domain by itself: not its registry, and not the name servers of the world. Somebody presses a button, or switches the weekly question on. |
| A153 | Notices that a domain runs out go to its Admins, not to everybody who can open it. |
| A154 | Domains have no app of their own in the sidebar, because most people have one or two. They are found in the tree and by searching. |
| A155 | Only a link that leads to a form itself takes answers. One to a folder it is in shows that it is there and nothing else, because whoever shared the folder did not decide that. |
| A156 | Whoever sent an answer can change it for an hour, with an account as well. After that nobody changes it, also not an Admin. Write deletes it. |
| A157 | Whoever made a form hears of new answers until they switch that off. Everybody else does once they switch it on. After 20 answers from strangers in an hour, nobody is told about each one. |
| A158 | After ten wrong codes of an authenticator app from strangers, one is not enough any more on a new computer: it takes two in a row. A wait would let a stranger lock somebody out, and without any limit a six-digit code can be guessed. |
| A159 | Whoever runs the server can let anybody back in from the terminal, with `nbk serve --let-in <name>`. They can read everything on it anyway (A8), and the only Admin would otherwise lose the organization with their devices. |
| A160 | Ten codes to keep, of 80 bits each. They let somebody in and do not count as a way in that lasts, so nobody can remove their last passkey or app and live on codes. |
| A161 | Saying yes to a device beside you needs a passkey or a code from the last ten minutes. A phone that lies around unlocked would otherwise sign in whoever finds it, for good. |
| A162 | The codes of the demo work as often as somebody likes, and it never asks twice whether it is still you. A server that is no demo has neither. |
| A163 | While somebody acts as someone else, they cannot open what asks for proof, such as a vault. Only the person can show that they are the person. |
| A164 | From one address, strangers can send 120 answers, 200 files and 1 GB in an hour, and no file above 25 MB. |
| A165 | What a stranger does is in the history as "Somebody with a link", and never in the name of whoever made it. |
| A166 | Going from one value to its place in the code is not a choice for the format. Only the button is. |
| A167 | In YAML, `yes`, `no`, `on` and `off` without quotes are a switch, because many programs read them that way. The word that was there decides whether the new one is `no`, `Off` or `FALSE`. A text that anybody could read as something else is always put in quotes. |
| A168 | Whoever takes something out of a list also takes out the comment behind it on the same line. Comments above it stay. |
| A169 | `.json`, `.jsonc` and `.json5` are one format for the choice between values and code, as `.yml` and `.yaml` are. Of the files without a fixed way to write them only `.ini` opens as values, not `.cfg` and `.conf`. |
| A170 | An AI, a script and an automation can use a vault that does not ask, with the access they have, and nothing in one that does: not opening, and not adding either. S52 says that MCP can do what the avatar can, but a vault asks for the person and not for the avatar. Whoever wants an AI to read variables makes a vault that does not ask. |
| A171 | A copy of a picture for a browser that cannot draw it is at most 3,200 pixels on a side. Whoever wants every pixel downloads the original. |
| A172 | Files of cameras show the finished picture the camera put inside. We do not develop what the sensor saw. |
| A173 | A copy of a film is only made when somebody presses for it, because it takes the server minutes. Read is enough, since nothing changes. |
| A174 | Mail for our own domains is built on libraries, in place of running Stalwart beside us. One program, one computer, one backup. [Why](MAIL.md#why-not-a-mail-server-beside-us). |
| A175 | Whoever can write in a domain gives out its addresses. Which server its mail goes through is for Admins, because that one sees all of it. |
| A176 | Of two nodes with the same domain, the one that was made first has it. Otherwise anybody could take the mail of others. |
| A177 | Mail that somebody only claims to have sent goes to spam and says why. It is refused only if their domain asks for that. |
| A178 | One inbox with an address of our own may write to 500 people a day. The domain can say another number. |
| A179 | An address of our own tries for four days. After four hours whoever wrote it is told that it takes long. |
| A180 | Junk is learned by each inbox alone, from what its people move. No list of others is asked, because those would see who writes to us. |
| A181 | We stay on `mail-auth` 0.13.3 until our compiler is 1.98 or newer, and close in front of it what later versions fixed: signatures that leave out the sender, SHA-1, and thousands of signatures in one letter. |
| A182 | What an automation does counts as done by itself, and not by the person it acts for. So they hear of it, it is signed "Dana, through Mail to bugs", and a mail it writes waits until somebody sends it. That stays so when there is no difference between a user and an AI any more (S52). |
| A183 | An automation can only be turned on by itself, never as one of several actions in a step, and whoever does says which version they have seen. If one person turns it on and another off in the same moment, the later one counts. |
| A184 | A small app can use tables, calendars, notes, channels, files, folders and repositories, and nothing else, whoever agrees. A new kind is closed to apps until somebody decides otherwise, such as vaults and computers. |
| A185 | Above every small app a line says who wrote it, and never to type a code for signing in there. The app cannot reach that line. |
| A186 | An app changes something only within ten seconds after a press, at most 20 times for one press. It cannot write web or mail addresses, or have guests in an event. If somebody else changes it, it goes on running with a line at the top, and asks again only if it wants more places. |
| A187 | An automation that was thrown away is off when somebody takes it out of the trash, also with the folder it is in, and also if the same person does. One that was changed and changed back is off as well. Whoever had it on is told, and turns it on again. |
| A188 | An automation follows a link only if whoever turned it on named that link. Somebody could put one where new things are written to, and have something changed that they can only read. |
| A189 | What arrives calls nobody. `@everyone`, or the name of somebody, out of a letter or a row stays a word when an automation passes it on. What is written in the step itself still calls people. |
| A190 | A run says no numbers from the places it worked in, because whoever can open the automation may not open those. |
| A191 | Whoever runs an avatar does not hear of what it opened that is closed to them, not even that there was something. Others may have given it that. |
| A192 | A press counts for a small app only if it was in the app. An app cannot take the keys from the page around it, cannot call everyone in a channel, and is stopped if it says more than 1,000 things in a second. |
| A193 | What somebody has seen in a folder on another server is an ordinary node, and what nobody has come to is not in the tree. [ELSEWHERE.md](ELSEWHERE.md) says why, and what the other way would have cost. |
| A194 | A change in such a folder is confirmed when it is safe here, and goes over right after. It is not lost if the other server is gone, and the file says that it is on its way. |
| A195 | If a file was changed on both sides, theirs keeps the name and ours stands beside it, because other programs over there may rely on that name. |
| A196 | Of what is replaced or removed over there, copies are kept here, 1,024 MB for each connected folder unless an Admin chooses. What is larger cannot go to the trash. An Admin can delete it for good, and writing over it is allowed. |
| A197 | Words inside files on another server are only searched if an Admin of the folder says so, because reading them can cost money. Names always are. |
| A198 | Letting go of a connection never removes anything over there. |
| A199 | Two letters with the same Message-ID (or, lacking one, the same date, sender and subject) but a different body or different headers are kept apart, not merged. So a letter sent ahead with a copied ID cannot take the place of the real one, and a real one that was passed on into spam before its sender brought it is brought back to the inbox when it arrives for real. |
| A200 | A letter that comes to the mail door in the name of one of our own domains, and that nothing aligned (SPF or DKIM) proves, goes to spam, even if that domain says nothing about its mail. People here never write to each other through that door, so a name from here at the door has to be proven. A relay that legitimately uses such a name without a signature lands in spam; whoever gets it moves it back, and the inbox learns. |
| A201 | When the check of the sender's domain cannot be carried out — a temporary or permanent DNS error, such as the one a malformed `From` (a trailing dot, a space) causes — a letter that is otherwise unproven goes to spam, the same as one that failed the check. |
| A202 | What changes one value in a file with settings is written once, in Rust, and runs in the server and in the browser, there as WebAssembly. Two versions of it would disagree one day about what is safe. The price: building the web app needs `rustup target add wasm32-unknown-unknown`. |
| A203 | After every such change the file is read again and compared before anything is written. If any other value would be another one, nothing happens, and the page leads to the code. |
| A204 | A file is taken for one with variables if it is called `.env`, `.env.` and anything without a known ending, or `something.env`. `.envrc` is a program and stays code. |
| A205 | A vault that is encrypted end to end always asks who somebody is. The server cannot see whether there are only variables in it. |
| A206 | A vault that asks goes on asking. No action stops it, and taking back the step that started it does not either. |
| A207 | Reading needs proof as well as Read, and so does every change, because whoever changes the address or the password of an entry can lead others astray. |
| A208 | Everybody has one key for all encrypted vaults, not one for each device. A new device gets it from a passkey, or from another device after comparing two codes. Whoever loses it everywhere gets a new one, and has to be let in again. |
| A209 | Access to an encrypted vault is given in two steps: sharing, and then "Let in" by somebody with Write who can open it. Nothing does the second by itself, because a server could name anybody. |
| A210 | A new key for an encrypted vault is made when somebody saves something after a person lost access, and not at the moment they lose it. What was there before is not encrypted anew, because they could read it anyway. |
| A211 | What the server keeps of an ordinary vault is sealed with the key that passwords for other services are sealed with. So the same piece of paper that opens a backup also brings vaults back. |
| A212 | The log of who opened what says which entry was shown, copied or exported, by its ID, and its Admins see it with names while the vault is open. The activity that everybody reads says only that something was changed. |
| A213 | An encrypted vault can be made without saving its file. The offer comes once, and is in its menu later. |
| A214 | A job belongs to a node, such as a folder, a computer or a repository, and not to a queue that somebody has to make first. Read there sees it with its output, Write starts and stops it. |
| A215 | A job runs for whoever started it, on computers where they have Write. A computer in somebody's own folder only takes jobs from that folder, or that name it, because what runs after a push may be written by somebody else. |
| A216 | A job is tried once unless it says otherwise. A computer that went away counts as a try. |
| A217 | A computer ends its jobs when it has not heard of the server for a minute, and the server gives them to another one after a minute and a half. So a job never runs twice at once, and one that was cut off waits that long. |
| A218 | Jobs and what they printed are not in the backups, and are kept for 90 days. |
| A219 | Light, dark and high contrast go with the account, like the hues. "System" is what holds at first and follows each device. |
| A220 | Whoever is not signed in gets the plain colors: signing in, an invitation, a code, and a link for anybody. The colors of an organization would say whose it is, for the reason in A64, and those of the last account are nobody else's business. |
| A221 | People choose a hue and how much of it, and never how light a color is. That is worked out, so that nobody can make a page they cannot read. |
| A222 | In high contrast, menus and windows have a thin edge. Everywhere else nothing has one. |
| A223 | A folder that somebody only came through on the way to something in it is not in Recent. One they went back to is. |
| A224 | Direct messages count as places, like channels. Accounts do not. |
| A225 | Whoever can open a place may see that it was given to somebody. The Share window of that place says the same. |
| A226 | Pinned and Recent are in the sidebar of the main app only, and not in an app for one job. |
| A227 | Recent is where somebody went, not what was read for them. What a chat shows, what is kept on a device and what a program reads comes after all of the places. |
| A228 | The protocols for folders on another server are small clients of our own and not OpenDAL, because that one opens its own connections and has to be given the real passwords. [ELSEWHERE.md](ELSEWHERE.md#why-not-opendal) weighs them. |
| A229 | Whoever can open a connected folder uses it with the one account that was typed in when it was connected. Who may open which folder in it is decided here. |
| A230 | A checkout follows the server by itself only where nothing can get lost: the branch somebody is on moves forward if it is behind, has no commit of its own, and no file is changed. Everything else waits for them. |
| A231 | What was not pushed goes to the unfinished work of its owner about a minute later, up to 200 MB, without a question. It is only for them, and what Git ignores stays on the computer. |
| A232 | A checkout only leaves a computer if the server has everything in it. One file that Git ignores, one stash, or one commit that somebody threw away keeps all of it there. |
| A233 | Deleting a checkout by hand is only about that computer. The repository stays, and the checkout comes back when somebody asks for it in the tray. |
| A234 | Whoever signs out has not cut off their computer, although the server ends the key in the same way. The app stops its engine first and tells the server last. |
| A235 | A terminal that nobody looks at stays for a day, and for 10 minutes if the computer hears nothing of the server. |
| A236 | What somebody leaves running on purpose goes on after they type `exit`, as with SSH. Being cut off ends that as well. |
| A237 | Whoever joins a computer gets all of the account in a terminal. From others in its settings, the key of the computer is hidden, and then they have no `sudo`. |
| A238 | A terminal belongs to one avatar. Nobody else can look at it or take it, also not an Admin, who can only end it. |
| A239 | Joining a call needs Read, and starting one needs Write, because speaking in a channel does. So whoever may only read a channel can still talk in a call there. |
| A240 | Six people is the most in a call, since everybody sends to everybody else. Somebody is in one call, with one screen. |
| A241 | Joining a call turns the microphone on and leaves the camera off. A second call rings without a sound, and answering it leaves the first. |
| A242 | No server of somebody else is ever asked for an address. So people in different networks need our relay, which is off until whoever runs the server turns it on. |
| A243 | `nbk serve` also listens for Git over SSH, at the same address on port 4722, and goes on without it if that is taken. `--no-ssh` turns it off. |
| A244 | An SSH key is one of the keys of an account, with a level and folders, for Git and scripts. It gets Write unless somebody says otherwise, and is never a way in for an AI, which is MCP (S52). |
| A245 | A relation that Notion wrote down in both tables becomes one relation with two sides, if both say exactly the same. Otherwise each side is a column of its own. |
| A246 | A row of a Notion table and its page belong together by name, and by their values if several rows have that name. A page that fits no row stays a note beside the table, so nothing is put in the wrong place without a trace. |
| A247 | An archive whose files share the same bytes is refused whole. No program packs like that, and 10 MB of it can fill 280 TB. |
| A248 | Something that is brought here from elsewhere can keep the day it was last changed. Lists and sorting use that day, and the history says when it really came and who brought it. A day in the future becomes now. |
| A249 | All conversations of Google Chat are closed ones, also spaces, because the file does not say who could read them. They come along only if somebody asks, and then only for them. |
| A250 | A photo of Google Photos is one file, in the folder of its year. An album is a folder of links to those. |
| A251 | The files of one Takeout belong together if they are in one folder and their names say so. Nobody has to choose them one by one. |
| A252 | The mail of a Takeout always goes into a folder that only whoever imports can open, also if the rest goes somewhere that others see. It is on from the start, because it is what most people come for. |
| A253 | A server whose disk is gone goes on answering, and tells everybody that the disk is not answering. It does not end, because then nobody would hear why. Once the disk is back, `nbk serve` starts itself again in its own place, with the same arguments. |
| A254 | The databases of a server are open for that one program and nobody else, also not for looking. In return, a disk that goes away is an error and not the end of the program. |
| A255 | A backup made while its source or its place went away is no backup, even if most of it was copied. It is tried again five minutes later. |
| A256 | On the screen, conflicts of a pull request are solved on its own branch, and never while merging. Whoever approves it sees the result first. Whoever has Write can do it. If anybody pushes to either branch meanwhile, nothing is saved, what was chosen for places that stayed the same is kept, and the rest is asked again. |
| A257 | What was deleted for good in a connected folder while its server was away goes without the files that were written there afterwards. |
| A258 | A new key of an encrypted vault can be taken back as long as nothing was saved with it. Before, nobody could, and somebody with Write could close the vault for everybody, for good. This changes nothing about who is shut out: the next app that saves something looks again. |
| A259 | An AI, a script and an automation cannot take anything back in a vault that asks (A170, A207). A person still can without proof. The core asks the driver about this for whatever is closed, also for an Admin. |
| A260 | `nbk worker` says at its start if its folder or its settings file can be changed by others on that computer, who could then open it to themselves. It does not refuse to run, because that is the owner's to decide. |
| A261 | The end button of one terminal ends that terminal and what it started, and leaves the person's other terminals alone. Losing access, being cut off, and `end_use` end every terminal of that person on the computer, and what they left running in ones that are over. |
| A262 | The codes to compare keys have twelve letters and not eight. A server knows the public key of a person long before somebody compares it, and forty bits are an afternoon for a graphics card. |
| A263 | If anything in a connected folder is limited, a path that nobody has seen yet is found in the list of its folder, and not by asking the server for the name. That can take a moment in a long folder. |
| A264 | A screen is told as what is different, as PNG and JPEG that Rust libraries make, over the line that is there already. No video codec and no WebRTC. The numbers are in [COMPUTERS.md](COMPUTERS.md#how-a-picture-gets-across). |
| A265 | Nobody sees a screen without a bar on it that names them. If somebody there presses `End it`, nobody gets that screen for a minute. |
| A266 | What was in the clipboard before somebody looked never goes to them. |
| A267 | An AI may look at a screen and use it like a person with the same access. The settings of the computer say who, and there is no word of its own for AIs. |
| A268 | Files on a computer are no nodes. They have no history, comments or place in the search, and what is on a computer and in the tree is copied and never moved into each other. |
| A269 | What goes into the trash of a computer is in the trash of its own system. Nobody can undo it from here. |
| A270 | A server that lost its disk opens no database on it again, also when the disk is back. Until it has started itself again, a second later, it answers with an error and not with something that may be wrong. |
| A281 | Nothing in the workflows of a repository runs until an Admin of it turns them on. A project from GitHub may publish something, and must not do that twice. |
| A282 | A run belongs to whoever caused it, and runs with their access. Read starts nothing. Pressing "Run again" makes it yours, and that is how somebody approves one. |
| A283 | A secret for workflows says which branches it is for. Left out, that is the main one, so a pull request gets none. GitHub gives every secret to every branch. |
| A284 | `pull_request_target` gets no secrets and a key that only reads, whatever its file says. At GitHub it gets both. |
| A285 | Text that somebody else wrote, such as the title of a pull request, never becomes a part of a script. In `bash` and `sh` it is put in a variable. In other shells the step stops if there are signs in it that could be obeyed. |
| A286 | Steps from GitHub are pinned to a commit the first time, and stay there until an Admin presses "Update". The server gets them, and only if an Admin allowed it for the repository. Checking out works without that. |
| A287 | `ubuntu-latest` is a container here, in an image that imitates the machines of GitHub, made by catthehacker. An Admin can name another one. |
| A288 | The checks of a pull request run on its newest commit, and not on what merging it would give. A job that was left out because one before it failed counts as failed, where GitHub counts it as passed. |
| A289 | What a job pushes with its key starts no other run, as at GitHub. |
| A290 | Our own workflows are in `.node.black/workflows`, written the same way, for those that should not run at GitHub. |
| A291 | For a repository at GitHub, this computer runs GitHub's own program in a container, with a token that the owner of the repository types in. We do not speak their protocol, which is not described anywhere and changes. |
| A292 | What somebody types to start a workflow by hand is a text of somebody else, like a title. Everybody with Write can press that button for the main branch, whose secrets a pull request never gets. At GitHub it becomes a part of the script. |
| A293 | A schedule belongs to whoever last changed the file that it is in, and not only its times. It would otherwise run for one person what another one wrote. |
| A294 | Something ready-made for a step cannot ask for secrets. It gets those that the step hands to it. |
| A295 | A check that somebody reported by hand does not count while a job of that name waits to begin for the same commit. |
| A296 | The bar on a screen has the handle behind the name, unless they are the same, because everybody chooses their own name. |
| A297 | Variables for workflows are set by an Admin, like secrets. They can say on which computer a job of the main branch runs. |
| A298 | Computers in the same network pass files to each other by themselves, and that can be turned off on each and by an Admin for all. It is on at first, because it only listens while another computer of the same organization is there, and gives nothing to anybody the server does not name. |
| A299 | They find each other through our own server and not with mDNS. That needs a private address and nothing else, tells nobody in a café that there is a node.black, and the server has to say who may have what anyway. So two computers without a connection to the server pass nothing on, because then nobody could say whether they still may. |
| A300 | Only computers in the same network, by their addresses, are told of each other. Two parts of an office with a router in between use the server. |
| A301 | Somebody who loses access while a file comes from another computer gets nothing more within a second. A download from the server that has begun goes on to its end, as before. |
| A302 | A file comes from one computer at a time. Ten that want the same line up behind each other, which is as fast in a network and much simpler than collecting pieces from all of them. |
| A303 | The one exception: if somebody may have lost access to something since the backup, what only a device has stays there until a person says that it may go back. One yes for all of it, on that device. |
| A304 | An organization from before files were encrypted is switched over by the server itself, at its first start and without asking. S6 settled that everything is encrypted, and nobody would type a command they never heard of. `nbk seal` is for one whose server does not run. |
| A305 | The key of an organization is in its own folder unless somebody moves it. That does not help against a stolen computer, and we say so where the key is shown. Asking for a key or a password at every start would mean that a server does not come back by itself after losing power. |
| A306 | The key is only shown in a terminal on the server, never in the app, over the API or to an AI. The app says where it is and what to type. |
| A307 | Databases, the search index and repositories stay unencrypted for now, and Settings, the docs and [KNOWN.md](KNOWN.md) say what that means. Encrypting them means another SQLite. |
| A308 | A server that was put back from a backup is right about names, places and access. What devices know better about contents goes beside it as `plan (before the restore).md`, and what it lacks is made again with the same ID. Nobody is asked. |
| A309 | An AI that was connected with limits before S52 does not come in any more and has to be connected again. It would otherwise have more than somebody once chose. A demo from before has to be made again. |
| A310 | What somebody asked for ends with the way in they asked through: a job, a terminal, an automation, a message for later, a call. That is so when it is cut off, taken off, moved or replaced, and it is not done for whoever signs in to that avatar later. An automation goes on if the same person comes back. |
| A311 | A link for anybody that an AI or a script made ends with that. Otherwise whoever had taken over an AI could make a link to everything and go on looking after it was cut off. A link that a person made stays with the avatar. |
| A312 | A computer that gives something to a name in `settings.toml` means the person who signed in to that avatar when it first saw the name. Whoever comes to the avatar later is refused until somebody writes the ID of the avatar there. Otherwise a new person would have a shell on the laptop of the one who left. |
| A313 | An encrypted vault gets a new key once somebody else signs in to an avatar that had it, or nobody does, and always when a different key of the same avatar is let in. The key does not go along to another avatar, and the app says so before. |
| A314 | What somebody chose for themselves is forgotten when another person signs in to the avatar: colors, pins, and the keys for vaults that only the passkeys of the one before open. |
| A315 | The folder, the operations and the screens say avatar. In answers and records the field is still called `user`. Another word there would change every driver and give nobody anything. |
| A316 | Anybody makes avatars. Whoever makes one looks after it. Otherwise "make another avatar" would mean asking an Admin each time. Letting a person in to one still takes managing avatars. |
| A317 | About the ways in to an avatar decides whoever signs in to it, and nobody else, also not whoever runs everything. Where no person signs in, whoever looks after it decides. |
| A318 | A second AI for the same avatar replaces the first, after the page said so. To refuse it would send people to another page to cut off the first one. |
| A319 | When a person signs in to an avatar that nobody signed in to, it is theirs alone. Everything that was connected, linked or shared in its folder before ends. Whoever had it before could have left a way in for themselves. |
| A320 | Connecting something, letting it back in, giving a key more, inviting somebody and moving a way in ask for a passkey or a code from the last ten minutes. An AI may do anything else its avatar may, and cannot make more of itself, so it is out once it is cut off. |
| A321 | Whoever moves to another avatar looks after the one they left. Others who were Admin of its folder keep Write there. Otherwise they would suddenly be able to act as somebody they never were. |
| A322 | "Cut off" can be taken back, and "Take off" cannot. Cutting off never asks for anything. |
| A323 | An AI can do everything its avatar can, except what takes a passkey, and acting as somebody else, because a person has to be named for that. So it can also make a link for anybody and join a call, which it could not before S52. Beside a person it does two things less by itself: what it looked at does not count as seen, and running into a closed folder asks nobody for access. |
| A324 | An invitation ends with whoever made it: when they are removed, turned off, leave their avatar, or do not manage avatars any more. Otherwise somebody could keep the link and come in after they were let go. |
| A325 | What somebody connected to an avatar they look after ends when another person signs in to their own. It is what removing them does already. If the same person comes back, it goes on. |
| A326 | Managing avatars is not enough to let somebody in to an avatar with something in its folder, unless one is Admin there. Otherwise whoever manages avatars could read what is in any that nobody signs in to. An empty one is as before. |
| A327 | A person hears when an Admin makes a link that signs somebody in as them, as they do when somebody acts as them. |
| A328 | What is in an avatar counts for the room of whoever made it, as long as nobody signs in to it, also through several of them. A limit would mean nothing if everybody could make another avatar. |
| A329 | "New task" begins with the list that somebody used last, and before that with one that has a column for a date, because people type "tomorrow". Before, it was whichever table changed last, and the word stayed in the name of a bug. |
| A330 | Where backups go can also be chosen in Settings, over HTTP and over MCP, and no longer only on the computer that runs the server. It takes an Admin of everything who has just shown that it is them, as for servers in a private network. What leaves is encrypted with a key that no screen shows. |
| A331 | A server that was chosen for backups may be in a private network without being on that list, and only for backups. |
| A332 | The address of a backup is one line, such as `sftp://sam@nas.home/srv/backup`, and never has a password in it. It is what somebody writes down beside the key, and `nbk restore` takes it. |
| A333 | The password for a place is not in any backup, and is not brought back by restoring. Whoever restores types it, or makes a new one at the provider. |
| A334 | Somewhere else, a file that nothing needs is removed a day after that was first seen, and not at once. |
| A335 | A key that cannot remove anything is a choice and no error. Nobody gets a notice because old states stay. |
| A336 | Backups do not go to WebDAV or FTP. |
| A337 | The address of something in the tree begins with the name of the organization: `/tidewater/company/harbor.png`. Without a word there, a folder called `apps` or `notices` would have the address of a page. `/at/company/harbor.png` leads to the same place, and so does `/company/harbor.png`, as the panel shows it. After the organization got another name, addresses with the old one still work. One that is called like a page, such as Notices, has `/at`. |
| A338 | A page that was open while the server was updated asks for parts that are gone. It loads the new version by itself, once, and not during a call. |
| A339 | At the bottom of the sidebar stands who is signed in, which leads to their page, and the bell with its number. Search and the organization stay at the top. Without a connection it says "Offline" under the name. In an app for one job only Search stays at the top, because what is below the app can be a lot. |
| A340 | What stands beside a page can be from 280 to 520 pixels wide, and a list with a bar of its own from 220 to 380. The page keeps at least 532 pixels, as before. The width is kept for the device and not for the account, because it is about a screen. |
| A341 | The browser does not show the address of a link that leads to a place in the app. It does for links in notes, messages, comments, mail and embeds, and for all that leave the app, because there somebody has to see where they would end up. |
| A342 | A color, an emoji and a picture belong to the node and not to whoever looks, and changing them takes Write. They are one thing for undo: what somebody chose since stays, and the older change is skipped. |
| A343 | Eight colors to press, any other in the dialog. They are the ones of labels and calendars. A color that is chosen has 3 to 1 to whatever is behind it, so orange and yellow are darker in the light than one might paint them. |
| A344 | A folder is full exactly if a list of it would have something for whoever looks. Something closed to them stands in that list with its name, so such a folder is full. With a link for anybody it does not, and there the folder is empty. |
| A345 | A folder of which nobody knows whether it is empty is drawn full: on another server before somebody looked, and in a repository or an archive. |
| A346 | A picture stands in place of an icon with round corners and not as a circle, because what is round is a person. On a folder it is on the front, and at the size of a list at the corner. |
| A347 | An emoji or a picture that somebody chose for a file takes the place of its thumbnail. A color alone does not, and is a line around it. |
| A348 | A calendar has one color, for everybody. The setting of its own is gone, and so is a color only for oneself. Choosing one in Apple's Calendar changes it for everybody, if one has Write, and is refused otherwise. A calendar without one gets a color by itself in the app, as before. |
| A349 | An avatar cannot be customized. Its picture is the one everybody sees beside its name. |
| A350 | What is inside a folder on another server can be customized like anything else (S69). It is kept here, and the other server does not hear of it. |
| A342 | The bar of a page is over what scrolls and not in it, so only the contents bounce, on phones too. Nothing bounces where names of columns, hours or days have to stay in sight, and on the first page of an app for one job, where pulling looks again. |
| A343 | Going to another week or month in the calendar jumps there, and its events come in like on any other page. It glided there before. Scrolling by hand is as it was. |
| A344 | A wait shows three small dots after half a second, and no gray shapes of what is coming. |
| A345 | The code of the pages comes one by one while nothing else goes on, a second after the app has started, so the first visit to a page is as quick as the next. The editor is part of that and comes last. |
| A346 | The Vaults app opens what the server gives out without asking, which is what only holds variables, or everything within the minute after somebody showed who they are. "Who looked" says so for each. One proof opens all that are closed. Words typed into its search go when a vault locks. It does not offer to look everywhere with them, because that would put them into an address. |
| A347 | Vaults as an app for one job takes nothing from the share sheet. Holding its icon offers a new sign-in. |
| A348 | An app opens up below itself in the sidebar while somebody is in it, and only that one. There is no arrow for looking into one without going there: pressing the app is one press too, shows all of them together, and it would have to ask the server for apps that nobody opened. It takes 360 ms on our curve, height and fade together, and closing is the same backward. That is how Prism does it. |
| A349 | Calendar, Mail, Vaults and Computers show all of theirs, by name. Code and Tables show those of lately, which keep their places while somebody goes from one to the next. Calendar leaves out tables with dates: they are between the events, and have an app. With only one in the app, nothing opens up. |
| A350 | Pressing one stays in the app, and so does everything inside it: `/apps/code?open=…`. From the tree, the same repository is still a place in the tree. The other way would leave the app with the first press, and close it. |
| A351 | One calendar alone shows what is in it also if it is hidden among the others. The week stays when somebody goes to another one or back to all. In Mail the part of the mailbox stays, and a folder does not, because it is only in one inbox. On a phone, a link to a calendar shows all of them, as before. |
| A352 | Space opens a quick look at what is highlighted, in the tree, search, Shared with me, the trash, archives, repositories, and the files in a message. It has a frame of its own and is no copy of the page. Space, Escape, a press beside it, the cross and Back close it. |
| A353 | A quick look is no step in the history and has no address. A link in it, and Open, take its place: Back from there leads to the list. Loading the page again closes it. |
| A354 | A quick look at a file, a note or any text counts as opening it after two seconds, for Recent and for the faces of who is there, because it shows the same as the page. Everything else only shows a part, so looking at it never counts. In the log of who opened what, reading is reading, as everywhere. |
| A355 | Only text can be changed in a quick look. Tables, calendars, repositories and forms are there to look at. |
| A356 | Looking at an inbox or a channel marks nothing as read, and no letter is opened. A press on one goes to its page, which does. |
| A357 | Films and sounds begin by themselves in a quick look, as on a Mac, and stop when somebody goes on or closes it. |
| A358 | A small app does not run in a quick look. It says who wrote it and which places it uses, since running needs the consent that its page asks for. |
| A359 | A vault says in a quick look what its row says, its name, and that its page has the rest. Not how much is in it. |
| A360 | The arrow keys always go to the next thing while a quick look is open, also over a long text or a PDF. Page Up and Page Down scroll those. In a text that somebody types in, a player and the cells of a table they stay there. |
| A361 | On a phone a quick look is in the menu of a thing, fills the screen and is pulled down. It has no buttons for the one before and after, because the name needs the room. |
| A362 | "Lock it now" in a vault makes the server ask again, also right after somebody signed in. Before, it only cleared the page, and whoever sat down there could open it again. |
| A363 | A finger that rests on words of a page chooses them, and does not open the menu of the page. The title and the three dots have that menu. What is in a list, and a message, opens its own menu, and nothing in it is chosen. |
| A364 | A color, an emoji and a picture belong to the node and not to whoever looks, and changing them takes Write. They are one thing for undo: what somebody chose since stays, and the older change is skipped. |
| A365 | Eight colors to press, any other in the dialog. They are the ones of labels and calendars. A color that is chosen has 3 to 1 to whatever is behind it, so orange and yellow are darker in the light than one might paint them. |
| A366 | A folder is full exactly if a list of it would have something for whoever looks. Something closed to them stands in that list with its name, so such a folder is full. With a link for anybody it does not, and there the folder is empty. |
| A367 | A folder of which nobody knows whether it is empty is drawn full: on another server before somebody looked, and in a repository or an archive. |
| A368 | A picture stands in place of an icon with round corners and not as a circle, because what is round is a person. On a folder it is on the front, and at the size of a list at the corner. |
| A369 | An emoji or a picture that somebody chose for a file takes the place of its thumbnail. A color alone does not, and is a line around it. |
| A370 | A calendar has one color, for everybody. The setting of its own is gone, and so is a color only for oneself. Choosing one in Apple's Calendar changes it for everybody, if one has Write, and is refused otherwise. A calendar without one gets a color by itself in the app, as before. |
| A371 | An avatar cannot be customized. Its picture is the one everybody sees beside its name. |
| A372 | What is inside a folder on another server cannot be customized. The connected folder itself can. |

## Open questions

None are blocking. The next questions will come from looking at the first screens.

## Facts checked

Checked December 2026. Recheck before building on one.

| Fact | Source |
| --- | --- |
| Git warns against using a syncing service on any part of a repository, and says a working copy is only safe to share between one person's machines | [Git FAQ](https://git-scm.com/docs/gitfaq) |
| Git 2.51 can export and import stashes, which its FAQ suggests for moving unfinished work | [Git FAQ](https://git-scm.com/docs/gitfaq) |
| An MCP server's address may include a path, and a token is only valid for the server it was issued for | [MCP authorization](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization) |
| MCP dropped sessions and added "input required" results | [2026-07-28 changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog) |
| In Google Drive, a limited folder is greyed out for people who only have the parent | [Google](https://support.google.com/drive/answer/14254362?hl=en&co=GENIE.Platform%3DDesktop) |
| SuperDoc's editor is AGPL-3.0 but needs `@superdoc/docx-engine`, which is proprietary | [Engine license](https://docs.superdoc.dev/resources/docx-engine-license) |
| EigenPal docx-editor is Apache-2.0 except four paid packages | [License](https://github.com/eigenpal/docx-editor/blob/main/LICENSE) |
| A Loro document can be exported whole with its history, and changes from another copy imported | [Loro](https://docs.rs/loro/latest/loro/enum.ExportMode.html) |
| Google limits Docs exports to 10 MB, and can export Markdown and RTF | [Limits](https://developers.google.com/workspace/drive/api/guides/manage-downloads), [formats](https://developers.google.com/workspace/drive/api/guides/ref-export-formats) |
| Safari deletes a site's stored data after 7 days without use, except for web apps on the home screen | [WebKit](https://webkit.org/tracking-prevention/) |
| Gitoxide has no server side | [Crate status](https://github.com/GitoxideLabs/gitoxide/blob/main/crate-status.md) |
| SQLite allows one writer at a time, and cannot save to two files in one step in write-ahead mode | [When to use](https://www.sqlite.org/whentouse.html), [ATTACH](https://www.sqlite.org/lang_attach.html) |
| On Apple systems SQLite flushes the folder of a new log with an ordinary `fsync`, even with `fullfsync` on, and ignores errors | `unixSync` in SQLite 3.55.0's `os_unix.c` |
| Rust's `File::sync_all` asks for a full flush (`F_FULLFSYNC`) on Apple systems, for folders too | [Rust 1.93 source](https://github.com/rust-lang/rust/blob/1.93.0/library/std/src/sys/fs/unix.rs) |
| `sqlite-vec`, for searching embeddings inside SQLite, exists and calls itself pre-v1 | [sqlite-vec](https://github.com/asg017/sqlite-vec) |
| Tauri has a system tray, from Rust and JavaScript | [Tauri](https://v2.tauri.app/learn/system-tray/) |
| PGlite allows one connection | [Electric](https://electric.ax/blog/2026/06/25/pglite-reaches-10-million-weekly-downloads) |
| Garage ignores conditional writes and will not add them | [Garage known issues](https://garagehq.deuxfleurs.fr/documentation/reference-manual/known-issues/) |
| Litestream's write buffer race is still open | [Issue 1018](https://github.com/benbjohnson/litestream/issues/1018) |
| iroh core is stable at 1.7.0. iroh-blobs 0.105 says it is not production quality. | [iroh](https://github.com/n0-computer/iroh), [iroh-blobs](https://docs.rs/iroh-blobs/latest/iroh_blobs/) |
| Euro-Office's server has WOPI support in its source | [Euro-Office server](https://github.com/Euro-Office/server) |

Cloud and mail facts are in [CLOUD.md](CLOUD.md) and [LATER.md](LATER.md#mail).

Weaker evidence: [one comparison](https://benchmarks.law/editors-trial/round-trip) of Word editors, on a single unedited document, by a site whose independence we could not confirm.

Not checked: whether `rtf-parser` can also write, how well it reads real files, which review features EigenPal charges for, whether Loro is fast enough on very long documents, how iwork-rs does on real Pages files, Stalwart's license terms.

## Ideas parked

[LATER.md](LATER.md) has them. One more: WTFPL was suggested for the license. It remains the funniest option for the example files.
