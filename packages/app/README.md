# The app

What the main app and every app for one job share: the window, addresses, the tree, sharing, and the frame around any node. A driver adds its icons, screens and apps to it.

To add screens for a driver, copy [`drivers/example-calendar/web`](../../drivers/example-calendar/web/index.ts). It has a look and an app, and is about 150 lines.

## What a driver brings

`drivers/<name>/web/index.ts`, next to the driver itself:

```ts
import { driver } from '@node-black/app';
import { CalendarDays } from 'lucide-react';

export default driver({
  id: 'calendar',
  kinds: {
    calendar: {
      icon: CalendarDays,
      screen: () => import('./src/screen.tsx'),
      look: () => import('./src/look.tsx'),
      adds: { label: 'Calendar', name: 'new calendar' },
    },
  },
  apps: [{ id: 'calendar', name: 'Calendar', icon: CalendarDays, finds: { shape: 'events' }, screen: () => import('./src/app.tsx') }],
});
```

Every field is explained in [`driver.ts`](src/driver.ts). Then add one line to [`apps/web/src/drivers.ts`](../../apps/web/src/drivers.ts), and to `apps/web/package.json`.

- **Words come from the manifest.** The name of the kind, its actions and their forms are in the driver already. They show up in the menu, in the command bar and as a dialog with a form, with nothing written here. With more than a few, name those a person would look for in `menu`.
- **A kind without a screen still works.** With other nodes in it, it opens as a folder. Otherwise the page says that there is no preview, and has its comments, its people and its history of what happened.
- **`menu` names the actions that belong in the menu.** Without it, all of them are there, also those that only answer a question for a screen.
- **`screen` and `look` load when they are needed.** Each is the default export of its file.
- **`opened` is what a stranger sees** who comes with a link that anybody can open. It gets the node and nothing around it, because nobody is signed in there: no tree, no people, no menu. Without it, the page says that it cannot be shown through a link. A folder opens by itself. [Files](../../drivers/files/web/src/opened.tsx) has one.
- **An app owns nothing.** It finds every node of a kind or a shape, wherever it lives. `finds: { shape: 'events' }` also finds calendars from a driver nobody has written yet.
- **An app can take what is shared from outside.** `takes` gets the text and the files when somebody picks it, right before it opens at `?new`. It keeps them until its screen asks. [Chat](../../drivers/chat/web/src/given.ts) asks which conversation they go to.

**A file can have an offer beside its page**, such as "Bring it in" for what another service gave somebody. `offers` in the `driver()` says for which names, what stands at the top of the file, and the page behind it. [`packages/import`](../import/index.ts) is the one there is.

## Being somewhere

`NodeScreen` says by itself that somebody is at a node, for Recent and for what is suggested before anything is typed. An app that shows a node in another way says so with `useBeingAt(ref)`, as [Mail](../../drivers/mail/web/src/app.tsx) does for the inbox of the message that is open. Give it the node, or nothing while several are in sight.

If a node of yours is called something else for each who looks, `useNames` in the kind says what. A conversation in [Chat](../../drivers/chat/web/src/called.ts) has the names of the others in it.

## Looking without going there

Space on a row opens a quick look: nearly the whole window, over the page, with what the thing is and what can be done with it at the top. `quick` in a kind fills it. It gets the `node`, and draws a `QuickPage` from `@node-black/ui`:

```tsx
import type { KindQuick } from '@node-black/app';
import { useRecords } from '@node-black/client';
import { List, QuickPage } from '@node-black/ui';

export default function TasksQuick({ node }: KindQuick) {
  const { records } = useRecords(node.ref, { kind: 'task', limit: 40 });
  return <QuickPage room="reading"><List label="Tasks" rows={records.map((one) => ({ id: one.id, name: String(one.fields.title) }))} /></QuickPage>;
}
```

- **It is to look at.** Serious work is one press away, on the page. Only text is written in it, with `TextQuick`, which is the editor of the page.
- **Looking changes nothing.** Mark nothing as read, and ask nobody outside for it.
- **People go through ten of them in two seconds.** Ask for little, stop what plays, and save when it goes. An answer that comes late belongs to a component that is gone.
- **Whoever stays with it has opened it, if it is all there is.** `useLooked(node.ref)` counts it for Recent after two seconds and tells the others who is there. Use it where people see the same as on the page, such as a note, and not for the next days of a calendar.
- **Without `quick`** there is the folder if other nodes can be in it, or else the `embed`, or the `look`.
- **`node` may be something your driver lists**, such as a file in an archive. Then its ref has a path, and `rev` is null.

A list of nodes gets it with `quick={quickNode}`.

## Colors of a driver's own

A style sheet uses the variables of [`base.css`](../ui/src/base.css), so it follows what somebody chose. A gray that is written out does not: mix it from `--ground` and `--text`. Look at your screens once with a color and once in high contrast (`pnpm --dir apps/web pictures colors` shows how a case asks for that).

