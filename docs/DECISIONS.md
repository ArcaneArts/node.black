# Decisions and notes

The running memory of this project. If you are picking up the work, read this first, then [DESIGN.md](DESIGN.md).

- **Settled** means the owner said so. Changing one needs the owner.
- **Assumed** means nobody objected to a default. Change it if you find a reason, and note it here.
- When a question is answered, move it up to Settled in the same change that updates the design.
- Other ArcaneArts projects are sources of ideas, not foundations. Several are untested prototypes. Do not plan around one without asking.

## Settled

### 2026-12-24, round 2 answers

| # | Topic | Decision |
| --- | --- | --- |
| S15 | Magic Mirror | Keep its ideas, above all right-clicking a folder to start. It stays a separate project and its code is not reused blindly, because it is a prototype the owner has not tested. |
| S16 | Identity for AIs | An AI's identity is an MCP connection with a name, called an avatar. A person can name several. Any AI connected to an avatar's address gets that avatar's access. |
| S17 | Sharing | Like Google Drive. An avatar is added to a folder the same way a person is, with the same access levels. |
| S18 | Scope | Start with files, maybe repository hosting. Everything after that is added as drivers to the file system. |
| S19 | Cloud | Undecided and not a worry yet. Parked. |
| S20 | Synced folders | A person can designate a folder as a synced folder and share it. It does what Resilio Sync does, and its contents are actual files. |
| S21 | Server copy | A folder can live on devices, and it is also synced to the server. There are no device-only folders. |
| S22 | Repositories in sync | Sync should work with repositories as well. The owner is unsure how. The method in [DESIGN.md](DESIGN.md#repositories-in-sync) is a proposal. |
| S23 | Documents | New documents use our own format. Our editor also reads and writes `.docx`. |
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
| A5 | Roles are Viewer, Commenter, Editor and Owner, as in Google Drive. |
| A6 | An avatar starts with nothing, never has more than its owner, and cannot share, invite or make avatars. |
| A7 | Sharing with someone's avatar counts as sharing with that person, and the dialog says so. |
| A8 | The operator can read what friends store, and every invite says so. Sealed folders come later. |
| A9 | Repositories sync with Git's own transfer. Unfinished work goes only between one person's own computers. |
| A10 | A document of ours is one real file, `.nbdoc`, including its history. |
| A11 | Excel, PowerPoint and Apple's formats are previewed here and edited in their own apps for now. |
| A12 | The first version is one server. The multi-server design is kept in LATER.md. |
| A13 | Radix sits underneath the components, decided at the break-apart step. |

## Open questions, round 3

Each has a default that stands if unanswered.

1. A friend shares a folder with you. Can you add your own AI to it without asking them? *Default: yes. They see it in the list and can turn this off per folder.*
2. To sync a folder with someone, do they need an account on your server, or is a link enough, as in Resilio? *Default: an account, by invite. A link can open and download in a browser.*
3. You leave code unfinished on one computer and open another. Does it appear by itself, or wait for a click? *Default: a click, so nothing changes under an open editor.*
4. What do you need from the Git host on day one: pull requests, issues, CI? *Default: push, pull, browsing and pull requests. CI keeps running on GitHub through a mirror, since running code needs the parked cloud.*
5. Which computers do you and your friends use? *Default: Mac first, then Windows, then Linux.*
6. Where does the first server live, and roughly how much data goes on it? *Default: one rented server, with encrypted backups in a bucket from another company.*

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
| Google limits Docs exports to 10 MB | [Google](https://developers.google.com/workspace/drive/api/guides/manage-downloads) |
| Gitoxide has no server side | [Crate status](https://github.com/GitoxideLabs/gitoxide/blob/main/crate-status.md) |
| PGlite allows one connection | [Electric](https://electric.ax/blog/2026/06/25/pglite-reaches-10-million-weekly-downloads) |
| Garage ignores conditional writes and will not add them | [Garage known issues](https://garagehq.deuxfleurs.fr/documentation/reference-manual/known-issues/) |
| Litestream's write buffer race is still open | [Issue 1018](https://github.com/benbjohnson/litestream/issues/1018) |
| iroh core is stable at 1.7.0. iroh-blobs 0.105 says it is not production quality. | [iroh](https://github.com/n0-computer/iroh), [iroh-blobs](https://docs.rs/iroh-blobs/latest/iroh_blobs/) |
| Euro-Office's server has WOPI support in its source | [Euro-Office server](https://github.com/Euro-Office/server) |

Cloud and mail facts are in [CLOUD.md](CLOUD.md) and [LATER.md](LATER.md#mail).

Weaker evidence: [one comparison](https://benchmarks.law/editors-trial/round-trip) of Word editors, on a single unedited document, by a site whose independence we could not confirm.

Not checked: which review features EigenPal charges for, whether Loro is fast enough on very long documents, how iwork-rs does on real Pages files, Stalwart's license terms.

## Ideas parked

[LATER.md](LATER.md) has them. One more: WTFPL was suggested for the license. It remains the funniest option for the example files.
