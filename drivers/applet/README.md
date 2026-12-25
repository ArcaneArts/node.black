# Small apps

Somebody tells their AI "make me an app that shows who is out on the water today". The AI writes one file, tries it, corrects it, and it is there: in the tree, for everybody with access.

An app is a file with the ending `.applet`. So history, undo, sharing, comments and sync are those of any file. [The guide](src/guide.md) says how one is written. It is all an AI gets.

| Part | Where |
| --- | --- |
| The kind, the guide, and trying an app in words | [`src`](src/lib.rs) |
| Reading the file, the components, React without a page | [`web/src/kit`](web/src/kit/parts.ts) |
| The locked frame that draws it | [`web/src/frame`](web/src/frame/frame.tsx) |
| The page around it: asking, and passing requests on | [`web/src/page`](web/src/page/broker.ts) |

`src/kit.js` and `src/guide.md` are made by `pnpm --dir drivers/applet/web kit`. A test fails when they are old.

## Nobody can trust an app

Whoever opens an app did not write it, and whoever wrote it may be an AI that read a bad mail. So we take for granted that every app wants to do harm.

```text
the page of node.black     asks the person, checks every request, asks the server as that person
  the locked frame         an origin of its own, no cookie, may load and send nothing. Draws.
    a worker               the code of the app. It has no page at all.
```

1. **The code runs in a worker.** There it has no page: no links, pictures, forms or windows, and none of the tricks that need one, such as a hint to look up a name or a call between two browsers. Before it begins, everything is taken away that is not part of the language.
2. **The frame has a policy that allows nothing**, not even our own server. The worker is under it as well, and cannot turn text into code.
3. **What it draws is data.** The app sends a tree with the names of our components. The frame copies what [one table](web/src/kit/parts.ts) allows, and drops the rest. No component takes an address, HTML, a style or a file.
4. **What it wants is a request with a name**, such as "rows of `boats`". The page puts the real request together itself, from [a list of what is allowed](web/src/kit/plan.ts), and only for places the person agreed to.
5. **The server is asked as the person**, so an app never has more than whoever looks at it.

What an app can use is [a list of kinds](web/src/kit/plan.ts): tables, calendars, notes, channels, files, folders and repositories. A new kind is not on it until somebody decides so. What an app never gets, whoever agrees: mail, private messages, automations, other apps, somebody else's own folder, the whole tree, access and sharing, accounts, keys, files as attachments, and guests of an event, because they would get a letter. It also cannot write a web or mail address anywhere, because a link carries whatever is in it to wherever it leads, once somebody presses it.

`pnpm --dir drivers/applet/web check` lets hostile apps loose in real browsers. Each lock is tried alone: an app against both, and a worker that somebody took over against the policy only. The same attacks first run without any lock and have to get out, or the test does not count.

## What somebody who may change an app can do to others

They can change what it does with the places others agreed to. They cannot add a place, because the page asks again. Three things keep that small:

- **It changes nothing by itself.** A change goes through only within ten seconds after the person pressed something in the app, and at most 20 for one press. The browser says that somebody pressed something, and the frame says that it was in there. The page wants both, because each alone can be wrong: a press on the page looks the same to the browser, and a frame can be taken over.
- **It does not take the keys.** Whoever types on the page goes on typing there, whatever an app opens.
- **The page says so.** If somebody else changed the app since you agreed, a line at the top says who and when, until you say that it is all right.
- **Everything can be taken back**, and each change shows a way to do that at once.

## What is left as a risk

- **From one place into another.** An app that sees `prices` and may change `boats` can copy prices into boats, for everybody who can open boats. Nothing can prevent that and still let an app be useful. So the question names both places, and the people who could then read it.
- **A button that does something else than it says.** "Refresh" can remove a row. It is in the history, and can be undone.
- **In whose name.** History says "Dana", and not "Dana, through this app". That takes a change in the core.
- **Words.** An app can show anything, also "type your code here", and it looks like the rest because it is made of the same components. So above every app there is a line that it cannot reach: who wrote it, and never to type a code or a key for signing in. What is typed can only go to a place on the list.
- **The processor.** An app can keep one core busy until it is closed. Things that are measured by time, such as what else the computer is doing, are not prevented.
- **The browser itself.** All of this ends where the sandbox of the browser has a hole.