## A node in the middle of a text

`![Tasks](node:k29x)` in a note shows the node itself, alive. A driver says how with `embed`, a component that gets `node`, `path` and `part`. Without it there is a card with its name.

```tsx
import { type KindEmbed, useOfNode } from '@node-black/app';
import { useRecords } from '@node-black/client';
import { Embed, List } from '@node-black/ui';

export default function TasksEmbed({ node }: KindEmbed) {
  const { records } = useRecords(node.ref, { kind: 'task', limit: 8 });
  return <Embed {...useOfNode(node)}><List label={node.name} rows={records.map((one) => ({ id: one.id, name: String(one.fields.title) }))} /></Embed>;
}
```

- **Access is looked after.** The app asks for the node as whoever reads the text. Without access, or if it is gone, there is one calm sentence that says neither what it is nor which of the two. When access ends, it leaves the page.
- **`part` is what stands after the `#`**, such as `{ type: 'view', id: 'board' }` for `node:k29x#view/board`. People type it too, so it can be anything.
- **It ends.** A text in itself is a card, and so is whatever is more than two deep.
- **It costs nothing out of sight.** Only what is near the screen is asked for.
- `EmbedText` and `EmbedCode` draw Markdown and lines of code.

## A screen for a node

Start from `NodeScreen`. It brings the path, who has it, the menu, sharing, comments, the strip for no connection, and the page for somebody without access.

```tsx
import { NodeScreen } from '@node-black/app';
import { type Entry, useRecords } from '@node-black/client';
import { Browse, Loading, Nothing } from '@node-black/ui';

export default function Tasks({ node }: { node: Entry }) {
  const { records, loading } = useRecords(node.ref, { kind: 'task' });
  return (
    <NodeScreen node={node}>
      {loading ? <Loading /> : records.length === 0 ? <Nothing title="No tasks yet" /> : (
        <Browse label="Tasks" things={records} draw={(one) => ({ id: one.id, name: String(one.fields.title) })} onOpen={() => {}} />
      )}
    </NodeScreen>
  );
}
```

**A node with places in it**, such as a repository with files or a pull request, gets `at` as well: the path of something its driver lists, or a record. It keeps the same screen from one place to the next, and Back works.

```tsx
export default function Repository({ node, at }: KindScreen) {
  const address = useAddress();
  // at: { kind: 'path', path: 'main/src/main.rs' }, { kind: 'record', type: 'pull', id: '12' }, or { kind: 'node' }
  const open = (path: string) => go(address(node, { at: { kind: 'path', path }, query: 'line=12-20' }));
  return <NodeScreen node={node} at={at}>…</NodeScreen>;
}
```

`useRoute().query` has the rest of the address, such as the line. [The page of a repository](../../drivers/repository/web/src/repository.tsx) is a whole one.

In an app, `title` and `back` take the place of the path. **A node that is one text** has its whole page in `TextPage`: several people write in it at once, it saves itself, what was typed offline goes out later, has comments on its words, and its history at the bottom. `beside` adds to the panel, and `title` with `back` fits it next to a list.

```tsx
export default function Note({ node }: KindScreen) {
  return <TextPage node={node} what="page" />;
}
```

`useVersions(node)` is that history by itself, for a page that shows something else.

`panel` replaces the comments beside it, and `null` leaves the panel out. `Lately`, `WhoHas`, `KeepHere` and `NodeComments` are the parts of that panel, for a panel of your own.

**Where a search leads.** A result opens with the words that were found in the address: `?find=harbor&near=1240&page=4`. `useFoundAt()` gives them to a screen, and `placeOf(text, words, near)` finds them in a text. `TextPage` marks them and scrolls there by itself. A record comes as `at`, like any other.

A path that somebody writes, such as `/clients/ferry`, becomes a link when it leads to something they can open. `pathLinks(client, swap)` does that for any place to write: `look` with the text while they write, and `finish` right before it is sent.

A comment can point at a place in the contents. `NodeComments` takes it as `place`, the core keeps it without knowing what it means, and [the page of a file](../../drivers/files/web/src/file.tsx) shows how to draw it.

## A page of its own

`pages` in a driver gives a page at an address of its own with nothing around it, for something to decide: `pages: { connect: () => import('./src/let-in.tsx') }` is `/connect`. It begins with `Front`. Whoever is not signed in does that first and then gets there.

## Also here

