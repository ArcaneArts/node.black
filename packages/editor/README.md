# The text editor

One editor for Markdown pages, rich text, code and plain text. Screens put it inside a `Canvas`.

```tsx
import { EditorBar, TextEditor, type Editor } from '@node-black/editor';

const [editor, setEditor] = useState<Editor | null>(null);

{editor && <EditorBar editor={editor} />}
<TextEditor
  id={node.id}
  file={bytes}
  show={{ kind: 'page', find, open, picture, add }}
  Card={NodeCard}
  onReady={setEditor}
  onChange={(editor) => save(editor.bytes)}
/>
```

- `id` says which file it is. A new `file` with the same `id` is somebody else's change to it. Only the difference is applied, so the cursor stays, and undo does not take their work back.
- `editor.bytes` is what to save. Whatever nobody touched is the same as before: encoding, line ends, spaces, everything.
- `locked` is for people with Read.

| `kind` | For |
| --- | --- |
| `page` | Markdown, shown as the finished page |
| `rich` | Rich text, `.rtf` |
| `code` | Any other text with a language. Needs the file's `name`. |
| `plain` | Text without line numbers that wraps |

`Compare` shows two versions of a file, beside each other or in one column.

On a phone, a bar with everything the keys cannot do stands above the keyboard, by itself. `EditorBar` hides there. In code it has the brackets and signs that are two taps away on most phones.

## Comments and messages

`@node-black/editor/small` is for the bar somebody writes a comment or a message in, and for showing it afterwards. The app puts both parts into the host of `packages/ui`, so `Compose`, `Comments` and `Thread` use them and no screen has to.

```tsx
import { writing } from '@node-black/editor/small';

const { Writing, Said } = writing({ find, open, picture, Card });
<Ui host={{ ...host, Writing, Said }}>
```

- What is sent is Markdown. A new line is one new line. A mention is `[@Dana](node:dana)`. `mentionsIn(text)` and `linksIn(text)` find who and what a message points at.
- `Said` shows text without an editor. It runs no HTML, and loads no picture unless `picture` says where from, because loading one tells its server who is reading.
- It is on nearly every screen, so it is 39 KB packed. The other 146 KB arrive when there is a place to write in. Until then a plain field takes the text, and what was typed, the cursor and the focus move over.

## Rich text

`show={{ kind: 'rich', open }}` is for `.rtf`. The page holds what somebody sees, and beside it the editor keeps the file. `file` has one letter for each byte.

| File in `src/rich` | Holds |
| --- | --- |
| `read.ts` | What somebody sees, and where each letter is in the file |
| `edit.ts` | A change to the page, as the smallest change to the file |
| `rich.ts` | The page, its keys, and undo |

After every change the file is read again and has to say what the page says. If it does not, the change is not let in. Undo puts the file back as it was, not only its words.

The tests make 4,000 edits at random and look after each one whether every other letter still looks the same. `tools/rich-files.ts` does that with real files from any folder, and asks the Mac's own reader whether it sees the same.

## Several people at once

```tsx
<TextEditor id={node.id} file={bytes} show={…} live={{ connect, keep }} onLive={setNow} />
```

With `live`, the server holds the text while it is open, and saves it. Nobody else has to.

- `connect` makes a connection that keeps messages in order, such as a WebSocket. `hears` is told when it is there, what comes in, and when it is gone. The editor connects again by itself.
- `keep` is a place on the device, such as `browserKeep` in `packages/client`. What was typed without a connection waits there if the page is closed. Without `keep`, or in a second tab of the same file, the browser asks before it closes the page with words that are nowhere else.
- `sendLeft(keep, id, connect)` sends what a closed page left in `keep`. Call it when the app starts and when the server is back. If the server does not take the words, it gives them back whole, to put somewhere else.
- `onLive` says how it goes: `how` is `joining`, `live`, `away` or `over`, `safe` is true when the server has everything on its disk, `saved` when it is in the file, and `others` are the people here.

The server's half is [`crates/nbk-live`](../../crates/nbk-live/src/lib.rs). It puts all changes in one order. Whoever typed on an older version moves their change over those that came first, and the server does the same with the same steps, so everybody ends up with one text. `text.ts` and `room.rs` are the two halves, and `crates/nbk-live/tests/cases.json` holds 400 cases that both must agree on.

