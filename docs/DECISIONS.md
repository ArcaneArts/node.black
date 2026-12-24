# Decisions and notes

The running memory of this project. If you are picking up the work, read this first, then [DESIGN.md](DESIGN.md).

- **Settled** means the owner said so. Changing one needs the owner.
- **Assumed** means nobody objected to a default. Change it if you find a reason, and note it here.
- When a question is answered, move it up to Settled in the same change that updates the design.
- Other ArcaneArts projects are sources of ideas, not foundations. Several are untested prototypes. Do not plan around one without asking.

## Settled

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
| A1 | One SQLite file per structured node. No PGlite. |
| A2 | The command is `nbk`. |
| A3 | The client and driver kits get a permissive license, so other people's code can use them. |
| A4 | Content is named by SHA-256. |
| A5 | Commenting needs Write, since there is no level between Read and Write. |
| A6 | An AI connected to your account can be limited to certain folders and to Read. It never uses your Admin rights. |
| A7 | Whoever has Admin on an avatar's node can connect AIs to it, so they can see what it sees. The sharing dialog names them. |
| A8 | Whoever runs the server can read what is stored on it, and every invite says so. Sealed folders come later. |
| A9 | Unfinished code goes only between one person's own computers, and picking it up takes a click. |
| A10 | Every kind of node with contents has a form on disk that other programs can open, such as `.ics` and `.eml`. |
| A11 | Office and Apple formats are previewed here and edited in their own apps for now. |
| A12 | One server holds one organization, and the first version is one server. |
| A13 | Radix sits underneath the components, decided at the break-apart step. |
| A14 | Syncing needs an account in the organization. A link can open and download in a browser. |
| A15 | The Git host starts with push, pull, browsing and pull requests. CI stays on GitHub through a mirror. |
| A16 | Mac first, then Windows, then Linux. |
| A17 | The first server is one rented machine, with encrypted backups in a bucket from another company. |
| A18 | Driver actions that touch the outside world, such as restarting a server, need Admin. |

A9 and A14 to A17 were round 3 questions that went unanswered, so their defaults stand.

## Open questions, round 4

Each has a default that stands if unanswered.

1. Can an organization Admin open people's personal folders? *Default: no. They can take over an account, for example when someone leaves. That is logged, and the person is told.*
2. What does "New document" make in the first pass? *Default: a Markdown file. Our own format takes over when it exists.*
3. On phones, is a web app added to the home screen enough to start with? *Default: yes, with a native app later. A web app cannot sync in the background as freely, or appear in the phone's Files app.*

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
