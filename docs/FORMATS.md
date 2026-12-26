# File formats

Status: mail, mailboxes, calendars, contacts, HTML, PDF, office files, rich text, notebooks, tables, archives and plain text are read. The code is [`crates/nbk-formats`](../crates/nbk-formats/src/lib.rs).

Each reader turns the bytes of a file into plain data. A screen, the search index and an AI all use the same answer.

## What is read

| Format | Gives | Also writes |
| --- | --- | --- |
| Text in any encoding | The text, its encoding, and whether some bytes made no sense | |
| `.eml` | People, subject, time, text, HTML as it was sent, every header, and every part with its name, type and size. One part can be read as a file, byte for byte. | |
| `.mbox` | A list page by page, and one message at a time. The file can be far larger than memory. | |
| `.ics` | Components, properties and parameters, with times, lengths, lists and rules made easy to read | Yes |
| `.vcf`, versions 2.1, 3.0 and 4.0 | The same, and a plain card with names, numbers and addresses | Yes |
| HTML | A copy that is safe to show, the text a person would see, the text that is hidden from people, every link, and every picture from outside | |
| `.docx`, `.xlsx`, `.pptx`, `.odt`, `.ods`, `.odp` | Headings, paragraphs, lists, tables, links, notes and the words for pictures, in the order they are read | |
| `.rtf` | The same, without pictures. Written by TextEdit, WordPad and Word. | In [the editor](../packages/editor/README.md#rich-text), by itself |
| `.ipynb` | A notebook as Markdown: the words, the code, and what it printed. Pictures are left out. | |
| `.pdf` | Its text, put back into headings, paragraphs, lists and tables, page by page | |
| Pictures | How large they are the way people see them, when, where and with which camera they were taken, and a small copy that is the right way up | |
| Sound and video | How long, how large, how they are stored, title, artist, album, and the cover | |
| `.csv`, `.tsv` | Any rows of a table. What stands between the cells, the encoding and whether there is a head are found out. | |
| `.zip`, `.tar`, `.tar.gz`, `.gz` | A list, and one file from it, without unpacking the rest | |

**What a file is** comes from its contents. `kind` looks at the first bytes, and into a zip. The name decides only where the contents cannot, such as between Rust and Go.

**Everything gives Markdown.** `markdown` turns any of these into text for an AI, or for somebody who only wants to read. Word, a web page and a mail all go through one simple model of a document, in `doc.rs`, so the result looks the same whatever it came from. A format we cannot read this way gives an error that says so.

**Nothing is dropped from `.ics` and `.vcf`.** Properties we do not know stay where they are. So a file can be read, changed in one place and written again.

**Damaged files say so.** A calendar with one bad line gives the rest, and lists the line. A file that stops halfway sets `cut`. An import should refuse such a file, or tell the person.

**HTML in a mail is as it was sent.** It is not safe to show. `html` makes it safe, and `mail_shown` reads a mail and does both in one go.

What a repeating event means is not decided here, and neither is which place `W. Europe Standard Time` is. That is for the calendar.

## Below a file

The files driver offers other forms of a file as things below it. They are made when somebody asks, and nothing is stored.

| Read | To get |
| --- | --- |
| `node:k29x/text.md` | Its text as Markdown. This is what an AI should read, whatever the file is. |
| `node:k29x/about.json` | What it is, by its contents, and what a picture or a song says about itself |
| `node:k29x/small.jpg` | A small copy of a picture, the cover of a song, or the picture that some documents bring |
| `node:k29x/preview.jpg` | A copy of a picture that every browser can show. It is as large as the picture, up to 3,200 pixels on a side. |
| `node:k29x/plays.json` | Has a copy of a film or a song made that plays everywhere, if `ffmpeg` is on the server, and says how far it is. Then it is in `plays.mp4` or `plays.m4a`. |
| `node:k29x/inside/…` | The files in an archive. Listing `node:k29x/inside` shows its folders. |
| `node:k29x/parts/…` | The files that came with a letter, such as `parts/3-lamp.pdf` |
| `node:k29x/mails/…` | The letters in a mailbox, such as `mails/1204.eml`. The number is where it starts. |
| `node:k29x/log/lines/0/900000/tide` | Lines of a log with `tide` in them that start in its first 900,000 bytes, as JSON. More about it [below](#logs). |
| `node:k29x/table/0/300` | A hundred rows of the first sheet of a table, from row 300 on, as JSON. For CSV, Excel and OpenDocument. It is made for the screen that shows tables, and is not listed. |

A file in an archive, a letter or a mailbox has all of these as well: `node:k29x/inside/papers/lease.docx/text.md`. Files in files can be opened up to four deep.

What is packed by itself, such as `harbor.log.gz`, has one file inside, under its own name: `node:k29x/inside/harbor.log`. Any part of it can be read, however long it is.

Two more are only made for screens and are not listed: `letter.json` is a letter with its page made safe, and `people.json` is everybody in a file with contacts.

Search sees the same text, without what is hidden from people, so nobody finds a file by words that they cannot see in it. A file also has the fact `type`, such as `pdf` or `office`. One that is damaged or has a password is still found by its name.

## Logs

A log opens at its end and follows it. That works the same for one of 2 KB and one far larger than memory, because nobody ever reads all of it: the screen asks for some 100 KB around what somebody looks at.

| Read | To get |
| --- | --- |
| The file with `from` and `to` | These bytes. For a `.log.gz` the same on `inside/harbor.log`. |
| `log.json` | How long the text is. What is packed is gone through once, a step each time somebody asks, and this says how far it is. |
| `log/find/0/900000/tide` | Where `tide` stands in lines that start in these bytes, once for each line, in any letter case |
| `log/lines/0/900000/tide` | The same with the text of the lines, and at most 200 at a time |
| `log/find-exact/…`, `log/lines-exact/…` | Only with these very letters |

An answer says up to where it `looked`. If that is less than what was asked for, go on from there. The words are written as in an address, so `/` is `%2F`.

**What is packed cannot be read from the middle**, because every piece may repeat something from the 32 KB before it. So the server goes through it once and keeps places in memory where reading can begin, 4 MB apart at first. After that, any part costs as much as the way from the place before it. This happens in the process for files from strangers, like everything that unpacks.

**What a line says about itself** is worked out on the screen, from how programs really write logs: some twenty ways to write a time, and levels as words, letters, numbers and in JSON. What is not certain is left alone.

**Repeated lines** are one line with a number. Lines that differ only in the time count as the same, and only if the time stands where logs have it, at the start or under a name such as `time`, and every other letter is the same. A stack trace belongs to the line before it and is folded with it.

**A file that changed while it was open** is compared at its start and where its end was. If both are the same, there is more of it. If not, it was cut short or replaced, and the page says so. Whoever was reading further up keeps what they had until they want the new one.

## Pictures

A browser draws a picture by itself if it can. Whenever one pixel of it is larger than one of the screen it is sharp, and otherwise smooth, whatever its size.

If a browser cannot draw it, the server makes a copy that every browser can. The copy is only kept in memory, has exactly the access of the picture, and never takes its place: comments, versions and downloads are those of the original, and the page says that this is a copy.

| Format | Chrome, Edge, Firefox | Safari | The copy is made from |
| --- | --- | --- | --- |
| PNG, JPEG, GIF, WebP, AVIF, SVG, BMP, ICO | Drawn | Drawn | |
| HEIC, HEIF, as iPhones take photos | A copy | Drawn | The photo itself, with its colors and the right way up |
| TIFF | A copy | Drawn | The first page |
| DNG, CR2, CR3, NEF, NRW, ARW, SRF, SR2, ORF, RW2, RAF, PEF, SRW and other files of cameras | A copy | A copy | The largest finished picture that the camera put inside. What the sensor saw is not developed. |
| Photoshop (`.psd`, `.psb`) | A copy | A copy | All layers together, as Photoshop saves them for others |
| TGA, DDS, QOI, PPM, PGM, PBM, PAM | A copy | A copy | The picture itself. One with few pixels, such as a texture, stays exact. |

A picture is unpacked in the process for files from strangers. One with more than 64 million pixels, or that would take more than 400 MB, is refused.

## Films and sound

The browser plays them, and what it plays differs. If it does not know a format, the page says which one it is and where it plays.

| Format | Chrome, Edge | Firefox | Safari |
| --- | --- | --- | --- |
| MP4 or MOV with H.264 and AAC | Yes | Yes | Yes |
| MP4 or MOV with HEVC, as newer iPhones film | On most Macs and Windows computers | On some | Yes |
| WebM with VP8, VP9 or AV1 | Yes | Yes | VP8 and VP9. AV1 on newer devices |
| MKV | If it holds one of the above | On some | No |
| MOV with ProRes | No | No | On a Mac |
| AVI, WMV, FLV, MPEG-1 and MPEG-2, DVDs, AVCHD, DivX | No | No | No |
| MP3, WAV, FLAC, AAC, M4A | Yes | Yes | Yes |
| Ogg Vorbis, Opus | Yes | Yes | On newer devices |
| Apple Lossless, AIFF, CAF | No | No | Yes |
| WMA, AMR, APE, WavPack | No | No | No |

These come from what the makers of the browsers say, and from trying some of them. We did not try every one.

**If `ffmpeg` is installed on the server**, the page offers to make a copy that plays everywhere: MP4 with H.264 and AAC, at most 1920 pixels on a side. We neither bring it nor ask for it. Without it there is the download.

- It is made only when somebody asks, one at a time, with half of the cores, and stops when nobody has waited for a minute.
- It is a file in a folder that goes when the server stops. All copies together take 8 GB, and then the oldest go.
- ffmpeg is a large program that reads files from strangers. It gets an empty environment, may open files and nothing on the network, and only takes formats that hold everything themselves. A playlist or a list of other files is refused, because it could name any file of the server. Unlike our own readers it is not kept from opening files, so install it only if you want this.

## Files with settings

JSON (also with comments, `.jsonc` and `.json5`), YAML, TOML, `.properties`, `.ini` and XML open as values, each with what fits it: a switch, a number, a text, a day, a color. The code is one press away, and which of the two somebody used last is kept with their account for each format.

**A change never touches anything else.** [`crates/nbk-settings`](../crates/nbk-settings/src/lib.rs) finds where each value stands, and answers with the few letters to put somewhere else. Then it reads the file with that change once more, and compares every other value. If one of them would be different, or the new one would not be read as what was meant, nothing is written. So comments, order, quotes, `1.0`, `0x1F`, line ends and a missing line break at the end stay as they are.

It changes values, and adds to or takes from a list of single values. For everything else there is the code. What cannot be changed safely is shown with the reason and leads to its line: an alias, a tag, text between elements in XML.

**The server and the browser run the same code.** In the browser it is 380 KB of WebAssembly that comes with the first such file, see [`packages/settings`](../packages/settings/README.md). The values are drawn from the text of the code editor and change that text, so there is one undo, and several people can be in it at once.

**For AIs and scripts** the action `set_value` does the same, over the API, `nbk` and MCP:

```sh
nbk do /booking/settings.toml set_value at=/weather/close_above value=6
nbk do /web/compose.yaml set_value at=/services/web/image typed=nginx:1.21
nbk do /web/compose.yaml set_value at=/services/web/ports does=add value='"8080:80"'
nbk do /web/compose.yaml set_value at=/services/web/ports/0 does=take
```

An address is a [JSON Pointer](https://www.rfc-editor.org/rfc/rfc6901): `/services/web/ports/0`, with `~1` for a `/` in a name. In XML an attribute is `/web-app/@version`, the text beside attributes `/web-app/port/text()`, and the second of several `/project/dependencies/dependency[2]/version`. If there is no such address, the answer says which names there are, and never a value. `value` is JSON, so `"no"` stays a text. `typed` is what somebody would type. The activity list says where something changed and not what it says, because files like these have passwords in them.

| Format | What is special |
| --- | --- |
| JSON | Comments and a comma after the last item are fine, since many programs write `.json` files with them |
| YAML | A text that any reader could take for something else gets quotes: `no`, `1.20`, `22:22`, a day. `|` and `>` keep their way of breaking lines. A closing `]` right below its name is accepted, as most programs do |
| `.properties` | Letters beyond ASCII are written as `\u00e9`, unless the file has others already |
| `.ini` | Lines that go on below, and names without a value, are for the code |
| XML | Only what every program reads the same: attributes, and elements with nothing but text |

On some 7,000 files that other programs left on a Mac, 20,000 changes were compared with what Python's parsers for JSON, YAML, TOML, XML and INI read before and after. None changed anything else. `cargo run -p nbk-settings --example sweep` writes such changes down for another program to compare.

## Archives

A `.zip` is browsed like a folder: into it, up again, and what is in it opens like any other file. So do `.tar` and `.tar.gz`.

- **Nothing is unpacked to look at it.** A zip has its list at its end, so only that is read, whether it has 40 KB or 40 GB. It is kept in memory, and so opening the next file in it reads nothing again.
- **Only what somebody reads is read.** A film that a zip holds as it is can be watched from its middle at once. One that is packed is gone through up to there the first time, and after that it starts from the nearest of the places that were kept, as with [logs](#logs).
- **Archives in archives** work the same way, up to four deep, and none of them is unpacked whole.
- **A file is what it was when it was packed, or it ends in an error.** Its length and its sum are checked by whoever reads all of it.

Some archives are made to hurt. One of 400 KB can hold 400 MB of zeros, or gigabytes. It costs only what somebody reads of it, and what is made from a whole file, such as its text, stops at 128 MB. A path such as `../../etc/passwd` becomes `etc/passwd`. A path with more than 200 folders, or longer than 4,096 letters, is left out, and the page says that something is missing. What an archive says about its own sizes is never believed.

`.7z` and `.rar` are not opened, see [below](#what-we-do-not-read-and-why).

## HTML from strangers

A page is built anew out of what is on a list of elements, attributes and styles. What is not on it is gone, whether it looks harmless or not.

- **Nothing runs and nothing loads.** No scripts, forms, frames, SVG or style sheets. Every picture from outside is taken out and listed with its address and size, and its place is marked so it can be put back.
- **Styles are applied by us** and written on each element. Selectors with tags, classes and IDs are understood, and `@media` for the width that was asked for. Everything else is left out, such as `:hover`.
- **Hidden text comes apart.** Text can be there for an AI that reads along and invisible to people. We work out what can be seen from the same styles that we pass on: not shown, too small, too faint, the color of what is behind it, or spelled in invisible characters.
- **Tricks that move, cover or cut off text are taken out**, so that the text simply shows up. A box is always as large as what is in it, nothing is pushed further to the side than two thirds of the page, and nothing is half see-through.
- **Colors and sizes are written our way.** A browser may understand something else than we do, or nothing, so it gets what we understood and not what the page said.
- **Links say where they really lead**, next to the text a person sees. A name in front of the server is left out, and invisible characters are spelled out.
- **It checks itself.** Leaving something out can change how a browser puts the rest together. So the result is read again, until it comes out the same, and everything we say is about that.
- **Pictures inside a page have a size.** A file of 48 KB can take three gigabytes to show. What is larger than 64 million pixels, all together, is left out.
- **There is an end to it.** A page made to be endless work is given up, and the mail around it can still be read.

[`tools/browsers.ts`](../crates/nbk-formats/tools/browsers.ts) looks at this in Chromium, WebKit and Firefox. It opens [pages made to run or load something](../crates/nbk-formats/tests/hostile.txt), as sent and cleaned, also in the frame of the Mail app, and counts what they do. It compares how each browser reads thousands of broken pages with how we wrote them. And it compares what we say about [hidden text](../crates/nbk-formats/tests/hiding.txt) with the pixels. Run it after changing anything about HTML.

Show the result in a frame from `srcdoc`, with a `sandbox` that does not have `allow-scripts`, all the same. What we say is hidden is worked out for such a frame. Give it a policy that loads nothing: `default-src 'none'; style-src 'unsafe-inline'; img-src data:`, plus our own address once somebody asks for the pictures.

What this cannot tell: words in a picture, text that is only white on a dark picture that was not loaded, and text that is plain to see and lies.

## Office files

They are zip files with XML inside, and we read that ourselves. This is for reading and searching, and it is not a picture of the page: fonts, colors, page breaks and charts are left out. Word files can also be [changed](#changing-word-files). The others are edited in the program that made them.

- Numbers in a sheet look as they do in Excel where it matters: days, times and percent. Other formats, such as money, show the plain number. Formulas show their last result.
- A sheet gives at most 20,000 rows and 200 columns, and the document says that there was more.
- As a document, long gaps and empty first columns are left out. As a table on the screen, every cell stays where it is, so `B12` is also `B12` in Excel.
- Text that is hidden in Word, or white, or tiny, comes apart from the rest, as it does for HTML. Hidden sheets and slides are kept, and say that they are hidden.
- Deleted text that Word still keeps is left out. Added text is there.

## Changing Word files

A `.docx` opens on its pages, and whoever has Write can change it there: text, bold, italic, underlined and struck through, styles such as headings, lists, links, tables and their cells, pictures, undo. It saves by itself as a new version. The code is [`packages/word`](../packages/word/README.md), and the pages are drawn by the open part of [EigenPal's docx-editor](https://github.com/eigenpal/docx-editor), version 2.45.1.

**What nobody touched stays as it was, byte for byte.** The editor writes the whole file anew. Before anything is saved, we compare it with the file as it was. Every part that still means the same gets its old bytes back. In a part that changed, every paragraph, table row and run that means the same gets its old text back.

**What saving would lose is said before the first change.** Right after opening, the file is saved once with nothing changed, and compared. If something is missing, the page says what, and offers to edit a copy. So nobody had to think of every feature Word has. In all 24 files below, nothing was missing. A signature is always named, because it only fits the file as it is, and it is taken out once something changes.

**The file cannot do anything.** It is only opened in a frame without an address, which has no way to the app, its cookies, our server or any other. Its policy lets it load nothing, and the app hands it fonts by name from a fixed list. A test opens a file full of scripts and outside addresses, and tries ten ways out of the frame, in Chromium and WebKit.

**Two people.** Whoever comes second sees who is editing. A change from somebody else shows up by itself. If both change it at once, whoever saves second gets their version as a copy beside it. Nothing is overwritten.

### The 24 files

Each was opened in the browser, a word was typed, and it was saved. Then every part was compared with the file before, by our own code and by a second program written only for this. macOS's `textutil` read the same words in both, except for the typed one. LibreOffice drew the same number of pages, and only the line with the word looked different. "Kept" means that the typed word is the only difference in the whole file.

| File | What is in it | After the change | On the first page |
| --- | --- | --- | --- |
| `styles` | Own styles, theme colors, borders, tabs, spacing, a glow, hidden text | Kept | All but the glow |
| `lists` | Three levels, a list that starts again at five, bullets | Kept | All |
| `tables` | Merged cells both ways, a table in a table, text on its side, a fixed row | Kept | All |
| `pictures` | In the line and beside the text, turned, cut, one from another server | Kept | All. The one from outside is a gray box, and nothing asks for it |
| `sections` | Tall and wide paper, columns, other headers on the first and on even pages, page numbers | Kept | All |
| `notes` | Footnotes and endnotes | Kept | All |
| `comments` | Comments with an answer, marked as done, and who wrote them | Kept | Not shown |
| `tracked` | Text put in, taken out and moved, changed looks, a new row | Kept | What was put in. What was taken out is not shown |
| `fields` | Table of contents, page and other references, dates, a box to tick | Kept | All |
| `controls` | Fields to fill in, tied to data in the file, a list to choose from, a date, a section that repeats | Kept | All |
| `fonts` | A font inside the file | Kept | Another font, since this one is not a real one |
| `rtl` | Arabic, Hebrew, mixed directions, reading aids for Japanese | Kept | All but the reading aids |
| `equations` | A fraction, a power, a sum | Kept | All |
| `unknown` | Elements and parts that no program knows, a web page and a sheet inside, notes of other programs | Kept | What Word itself would show in place of them, not the web page and the sheet |
| `poi-60316` | A CV made from a template, 27 fields to fill in | Kept | All |
| `poi-PageSpecificHeadFoot` | Two headers and two footers, with tables | Kept | All |
| `poi-chartex` | Eight charts, six of them the older kind | Kept | Gray boxes that say so |
| `poi-checkboxes` | Nine boxes to tick, in text, a table and a text box | Kept | All |
| `poi-delins` | 36 tracked changes from Word | Kept | As above |
| `poi-drawing` | 227 paragraphs, 12 tables, a file inside, pictures in an old format | Kept | All we looked at |
| `poi-form_footnotes` | A form with 56 merged cells and 178 parts of fields | Kept | All we looked at |
| `poi-shapes-with-text` | Shapes, a group, an arrow, text boxes | Kept | All |
| `poi-word-extensions` | The newest additions of Word | Kept | All but the comment |
| `pyd-comments-rich-para` | Comments with formatting | Kept | Not the comments |

The first 14 are made by [our own code](../packages/word/test/made.ts). `poi-` files are from the tests of Apache POI (Apache-2.0), and the `pyd-` file is from python-docx (MIT). `pnpm --dir packages/word check` does all of it again, and `KEEP=folder` keeps the files and a picture of each.

A file of 5,000 tables inside each other is refused, and its text is shown. If one bookmark is all around a word and somebody replaces the whole word, the bookmark goes with it.

### Where it is not used

- **On a phone**, in an archive, and for `.docm`, the text is shown as before.
- **If it cannot be opened**, such as with a password, the page says why or shows the text.
- **Changes are not marked.** If a file is set to mark changes, the page says that ours are saved without a mark.

## PDF

A PDF only says which letter goes where. Words, lines and tables are worked out from that, so this is a good guess and not a promise. A browser shows what the page looks like. This is for searching, and for an AI.

- The order in which a program wrote the text is kept, since that is nearly always the order in which people read it. So two columns come one after the other.
- What stands at the edge of nearly every page is left out, such as "Page 3 of 10".
- The list of places at the end of a PDF is often wrong, so we search the whole file for its parts. A damaged file gives what is still there.
- Scanned pages are pictures. If the scanner added the words it found, we read those. If not, there is no text, and we say so.
- Text without color is only taken for the words of a scan if there is a picture and hardly any other text. Otherwise it comes apart, as hidden text.
- PDFs with a password are not read yet, and neither are those that open without one and only forbid printing.

**On the screen** a browser on a desktop shows a PDF with its own viewer. Phones and tablets show the first page or nothing, so there we draw the pages with Mozilla's `pdf.js`, which is also in Firefox. It is only loaded when somebody opens a PDF there. Its text can be selected, links lead to the web and to other pages, and nothing in a PDF is run.

Compared with `pdftotext` on eleven files from Chromium, Ghostscript, macOS and `mandoc`, we find 90 to 100% of the same words, and at least 99% of ours are in its text too. Part of the rest is what we leave out at the edges. A manual of 1.9 MB took 0.1 seconds.

## Exports of other services

`export` reads what Slack, Trello, Notion and Google give people who take their things out, for [importing](IMPORT.md). `service` says which of them a file is from.

- **A large export is read in pieces**, each in a process of its own: first what channels there are, then 500 messages at a time. A day of messages is read bit by bit, so a file far larger than memory is fine.
- **Cells of a Notion database** say more than their letters: a relation is `Plover (https://www.notion.so/…)`, and a date has an end and a zone. `cells.rs` lists how each is written. A column only counts as one if every cell of it fits.
- **Links between pages of Notion** are told apart from the text, by the path or the ID they lead to. So whoever imports can put the real places in.
- **An archive stays where it is.** `bits` takes files out of a stretch of a zip, hundreds at a time, so whoever imports reads only what is needed from one of 50 GB. This is for Google.
- **Which picture a JSON file is about** is not simple: Google cuts names off, moves the number of a second `boat.jpg`, and has changed the ending. `photos.rs` lists the ways.
- **Slack's own marks become Markdown**, and whatever would mean something in Markdown and did not in Slack is escaped.
- **Nothing in it can lead into our own tree.** `node:dana` in a text would mention Dana, so every pointer like that is broken, also in names and in code, and links only lead to the web.
- **The key in the addresses of files is taken out.** Slack puts one there that opens every file of the workspace.
- One odd message, card or day costs only itself, and is counted.

## What we do not read, and why

| Format | Why not |
| --- | --- |
| `.doc`, `.xls`, `.ppt` | From before 2007. Each is a small file system with its own binary format. Good readers are entire office suites. |
| `.pages`, `.numbers`, `.key` | Apple does not describe them, and they change. Most have a picture of the first page inside. |
| Small copies of AVIF | Every browser shows them, and they are small already. |
| JPEG XL, OpenEXR, Radiance | Each takes another library, for something few people have. |
| Pictures from a video | The same. A browser can show them. |
| `.rar`, `.7z`, `.xz` | A large library or a restrictive license, for something few people send. |
| Files with a password | We would have to ask for it and handle it. |

## Reading a file from somebody else

```rust
let formats = nbk_formats::Apart::this_program()?;
let mail = formats.mail(bytes).await?;
```

`Apart` starts our own program again for each file, asks it one question, and ends it. The program's `main` has to call `nbk_formats::apart::serve_if_asked()` before anything else. On a phone, where a program cannot start another, the readers are called directly.

| A file that | Gives |
| --- | --- |
| Crashes the reader | An error. The reader's last words are kept for a log. |
| Keeps it busy | An error after 10 seconds of work, or a minute if the computer is busy with something else. A copy of a picture may take three times as long |
| Fills the memory | An error at 512 MB, for a copy of a picture at 768 MB. A photo of 48 megapixels takes 430 MB and 1.4 seconds |
| Has an endless answer | An error at 64 MB |
| Tries to open files, use the network or start a program | Nothing to reach. The reader gives those up before it looks at the file. |

**What a file is** gets decided without a process where that only takes comparing bytes: files that say it in their first ones, such as a PNG, and texts in UTF-8. The search index asks this about every file in the organization. A zip, an older encoding and everything else goes to the reader.

The limits can be set for each use. A test starts a reader that misbehaves in each of these ways.

- **Linux and macOS** keep all of these limits. macOS does not count small pieces of memory, so there the reader also watches itself.
- **Windows** has only the limits on time and output so far, and was never tried.
- This is not a full sandbox. The reader can still ask the system for things that need no open file.

## How fast

Measured on an M4 Max while many other builds were running (load 210 to 280 on 16 cores), so an idle computer should do better. Files are made up. `cargo run --release -p nbk-formats --example speed` repeats it.

| | Size | Middle of several runs | Fastest |
| --- | --- | --- | --- |
| A mail | 9 KB | 0.02 ms | 0.01 ms |
| The same, in a process of its own | 9 KB | 5.7 ms | 3.4 ms |
| A mail with a large attachment, in a process of its own | 24.5 MB | 114 ms | 71 ms |
| A calendar of 20,000 events | 5.2 MB | 261 ms | 250 ms |
| 20,000 contacts | 2.8 MB | 846 ms | 499 ms |
| A mailbox of 20,000 messages, headers only | 178 MB | 793 ms | 774 ms |

So a process for each file costs a few milliseconds. An import of 200,000 messages spends most of its reading time on starting processes, spread over half the cores.

## What we use from others

`html5ever`, from the Servo browser, reads HTML. Being safe depends on seeing a page exactly as a browser does, so this is no place for our own parser. The list of what may stay is ours. The usual library for that, `ammonia`, brings 57 packages, and cannot tell hidden text or mark pictures.

`miniz_oxide` unpacks what a part of is read, since it can stop between two blocks and begin again there. `regex` looks for words in logs, because it knows that `Ä` and `ä` are the same and still goes through a gigabyte in about a second.

`heic` unpacks photos of iPhones. It is written in Rust without `unsafe`, and shares our license. The usual one, `libheif`, is a large library in C that would have to be built along. HEVC, the way these photos are packed, is covered by patents in some countries. Whoever ships a product with it should look into that.

`mail-parser` reads mail, because MIME and forty text encodings are hard to get right. It stays at version 0.11, since 1.0 needs a newer Rust than ours. `quick-xml` and `flate2` take apart the XML and the compression of office files, and what the pieces mean is our own code. The same goes for PDF: the usual libraries bring 53 to 60 packages, most of them for things other than text. So are zip and tar, which are a few hundred lines.

Calendar and contact files are read by our own code. They share one simple form, and this way we keep everything in them.
