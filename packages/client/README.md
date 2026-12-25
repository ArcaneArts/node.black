# The client

How a screen looks at things and changes them. Every operation of [`nbk-core`](../../crates/nbk-core/src/op.rs) is here, with its types made from the list there.

```tsx
import { useDo, useInside } from '@node-black/client';

function Contents({ folder }: { folder: string }) {
  const { items, loading, error, old, more, bringMore } = useInside(folder);
  const act = useDo();
  const trash = (one: Entry) => {
    const it = act('trash', { ref: one.ref });
    say(`${one.name} is in the trash`, it.undo);
  };
  // …
}
```

## Looking

| Hook | Gives |
| --- | --- |
| `useAsk(op, input)` | Any answer: `data`, `error`, `loading`, `old`. Pass `null` as the input while something is not known yet. |
| `useAskAll(op, inputs)` | The same about several things, such as the events of every calendar |
| `useList(op, input)` | A long list in parts: `items`, `more`, `bringMore` |
| `useNode(target)`, `useInside(target)` | One node, and what is in it. A target is a ref or a path. |
| `useRecords(ref, query)` | Records, such as the events in a calendar |
| `useHere(ref, place)` | Who else is looking at a node, and says that you are |
| `useSignals(ref, hear)` | Messages that are not kept, such as typing. Returns what sends one. |
| `useChoice(name, read)` | One thing somebody chose for themselves, on all of their devices: `value`, `known`, `choose` |
| `useGoing()` | `online`, `since`, and what is still on its way |

- What is on screen keeps itself up to date. Do not ask again after a change, and do not poll.
- `loading` is true only while there is nothing at all to show.
- `old` means it could not be checked, because there is no connection. Show `Offline`.
- Point at things with refs. A path stops working when somebody renames a folder.

## Changing

`act(op, input)` returns at once with `undo`, and `done` for the answer.

- **It shows before the server answers.** For the operations of the core this is known. For the action of a driver, pass a `guess` that says what an answer will look like.
- **If it is refused it is taken back**, and the app says why. A form that shows the reason next to a field passes `quiet: true` and waits for `done`.
- **Without a connection it waits**, on this device, also when the app is closed. It arrives in order and only once. For an action, pass `waits` from `can_wait` in its definition. Who has access never waits.
- **What waited and is refused goes somewhere else** if there is text or a file in it: beside what somebody else wrote, or into the person's own folder. `onElsewhere` says where. The rules are in `src/elsewhere.ts`.
- **`client.place(name)`** is a place on this device for what a screen keeps by itself. `client.know(op, input, answer)` is for a screen that knows better than the last answer, such as a text that was just written there.
- **`undo` always works**, also while a change is still waiting. What somebody else changed since stays, and the app says so.

```ts
act('call', { ref, action: 'remove', on: event.id }, {
  waits: true,
  // `test/readme.tsx` has this one with its types.
  guess: (op, input, answer) => (op === 'query' && input.ref === ref ? { ...answer, items: answer.items.filter((one) => one.id !== event.id) } : answer),
});
```

## What somebody chose for themselves

Colors, what is pinned, how somebody likes to open a format: a name and a small value, kept with the account. All of their devices have it, nobody else sees it, and what is chosen without a connection waits.

```tsx
const { value: view, choose } = useChoice('open/json', (value) => (value === 'code' ? 'code' : 'form'));
// …
<OneOf label="Open as" value={view} of={[…]} set={choose} />
```

- `read` turns what is kept into something to use, and decides what holds without a choice. Never trust what comes in. An older app or a script may have written it.
- Give each thing a name of its own, such as `open/json` and `open/yaml`, and not one list under one name. Two devices without a connection then never overwrite each other.
- For the same name the later choice stays, by when it was made and not by when it arrived.
- `choose(null)` takes it back.
- What only makes sense on one device, such as how wide a column is, belongs in `client.place(name)`.

## Without a server

`@node-black/client/stand-in` plays the server in memory, with the same rules for access and names, and a made-up organization. Use it in tests, for pictures, and while the driver for your screens does not exist.

```ts
import { standIn } from '@node-black/client/stand-in';

const wire = standIn({ world: (all) => ({ ...all, drivers: [...all.drivers, chat], nodes: [...all.nodes, { id: 'harbor', name: 'harbor', kind: 'channel', parent: 'api', records }] }) });
wire.plug(false);                                        // no connection
await wire.other('dana', 'call', { ref: 'node:harbor', action: 'post', input });  // somebody else does something
```

A driver there is its manifest, and one function that returns what an action changes. It is not a second version of your driver. Keep it to what your screens need, and drop it once the real one answers.

Records of a type that the manifest marks `personal` are only given to their owner. Put them in `personal` of a node, by user. With `status` a played driver answers `get_status` for whoever asks, such as how much they have not read.

It says `unsupported` for what it leaves out: settings of accounts, connections, invitations and usage by label.

## Inside

| File | What |
| --- | --- |
| `src/generated.ts` | Made by `tools/generate.ts`. Never changed by hand. |
| `src/wire.ts` | The line to the server, small on purpose. `http.ts` is the real one, `line.ts` its lasting connection, and `sign-in.ts` gets people in. |
| `src/client.ts` | Answers kept in memory, changes on their way, and what waits |
| `src/guess.ts` | What an answer looks like after a change |
| `src/keep.ts` | What stays on this device |

To make the types again:

```
cargo run -q -p nbk-core --example catalog | node packages/client/tools/generate.ts
```
