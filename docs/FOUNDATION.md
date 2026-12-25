# Building the foundation

Status: steps 0, 1 and 2 are done. The tree still answers "not built yet" to three questions: reading a file in another format, an earlier version of a record as a file, and uploading in parts. This is stage 0 of the [build order](DESIGN.md#build-order), split into pieces of work. When it is finished, drivers can be built side by side.

## The steps

| Step | What | Needs | Done when |
| --- | --- | --- | --- |
| 0 | **The contract.** What a driver is, a test kit, two examples. | | Done. See [DRIVERS.md](DRIVERS.md). |
| 1 | **Storage.** The central database, node files, blobs, logs, and the handoff between them. | 0 | Done. [What is proven and what is trusted](DESIGN.md#what-is-proven-and-what-is-trusted). |
| 2 | **The tree.** Nodes, access, users, history, undo, storage totals. Runs drivers for real. | 1 | Done. The example drivers and six real ones pass [the test on the real core](DRIVERS.md#how-drivers-are-tested), and [every operation is tried at every level](../crates/nbk-tree/tests/tree/table.rs), for each way to come to one. |
| 3 | **Doors.** HTTP, CLI and MCP, sign-in, and both ways to connect an AI. | 2 | An avatar can edit a file in a shared folder and gets "no access" next door |
| 4 | **Sync.** What a device holds, for files and records. A small command keeps a folder in step. | 2 | Two copies edited apart for a thousand random rounds end up the same, with nothing lost |
| 5 | **Search.** The index over what drivers scrape. | 2 | It can be deleted and rebuilt, and never shows a result someone cannot open |
| 6 | **Repositories.** The first driver with its own way of syncing. It completes the contract. | 3, 4 | The contract becomes version 1 |

Steps 1 and 2 are the narrow part, and one agent at a time should work on them. Steps 3, 4 and 5 can run side by side. The [first screens](UI.md#the-first-screens) use made-up data, so they can start now, next to step 1.

Doors do not have to wait for step 2. [`nbk-core`](../crates/nbk-core/src/lib.rs) has the list of operations with every input and answer, and two traits, `Core` and `Accounts`, that are all a door talks to. A door can be written and tested against a stand-in for those.

After step 6, any number of drivers can be built at once.

## Rules for the core

- `nbk-core` and `nbk-tree` never mention a specific kind of node. A test searches for the names.
- Every door goes through the same operations. Nothing reads the database directly.
- A change is confirmed only when it is safely on disk.
- Anything that can lose data has a test that kills the program partway through.
