# node.black

The Everything Filesystem

An organization as one tree. People, files, Git repositories, calendars and inboxes are all nodes in it, and sharing, syncing, history and logs work the same way on each. Open the tree to see everything, or open an app such as Calendar to see one kind of thing from everywhere.

It starts with people, files, repositories, sync and basic documents. Other kinds are added as drivers. AIs connect over MCP, either on your account or as a user of their own.

Open source and self-hostable, including on a machine that never touches the internet.

**Status: being built.** The server runs, with files, chat, mail and accounts in it, and the web app runs on it.

```text
rustup target add wasm32-unknown-unknown                once, for the part of the web app that is written in Rust
pnpm install && pnpm --filter @node-black/web build     the web app, which goes into the program
cargo run --release -p nbk-cli -- serve                 prints a link. Whoever opens it makes the organization
cargo run --release -p nbk-cli -- demo                  a made-up organization, with a link for each person in it
```

With `--lan` phones and other computers in the same network can reach it, and it says at which addresses.

To look around without a server: `pnpm install`, then `pnpm --dir apps/web dev`. That opens a made-up organization. [More about it](packages/app/README.md#trying-it).

- [Decisions and notes](docs/DECISIONS.md): what is settled, what is assumed, and the open questions. Start here.
- [Design](docs/DESIGN.md): what we build first, how it works and in what order
- [Drivers](docs/DRIVERS.md): the contract for adding a kind of node
- [Foundation](docs/FOUNDATION.md): the next steps, and what can be built in parallel
- [The QA guide](docs/QA.md): everything there is to try, step by step
- [The demo](docs/DEMO.md): who is in it, what to try, and how to add to it
- [Speed](docs/SPEED.md): how it behaves with 2 million things in it, and how to measure that
- [Apps](docs/APPS.md): the desktop and phone apps, how to build one and how to add one
- [Interface](docs/UI.md): how screens get made and turned into components
- [Later](docs/LATER.md): notes on everything that waits
- [Known problems](docs/KNOWN.md), [what needs the owner](docs/NEEDS-YOU.md) and [what we use from others](docs/LICENSES.md)
- [Cloud](docs/CLOUD.md): research on running our own machines, parked

Licensed under [AGPL-3.0](LICENSE).