| | |
| --- | --- |
| `go(address)`, `replace(address)` | Goes somewhere. `replace` leaves no step for Back. |
| `toPath`, `toRef`, `toApp` | Addresses. What is in the tree is behind the name of the organization, `/tidewater/launch/plan.md`, and `/at/launch/plan.md` always works too. Use `toRef` for a link that somebody keeps: it survives a rename. |
| `useAddress()` | The address of a node or a part of it, for a link on this screen |
| `useWay()`, `useVisit()` | The address of what a link leads to, and going there. Inside an app, what is of its kind stays in the app. |
| `useLinks()` | Links that leave the app: `copy(toRef(ref))`, `send` for the sheet of a phone, and `to(address)` to show one. Never `location.origin`: in an app for a phone, the page has another address than the server. |
| `useKinds()` | The icon, the name and the manifest of any node. `viewerOf(name)` is what a driver draws for a file with that name, from `files` in its `driver()`. |
| `callAction(…)` | Runs an action from a manifest, and asks for its input first |
| `textHosts(client, node)`, `NodeCard` | What `TextEditor` needs from the app: people and things to link to, pictures, dropped files |
| `download(address, name)` | Has the browser keep a file |
| `pickFolder(…)` | "Where to?", with what does not fit shown and why |
| `CallButton`, `CallStrip`, `useCalls()` | For a page whose kind has `calls`: starting and joining one, who is in it, and all that go on. The bar that stays and the page of a call are in the app already. |
| `toSearch(words, folder)` | Everything that a search finds, or only what is in a folder |
| `chooseIn(folder, ref)` | Has a folder open with one of its things chosen |

## Searching inside

Every folder, and everything that is made of records, has "Search inside" in its menu. It opens the page of a search, only for what is in there, so a driver has nothing to do. `toSearch('', node.ref)` is its address, for a button.

A page with its own list, such as mail, can take the same words and choices. `readTyped` takes `boats from:dana` apart, `writeTyped` puts it together for `search`, and `useChoices` gives the filters for `Find`.

## Working with any list of tasks, calendar or address book

An app never knows a driver, only a shape: `tasks`, `events` or `people`. Which field is which can differ **from one node to the next**, because in a table people make the columns. So ask the node, and never its kind.

```tsx
const { as, loading } = useShape(list, 'tasks');
as?.fields.due;        // 'deadline', what this one calls it
as?.holds('due');      // 'date' or 'time': ask for a day or for a moment
as?.read(record);      // { title, done, due }, in the words of the shape
as?.write({ due });    // { deadline: '2026-12-24' }, for a change
```

To make a task or an event out of something else, one call is enough. A moment becomes a day where days are kept, what has no place there is left out, and a comment leads back:

```tsx
const added = await addAs(client, list, 'tasks', { title, due, who: [me] }, { from: { ref: letter, name: subject, says: 'From the mail' } });
if (added) say(`${title} is in ${list.name}`, added.undo);
```

Whole days include the last one. `addAs` takes care of an end at midnight.

## An app for one job

The same `App` with `only`, and the drivers it needs:

```tsx
<App wire={wire} me={me} drivers={[calendar, users]} only="calendar" />
```

It begins with that app instead of the tree. Its bell, its search and its trash are about the kinds that the driver of the app brings, and on a phone it has no tabs. An app whose list has a field for searching says `seeks: true`, and offers `useEverywhere()` below what it found. What the app finds opens in it, also from a link or a notice. Everything else still opens by its address. `/?only=notes` tries one on the made-up organization.

An app for a phone or a computer says three more things. `origin` is the address of its server, for links that somebody copies or sends. `share` opens the sheet of the phone, and with it every menu has "Send link". `leads` opens an address in another app and says whether that worked, `tells` asks whether the phone may show notices, and `onWaiting` hears the number for the icon. `device` says what is kept there. Where the app moves the page under a finger to go back, it calls `backStill()` in the end, so nothing moves a second time.

## Signing in

`Start` is `App` with what comes before it: signing in, making the organization on a new server, accepting an invitation at `/invite/<code>`, and the links of a demo at `/in/<code>`. It takes an `auth`, which is `signIn()` from `@node-black/client` for a server. `proven(auth, does)` does something that the server only does for somebody who showed a moment ago who they are, and asks for a passkey or a code if need be. Use it for a driver's action that calls `cx.proved` too.

## Trying it

```sh
pnpm --dir apps/web dev                # http://localhost:5182, a made-up organization in memory
pnpm --dir apps/web check sharing      # uses it like a person, only checks with this word
pnpm --dir apps/web pictures tree      # into apps/web/pictures, light and dark, both widths

cargo run -p nbk-cli -- serve          # a real server, at http://localhost:4747
pnpm --dir apps/web dev:server         # http://localhost:5182, on that server, and shows a change at once
pnpm --dir apps/web check:server       # uses the app on a new server of its own, from the first link on
```

`check:server` needs `cargo build -p nbk-cli` first. The build without `--mode made-up` has nothing made up in it. It is the one that goes into the program.

In the made-up organization the address can ask for an awkward case: `?me=dana`, `?me=claude`, `?plug=off`, `?slow`, `?out` (the code of the app is `123456`, and `harbor` is one that somebody kept), `?out&number` where passkeys do not work, `?new` for a server nobody has been to, `?made-up` for a demo, `/invite/welcome`, `/let-in?code=K7QF-93MD`. In the console, `wire.plug(false)` pulls the plug, and `wire.other('dana', 'create', {…})` acts as somebody else.