A file that somebody else saves, such as an AI, comes in as the difference to the version before. Undo takes back what you did, and never what others did.

**Why not Yjs or Loro.** They merge without a server, which sounds right for working without a connection. But they remember every letter ever typed, with an identity for each, and that memory has to be kept beside the file forever. Without it, somebody who comes back after a week doubles the whole text. Here the file is all there is. An AI, a script or another editor can rewrite it at any time, and there is nothing beside it that could disagree. We have a server anyway, so we let it decide the order.

What this costs: two people without any server cannot work on one text together.

## Comments on words

```tsx
<TextEditor … talks={talks} chosenTalk={open} onTalk={setOpen} onQuote={(it) => writeAbout(it)} />
```

- `talks` are the comments that are about words: `id`, `who`, `quote`, and `at`, the place the server gave (`passage` of a comment thread). The words get marked, and in a page a face stands beside the paragraph if there is room. From then on the marks move with the words.
- `onTalk` is called when somebody presses them. `chosenTalk` is the one that is open. It is shown inverted and comes into view.
- `onQuote` puts a button at whatever somebody selects. It gets `quote` and `from` for the server, and `words`, the same without marks, for showing. ⌥⌘M does the same from the keyboard, and opens the comment the cursor is in. `wordsIn` in `@node-black/editor/small` turns any Markdown into plain words.

It works in pages, code and plain text. In a table, the whole cell is marked.

## Older versions

`<PageChanges before={older} after={newer} />` shows a page as it looks when it is done, with new words marked and removed ones struck through where they were. It goes by what somebody reads: a word that became bold is a change, and `*` instead of `_` is not. For code there is `Compare`.

## Out of the editor

`toPaper(text, { title, picture, embed, link })` gives a page as one HTML file, with its pictures in it and nothing that runs. `embed(address, words)` gives HTML for a node that is shown in the page, such as the rows of a table. It is cleaned here: scripts, styles that load something and pictures from elsewhere are taken out. Without it the node is a link with its name. `printPaper(paper, title)` opens the print window of the browser with it, which can also save a PDF.

## What a page asks of the program around it

The editor knows nothing about nodes or servers. Each of these is optional, and what is missing is not offered.

| Function | Does |
| --- | --- |
| `find(query, want)` | Things to link to, after `[[` or `@`. One with `make` does not exist yet, and is made when somebody picks it. |
| `open(to)` | Somebody followed a link |
| `ours(address)` | What a pasted or dropped address leads to, if it is one of this program. It becomes a link with a name. |
| `picture(address)` | Where to load a picture from, or null to show its words |
| `add(file)` | Keeps a pasted or dropped file and returns its address |
| `Card` | Draws a node inside the page |

Links to nodes are ordinary Markdown, so other programs can read them: `[Launch brief](node:k29x)` is a link, `[@Dana](node:dana)` a mention and `![Harbor calendar](node:c4l)` a card. `[[Name]]` from other programs is shown as a link and opens by name.

`![[` offers things to show in the page, and so does "Show something here" after `/`. A link that stands alone has "Show it here" when the cursor is in it.

What somebody presses inside a card stays in the card. To choose the whole card, as Backspace needs it, they press its edge, or anything in it with `data-embed-name`. The editor remembers how high each card was and holds that room for up to three seconds, so the page does not jump when it comes back into sight.

## Why CodeMirror

