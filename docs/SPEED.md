# Speed

How node.black behaves with a very large organization, measured from the outside: through HTTP and the WebSocket of a running `nbk serve`, the way a browser uses it.

**In short.** With 2 million files and folders, an inbox of 200,000 letters and 50 people at once, nearly everything answers within a few hundredths of a second. A change reaches somebody else's browser in 1 to 2 ms. Sorting a folder of 50,000 files by date is the one thing a person would wait for. The server takes 69 MB of memory after the start and 811 MB after all of this.

## The numbers

The usual time, then the slowest 1%, then the first time after a start with nothing in memory. **Bold** is over what a person notices: about 0.1 seconds for something they press, and 1 second for opening something large.

| What | Size | Dana | Vera | Noor |
| --- | --- | --- | --- | --- |
| **Opening** | | | | |
| Start the server | everything | 278 ms / 281 ms / 1.1 s |  |  |
| Start the web app |  | 4.7 ms / 9.2 ms / 7.5 ms | 4.7 ms / 11 ms / 8.9 ms | 4.8 ms / 10 ms / 7.4 ms |
| A folder | 50,000 files | 25 ms / 50 ms / 75 ms | 28 ms / 49 ms / 263 ms |  |
| Scroll it to its end | 500 pages | **1.8 s / 1.9 s** | **1.9 s / 1.9 s** |  |
| Sort it by date | 50,000 files | **1.7 s / 1.7 s / 8.5 s** | **1.6 s / 1.6 s / 8.3 s** |  |
| The calendar | 20,000 events | 18 ms / 25 ms / 104 ms | 18 ms / 24 ms / 96 ms |  |
| The inbox | 200,000 letters | 86 ms / 93 ms / 1.1 s | 87 ms / 90 ms / 1.0 s |  |
| A table | 100,000 rows | 11 ms / 16 ms / 121 ms | 11 ms / 16 ms / 120 ms |  |
| Until every row can be reached | 100,000 rows | 652 ms / 660 ms | 657 ms / 665 ms |  |
| Sort it by a formula | 100,000 rows | 571 ms / 580 ms | 575 ms / 581 ms |  |
| A channel | 100,000 messages | 97 ms / 101 ms / 385 ms | 113 ms / 117 ms / 385 ms |  |
| A repository | 100,000 commits | 402 ms / 406 ms / 489 ms | 416 ms / 425 ms / 456 ms |  |
| The notices | newest 100 | 30 ms / 35 ms / 231 ms | 1.9 ms / 4.5 ms / 131 ms | 0.7 ms / 0.8 ms / 7.2 ms |
| What happened lately | newest 30 | 1.8 ms / 2.4 ms / 12 ms | 18 ms / 20 ms / 619 ms | 17 ms / 17 ms / 46 ms |
| Shared with me |  | 0.3 ms / 0.5 ms / 3.7 ms | 13 ms / 15 ms / 642 ms | 0.8 ms / 5.4 ms / 5.6 ms |
| **Searching** | | | | |
| A common word | in a third of the texts | 8.7 ms / 11 ms / 82 ms | 6.5 ms / 7.8 ms / 72 ms |  |
| Two of them |  | 25 ms / 28 ms | 20 ms / 21 ms |  |
| A rare word |  | 1.9 ms / 2.5 ms | 1.4 ms / 1.8 ms |  |
| A typing mistake |  | 3.0 ms / 3.7 ms | 2.8 ms / 3.4 ms |  |
| The first three letters |  | 8.7 ms / 9.9 ms | 11 ms / 12 ms |  |
| What only somebody else can open | nothing is found | 1.0 ms / 1.4 ms | 0.9 ms / 2.4 ms |  |
| Ask for every file there is | one page |  |  | **17 s / 17 s** |
| **Changing** | | | | |
| Rename a file, until another browser hears | 50,000 files | 1.1 ms / 2.0 ms | 1.1 ms / 1.6 ms |  |
| Send a message, until another browser hears | 100,000 messages | 1.9 ms / 2.9 ms | 1.9 ms / 3.0 ms |  |
| Make a file | 50,000 files | 1.8 ms / 3.4 ms | 1.7 ms / 4.8 ms |  |
| Change a cell | 100,000 rows | 2.1 ms / 2.9 ms | 1.0 ms / 3.6 ms |  |
| Add an event | 20,000 events | 1.4 ms / 4.2 ms | 1.2 ms / 1.9 ms |  |
| Archive a conversation | 200,000 letters | 1.9 ms / 4.8 ms | 1.7 ms / 3.8 ms |  |
| Share a folder, until the other one hears | 95,000 things | 0.8 ms / 7.4 ms |  |  |
| Take that back | 95,000 things | 1.2 ms / 1.7 ms |  |  |
| Move it | 95,000 things | 2.4 ms / 7.7 ms |  |  |
| Throw it away | 95,000 things | 0.9 ms / 1.4 ms |  |  |
| Undo that | 95,000 things | 1.6 ms / 2.0 ms |  |  |
| **Devices** | | | | |
| A new device asks where to begin |  | 5.4 ms / 11 ms | 18 ms / 24 ms |  |
| One that was away | 1,000 changes | 58 ms / 65 ms | 54 ms / 59 ms | 12 ms / 14 ms |
| Gets a whole channel | 100,000 messages | **1.1 s / 1.2 s** | **1.2 s / 1.2 s** |  |
| Looks into every folder of a large one | 95,000 things | **3.6 s / 3.6 s** |  |  |

