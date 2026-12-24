# Decisions and notes

The running memory of this project. If you are picking up the work, read this first, then [DESIGN.md](DESIGN.md).

- **Settled** means the owner said so. Changing one needs the owner.
- **Assumed** means nobody objected to a default. Change it if you find a reason, and note it here.
- When a question is answered, move it up to Settled in the same change that updates the design.

## Settled

### 2026-12-24, round 1 answers

| # | Topic | Decision |
| --- | --- | --- |
| S1 | First use | Drive, then code. |
| S2 | Who | The owner, plus invited people they know, hosted by the owner. No public signup. |
| S3 | Projects | A project is an enclosing folder. The repo and its services, databases and docs are separate nodes inside it. |
| S4 | Cloud | Our own cloud. Rent only CPU, memory, disk and network from any provider, and possibly colocate. Do not depend on their higher-level features. |
| S5 | Outside software | Using existing Git and mail servers is fine. |
| S6 | Encryption | Encrypted at rest. Folders can be unlocked, shallow or deep, for tools such as AI agents. It must not become a stream of "are you sure" prompts. |
| S7 | Plain layout | Edits made directly on disk are real edits, both directions. |
| S8 | Offline | Supported eventually. Each folder is hosted where the owner chooses. Each device can seed it like Resilio Sync or use placeholders like iCloud Drive. |
| S9 | Office files | Edit them directly, including Pages and Google formats, as far as possible. Import and export is the fallback. |
| S10 | Mail | Both: existing inboxes and addresses on our own domain. |
| S11 | Data | People define a class with fields, and its records are real nodes. Visual automation on top, roughly ClickUp plus n8n. Future work, but the model must allow it. |
| S12 | UI tooling | For us first. Components should express intents, not shapes like "button". Applets are a later idea and may be made by agents. |
| S13 | UI style | The existing `$ux` style is right. The problem is that agents do not reproduce it consistently, so it becomes a rigid shared system. |
| S14 | License | No strong preference, and the switch was approved. The server is AGPL-3.0 as of this change. |

### What those answers changed

- S4 replaced "control resources you rent elsewhere" with a real cloud. See [CLOUD.md](CLOUD.md).
- S6 replaced the rule that agents must always ask before destroy, spend and send. An unlock is one decision up front, and undo, budgets and a send delay do the protecting.
- S9 dropped "Office editing is not planned".
- S11 put user-defined types into phase 0, as data and with no editor.
- S12 and S13 replaced the component library plan with intents over Arcane.

## Assumed

| # | Assumption |
| --- | --- |
| A1 | One SQLite file per structured node. No PGlite. Postgres is something we host, not something we need. |
| A2 | The command is `nbk`. |
| A3 | The client and provider kits get a permissive license, so other people's code can use them. |
| A4 | Content is named by SHA-256, matching Magic Mirror. |
| A5 | Unlocks can include destroy, spend and send. A passkey is needed to open such an unlock and not to use it. |
| A6 | Destroyed machines keep their disk for 7 days. Mail from agents waits 60 seconds. |
| A7 | Invited people's code runs in small virtual machines, the operator's own in containers. |
| A8 | Kubernetes is not used. |
| A9 | Directory failover is manual until the last phase. |
| A10 | A record can live in any folder, not only inside its table. |
| A11 | App code cannot use raw HTML or class names. `Canvas` is the counted exception. |
| A12 | Actions are never queued while offline. Edits are. |

## Open questions, round 2

Each has a default that stands if unanswered.

**What already exists**

