# The text editor

One editor for Markdown pages, code and plain text. Screens put it inside a `Canvas`.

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
| `code` | Any other text with a language. Needs the file's `name`. |
| `plain` | Text without line numbers that wraps |

`Compare` shows two versions of a file, beside each other or in one column.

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

## What a page asks of the program around it

The editor knows nothing about nodes or servers. Each of these is optional, and what is missing is not offered.

| Function | Does |
| --- | --- |
| `find(query, want)` | Things to link to, after `[[` or `@` |
| `open(to)` | Somebody followed a link |
| `picture(address)` | Where to load a picture from, or null to show its words |
| `add(file)` | Keeps a pasted or dropped file and returns its address |
| `Card` | Draws a node inside the page |

Links to nodes are ordinary Markdown, so other programs can read them: `[Launch brief](node:k29x)` is a link, `[@Dana](node:dana)` a mention and `![Harbor calendar](node:c4l)` a card. `[[Name]]` from other programs is shown as a link and opens by name.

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
| `outline.ts` | What a text says, without an editor. HTML and messages are drawn from it. |
| `fromhtml.ts`, `html.ts`, `clip.ts` | Paste, copy, and a page as HTML |
| `../code` | Code, marks beside lines, find |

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
| `pnpm pictures` | Every case on a desktop and a phone, light and dark |
| `pnpm measure` | How fast it is with large files |

The tests worth knowing:

- **Real files.** Every Markdown file in this repository and in the packages it uses, and every CommonMark example, 865 when this was written, comes out byte for byte as it went in. Changing a word changes that word.
- **Random keys.** Random pages get random keys. A letter typed adds one letter to the page, Backspace takes at most one away, and nothing else changes the words. `ROUNDS=5000 SEED=50 node --test 'test/anything-*.test.ts'` looks further.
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