A Markdown file has to stay the text people wrote. [CodeMirror 6](https://codemirror.net) holds a plain text and lets us decide how it is drawn. The page and the file are the same thing, and nothing is converted.

Editors such as ProseMirror, Tiptap and Lexical hold a tree and write a new file from it when saving. That turns every small edit to a README into a rewrite. We ruled them out for that reason and did not build with them.

It is MIT, works on phones, stays fast with very large files, and is a good code editor, so there is one editor to learn and fix. What it does not have is a way to edit text whose marks are hidden. That is the part in `src/markdown`.

## How a page works

Hiding `**` is easy. Editing around it is not: a space typed at the end of `**bold**` gives `**bold **`, which is not bold any more, and the stars come to light. There are hundreds of such cases, and handling them one by one never ends.

So there is one rule. **Every edit is made to what someone sees, and then written back as Markdown.**

1. `read` in `inline.ts` turns a paragraph into the letters someone sees, each with its looks.
2. The edit happens to those letters.
3. `compose` writes them as Markdown, reads that again, and compares. If it does not say the same, it changes the marks until it does.
4. Only the difference goes into the file.

Keys, phone keyboards, dictation, dragging and pasting all pass through `settle.ts`, so none of them can go around this. Drawing uses `read` as well, so the page and the edits agree on what a star is.

| File | Holds |
| --- | --- |
| `inline.ts` | The words of one paragraph: read, edit, write |
| `lines.ts` | What each line of the file is, and where its words begin |
| `settle.ts` | Puts the marks right after every edit |
| `blocks.ts` | Enter, Backspace, Tab, lists, headings, quotes, code |
| `structure.ts`, `marks.ts`, `widgets.ts` | Drawing |
| `table.ts`, `grid.ts`, `cell.ts` | Tables. The cell somebody is in has an editor of its own. |
| `changes.ts` | What is different from an older version of a page |
| `outline.ts` | What a text says, without an editor. HTML and messages are drawn from it. |
| `fromhtml.ts`, `html.ts`, `clip.ts` | Paste, copy, and a page as HTML |
| `../code` | Code, marks beside lines, find |
| `../live` | Working with others: `live.ts` is the connection, `text.ts` moves changes over each other, `alone.ts` keeps words on the device, `guests.ts` draws cursors |

Choices worth knowing:

- Enter makes a paragraph, which is a blank line in the file. Shift and Enter makes a new line in the same paragraph.
- Lines that another program wrapped at 80 letters are shown as one paragraph, as CommonMark says. In a message every new line is one.
- Typing goes on being bold after bold, as in any word processor. After a link it does not.
- Changing a list from bullets to numbers changes the whole list.
- HTML in a file is shown as text and never run.

## Trying it

```
pnpm --dir packages/editor dev
```

Then open <http://localhost:5190>.

| Command | Does |
| --- | --- |
| `pnpm test` | Everything that needs no browser, side by side |
| `pnpm check` | Types, clicks and pastes like a person, in Chromium. `pnpm check webkit` does it in Safari's engine, and `pnpm check table` only what has that word in its name. |
| `pnpm live` | Several people with the real server in Rust, which gets killed: three storms without a browser, then in Chromium and WebKit. `ROUNDS=1000 SEED=5 pnpm live storm` looks further. |
| `pnpm pictures` | Every case on a desktop and a phone, light and dark |
| `pnpm measure` | How fast it is with large files |

The tests worth knowing:

- **Real files.** Every Markdown file in this repository and in the packages it uses, and every CommonMark example, 865 when this was written, comes out byte for byte as it went in. Changing a word changes that word.
- **Random keys.** Random pages get random keys. A letter typed adds one letter to the page, Backspace takes at most one away, and nothing else changes the words. `ROUNDS=5000 SEED=50 node --test 'test/anything-*.test.ts'` looks further.
- **Storms.** Four people type, lose their connection, close their laptops and come back, while the server is killed and an AI rewrites the file. At the end every word must be there once and in one piece, for everybody and in the file.
- **CommonMark.** 546 of the 561 examples without HTML read as they should. The rest are links nobody writes, such as `[[[foo]]]`.

## How fast

Measured in a browser without a window, on an M4 Max that was very busy with other work (a load of about 550 on 16 cores).

| | Chromium | WebKit |
| --- | --- | --- |
| Open a page of 1 MB | 44 ms | 33 ms |
| A letter in it, near the start and near the end | 2.6 and 10.8 ms | 3 and 14 ms |
| Open code of 50,000 lines | 28 ms | 16 ms |
| A letter in it | 1.6 to 1.9 ms | 2 to 3 ms |
| Scrolling either | 60 frames a second | 60 frames a second |

Opening is the time until the text is on the screen. The rest of a large file is read in the background.