1. Should [Magic Mirror](https://github.com/ArcaneArts/MagicMirror) become the sync part of this, with its engine and Finder extension moving here and the standalone app retiring later? *Default: yes.*
2. Is the React library on Arcane's `work/tome-prism-style-redesign` branch the right base? It is 53 commits ahead of `main` with no pull request. *Default: yes. Merge it, publish it, build the kit on top, and use Tome as the workbench.*
3. Which one to three existing screens look exactly right? They become the reference pictures that agents are measured against. *Default: Tome's shell and its Inbox.*

**Unlocks and privacy**

4. Do agents start with nothing, or are some folders always open to them? *Default: nothing, and a folder can have a permanent unlock.*
5. With destroy, spend and send included in an unlock, is undo plus a budget enough protection with no further questions? *Default: yes.*
6. Friends' files will sit on a server the operator can read. Is that acceptable if we say so plainly, with sealed folders later, or are sealed folders needed before inviting anyone? *Default: say so, sealed folders later.*

**Cloud**

7. What runs on it first? Websites and APIs, databases, game servers, virtual machines with a login, GPU work, CI and agent sandboxes. *Default: services from a repo, Postgres and CI.*
8. Will invited people run their own code, or only store files? *Default: run code too, isolated and with quotas.*
9. What is the first real hardware? A box at home, a rented server or colocation, and roughly what monthly budget? *Default: one rented dedicated server that can run virtual machines, plus a box at home as an edge.*
10. If a machine dies, is it fine for a service to be down for a minute or two and lose its last few seconds of writes? *Default: yes.*

**Files**

11. Can a folder live only on devices, with the server keeping names and no contents? *Default: allowed, and clearly marked as having no server copy.*
12. Word files would open in an embedded editor that looks like Word and not like node.black. Is that fine? And does "New document" make our own format or a `.docx`? *Default: fine, and our own format, with `.docx` as a choice.*
13. For Google Docs, connect the account and keep editing there, or convert once and leave Google? *Default: both work, and converting is the suggested path.*

**Data**

14. Check on classes: define "Task" with a due date, and tasks can sit in any folder, link to a server or a repo, and show up in Calendar by themselves. Is that the idea? *Default: yes.*

**Order**

15. After Drive and code, which comes next: sync, cloud or documents? *Default: sync, since Magic Mirror already did the hard part, then cloud.*

## Facts checked

Checked December 2026. Recheck before building on one.

| Fact | Source |
| --- | --- |
| PGlite allows one connection | [Electric](https://electric.ax/blog/2026/06/25/pglite-reaches-10-million-weekly-downloads) |
| Garage ignores conditional writes and will not add them | [Garage known issues](https://garagehq.deuxfleurs.fr/documentation/reference-manual/known-issues/) |
| Gitoxide has no server side | [Crate status](https://github.com/GitoxideLabs/gitoxide/blob/main/crate-status.md) |
| Litestream's write buffer race is still open | [Issue 1018](https://github.com/benbjohnson/litestream/issues/1018) |
| iroh core is stable at 1.7.0. iroh-blobs 0.105 says it is not production quality. | [iroh](https://github.com/n0-computer/iroh), [iroh-blobs](https://docs.rs/iroh-blobs/latest/iroh_blobs/) |
| AWS allows virtual machines inside ordinary instances on listed Intel types | [AWS, June 2026](https://aws.amazon.com/about-aws/whats-new/2026/06/nested-virtualization-intel-us-gov-cloud/) |
| DigitalOcean blocks ports 25, 465 and 587. Google Cloud blocks 25 for most projects. | [DigitalOcean](https://docs.digitalocean.com/support/why-is-smtp-blocked/), [Google Cloud](https://docs.cloud.google.com/compute/docs/tutorials/sending-mail) |
| Euro-Office's server has WOPI support in its source | [Euro-Office server](https://github.com/Euro-Office/server) |
| MCP dropped sessions and added "input required" results | [2026-07-28 changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog) |

Weaker evidence, from one third-party report: virtual machine support on [DigitalOcean and Hetzner](https://plori.ai/blog/firecracker-host-cost-comparison).

Not checked: Stalwart's license terms, how iwork-rs does on real Pages files, whether Loro is fast enough on very long documents.

## Ideas parked

- Applets that agents make out of intents.
- A canvas editor for automations.
- Renting capacity to others.
- A Codex or Claude workspace inside project folders, along the lines of [Cantrip](https://github.com/ArcaneArts/Cantrip).
- WTFPL was suggested for the license. It remains the funniest option for the example files.
