# File formats

Status: mail, mailboxes, calendars, contacts and plain text are read. The rest is next. The code is [`crates/nbk-formats`](../crates/nbk-formats/src/lib.rs).

Each reader turns the bytes of a file into plain data. A screen, the search index and an AI all use the same answer.

## What is read

| Format | Gives | Also writes |
| --- | --- | --- |
| Text in any encoding | The text, its encoding, and whether some bytes made no sense | |
| `.eml` | People, subject, time, text, HTML as it was sent, every header, and every part with its name, type and size. One part can be read as a file, byte for byte. | |
| `.mbox` | A list page by page, and one message at a time. The file can be far larger than memory. | |
| `.ics` | Components, properties and parameters, with times, lengths, lists and rules made easy to read | Yes |
| `.vcf`, versions 2.1, 3.0 and 4.0 | The same, and a plain card with names, numbers and addresses | Yes |

**Nothing is dropped from `.ics` and `.vcf`.** Properties we do not know stay where they are. So a file can be read, changed in one place and written again.

**Damaged files say so.** A calendar with one bad line gives the rest, and lists the line. A file that stops halfway sets `cut`. An import should refuse such a file, or tell the person.

**HTML in a mail is as it was sent.** It is not safe to show. Cleaning comes with the HTML reader.

What a repeating event means is not decided here, and neither is which place `W. Europe Standard Time` is. That is for the calendar.

## Reading a file from somebody else

```rust
let formats = nbk_formats::Apart::this_program()?;
let mail = formats.mail(bytes).await?;
```

`Apart` starts our own program again for each file, asks it one question, and ends it. The program's `main` has to call `nbk_formats::apart::serve_if_asked()` before anything else. On a phone, where a program cannot start another, the readers are called directly.

| A file that | Gives |
| --- | --- |
| Crashes the reader | An error. The reader's last words are kept for a log. |
| Keeps it busy | An error after 10 seconds |
| Fills the memory | An error at 512 MB |
| Has an endless answer | An error at 64 MB |
| Tries to open files, use the network or start a program | Nothing to reach. The reader gives those up before it looks at the file. |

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

`mail-parser` reads mail, because MIME and forty text encodings are hard to get right. It stays at version 0.11, since 1.0 needs a newer Rust than ours. Calendar and contact files are read by our own code. They share one simple form, and this way we keep everything in them.