| 50 people at once, for 3 minutes | Usual | Slowest 1% |
| --- | --- | --- |
| Open a folder | 15 ms | 26 ms |
| Look at the table | 9.7 ms | 15 ms |
| Send a message | 3.5 ms | 5.5 ms |
| Open the channel | 1.5 ms | 2.5 ms |
| Look at the notices | 1.3 ms | 3.9 ms |
| Search | 13 ms | 66 ms |
| Read a file | 0.9 ms | 2.1 ms |

**Where they are from.** One run on 25 December 2026, on a Linux machine of GitHub: 4 cores of an Intel Xeon 6975P-C, 15 GB of memory. The program was `main` of that morning together with #191, #197 and #238, which were merged around that time. It was not `main` itself, and #263 and later changes were not in it.

**What to be careful with**
- **The client ran on the same computer.** So there is no network in any number, and no drawing.
- **The disk was fast.** A change waits for it, and here that was under 2 ms. On a disk that needs 10 ms for a flush, every change takes at least that. The run also says that one flush took 50 ms. That was right after 9 GB had been unpacked, and cannot have been so later on, or no file could have been made in 2 ms. With smaller stores one flush took 0.4 to 0.7 ms.
- **On a Mac only a small store was measured,** with 22,000 files. There it was like Linux for looking, and up to twice as slow for what waits for the disk.
- **An hour of use** was three minutes, in which each of the 50 people did about 120 things.

## Straight from computer to computer

A film of 5 GB that somebody puts into a folder two others keep in step, with a line to the server of 1 Gbit/s and 10 ms. Three real `nbk sync` and `nbk serve`, all on one Mac that was busy with other work, on 25 December.

| | From the server | From [the next desk](DESIGN.md#straight-from-the-next-desk) |
| --- | --- | --- |
| Until it is on the server | 96 s | 95 s |
| After that, until both have it | 84.5 s | **19.8 s** |
| What the server sent for that | 10,001 MB | **1 MB** |

The line is all that counts in the first column: at 100 Mbit/s it is 13 minutes. In the second, it was the Mac: 250 MB a second to each, which is more than a cable of 1 Gbit/s carries. The film is encrypted on the way, hashed twice, and written to the disk.

Many files at once, that two computers get and a third one has. In seconds, until the last one is in the folder:

| | 100 Mbit/s, 20 ms: server | others | 1 Gbit/s, 10 ms: server | others |
| --- | --- | --- | --- | --- |
| 300 files of 64 KB | 11.5 | 11.4 | | |
| 200 files of 256 KB | 18.3 | **6.6** | 12.5 | 11.4 |
| 100 files of 1 MB | 17.3 | **9.5** | 7.1 | 7.0 |
| 32 files of 4 MB | 22.1 | **4.0** | 2.8 | **1.4** |
| 32 files of 16 MB | | | 9.2 | **3.5** |

So it is worth it from 256 KB on, and that is where it begins. Below that, a file takes as long to ask for as to send. Where the times are the same, most of them is putting the files into the folder, which the engine does at its own pace.

**20,000 files of 10 KB** come from the server either way, 463 MB over a line of 100 Mbit/s for two computers. That took 451 s with `--no-direct`, and 633 s in a second round without it, on a server that had moved all of them once already. With 2,000 files and the two in turns there is no difference to speak of: 44.5 and 47.6 s with `--no-direct`, 48.7 and 47.6 s without. The 20,000 were not tried in the other order.

It is measured with [`measure.py`](../crates/nbk-direct/speed/measure.py), such as `python3 -I measure.py target/release/nbk film:5000 125 10 after`.

## What is slow, and why

| What | Why |
| --- | --- |
| Sorting a large folder by date or size | The app brings the whole folder and sorts it, because the server only lists by name. |
| Asking for every file, as somebody who can open little | The server goes through all files there are and leaves out what is closed. No app asks this. A program or an AI could. |
| The first look at something large after a start | It comes from the disk. The next one is quick. |

## What was repaired on the way

| What | Before | After |
| --- | --- | --- |
| What happened lately, for somebody with one folder (#191) | 5.2 s with 250,000 nodes, and more with everything that ever happens | 17 ms with 2 million |
| Archiving a conversation (#197) | 47 ms in an inbox of 20,000 letters, growing with it | 2 ms in one of 200,000 |
| A letter that comes in (#197) | 30 ms on the way to 20,000 letters, growing | 3 ms, the last of 200,000 like the first |
| The search index, once a store with 22,000 files was filled (#238) | Another 31 s | Another 9 s |
| Going through everything in a folder of 50,000, as deleting and the search index do (#179) | 12.4 s of work in SQLite alone | 0.09 s |

One repair made a test of access fail now and then. Behind that was a leak that had been there before: a folder that was limited in the very moment in which somebody listed it stayed open (#263).

## How it is measured

```sh
nbk demo --folder store --large nodes,files,rows,messages,events,mail,commits,people
# Stop it once it says where it is. Then, with Node 24 and nothing installed:
node packages/speed/src/measure.ts --nbk target/release/nbk --folder store --out results
```

The first line [makes the organization](DEMO.md#much-more-than-anybody-has), through the normal operations, so it is what people would have made. That took 22 minutes, and the search index another 11. The store has 9 GB. With `nodes=20000,files=2000` and so on it is a matter of seconds. `--cold` also measures the first time after a start, and needs `sudo` to empty the file cache.

[`measure.ts`](../packages/speed/src/measure.ts) asks what the screens ask, six things at a time like a browser, and a screen ends with its last answer. It does each thing up to 200 times. Three people are measured, because the good case alone says nothing:

| Who | What makes them hard |
| --- | --- |
| Dana | Can open everything except what is in other people's own folders |
| Vera | Was given some 500 small things one by one, a third of the folders with "only this folder", and each of the large things |
| Noor | Has one folder. Almost everything that happens is none of her business |

[`speed.yml`](../.github/workflows/speed.yml) does all of it on GitHub's machines, on Linux and on a Mac. It is switched off, because nothing of ours runs there any more. So these numbers were not measured again.

## Files on disk

What encrypting them costs, with `cargo run --release -p nbk-store --example files -- <new folder>`. The same work in a store that encrypts and one from before, taking turns. On an M-series Mac with a lot of other work going on at the same time, so compare the columns and not the numbers.

| What | Before | Encrypted |
| --- | --- | --- |
| Write 1 GB | 1.0 to 1.4 s | 2.1 to 3.9 s |
| Read 1 GB | 0.5 to 0.6 s | 1.1 to 3.3 s |
| Write 20,000 files of 8 KB, 8 at a time | 157 s | 171 s |
| Read them | 4.8 s | 4.3 s |
| Jump in a film of 1 GB, until the first byte | 0.02 ms, slowest 1% 0.08 ms | 0.1 ms, slowest 1% 0.5 ms |
| And the first MB after that | 0.09 ms | 1.5 ms |

Reading and writing large files is held up by the encryption, at 300 to 1,000 MB a second. That is faster than any network it goes out on. With small files nearly all of the time is waiting for the disk to save for certain, and that is the same.

Switching over an older store with 20,242 files and 2.3 GB took 21 minutes on the same busy Mac. Somebody who worked in it meanwhile read a small file in 0.25 ms instead of 0.08, and saved one in 40 ms instead of 13.
