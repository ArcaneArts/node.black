# Speed

How node.black behaves with a very large organization, measured from the outside: through HTTP and the WebSocket of a running `nbk serve`, the way a browser uses it.

**In short.** With 2 million files and folders, 200,000 letters and 50 people at once, nearly everything answers within a few hundredths of a second. NUMBERS-FOLLOW

## What a person notices

About 0.1 seconds for something they press, and 1 second for opening something large. Whatever is over that is **bold** in the table.

## The numbers

TABLE

## What is slow, and why

| What | How long | Why |
| --- | --- | --- |
| Sorting a folder of 50,000 by date or size | SORT | The app brings the whole folder and sorts it. The server can only list by name. |
| Asking for every file, for somebody with one folder | FIND | The server goes through all files there are and leaves out what is closed. No app asks this. A program or an AI could. |
| The first look at a large folder after a start | FIRST | It comes from the disk. The next one is quick. |

## What was repaired on the way

| What | Before | After |
| --- | --- | --- |
| The newest things that happened, for somebody with one folder (#191) | 5.2 s with 250,000 nodes, and more with everything that ever happens | 17 ms with 2 million |
| A letter that arrives, or is archived (#197) | 47 ms in an inbox of 20,000, and twice that in one of 40,000 | 2 ms in one of 200,000 |
| Making the search index, after a store with 22,000 files was filled (#238) | 31 s | 9 s |
| Going through everything in a folder of 50,000, as deleting and the search index do (#179) | 12.4 s | 0.09 s |

The last one was measured with SQLite alone, on a stand-in with the same table. The others are from the server on GitHub's Linux machines.

One of these repairs made a test of access fail now and then. Behind that was [a leak that had been there before](https://github.com/ArcaneArts/node.black/pull/263): a folder that was limited in the very moment in which somebody listed it stayed open.

## How it is measured

```sh
gh workflow run Speed                       # everything, on Linux and on a Mac
gh workflow run Speed -f macos=false        # only on Linux
gh workflow run Speed -f only=search        # only what has "search" in its name
gh workflow run Speed --ref some/branch     # before a repair is merged
```

It is only started by hand, and nothing waits for it. The table is on the page of the run, and all single times are in its artifacts. [`speed.yml`](../.github/workflows/speed.yml) does three things:

1. **Fills a store** with [`nbk demo --large`](DEMO.md#much-more-than-anybody-has): 2 million files and folders, a folder of 50,000 files, a table of 100,000 rows, a channel of 100,000 messages, a calendar of 20,000 events, an inbox of 200,000 letters and a repository with 100,000 commits. Everything goes through the normal operations, so it is what people would have made. A later run uses the same store and the same program again, unless their sources changed.
2. **Measures** with [`packages/speed`](../packages/speed/src/measure.ts), which asks what the screens ask.
3. **Starts over with nothing in memory** for whatever opens something, for the first time after a start.

Three people are measured, because the good case alone says nothing:

| Who | What makes them hard |
| --- | --- |
| Dana | Can open everything except what is in other people's own folders |
| Vera | Was given some 500 small things one by one, a third of the folders with "only this folder", and each of the large things |
| Noor | Has one folder. Almost everything that happens is none of her business |

- **Usual** is the middle of up to 200 times, and **slowest 1%** the time that 99 of 100 are not slower than. If there were fewer than 100, it says how many.
- **First time** is the middle of three, each right after a start with the file cache of the system emptied.
- A screen asks several things at once, six at a time like a browser. Its time ends with the last answer. Drawing is not in it.
- Until somebody else hears of a change is measured from the click to the message in another connection.
- The client runs on the same computer. So the way through a network is not in any number, and the client takes some of the processor.

To make the table for this page: `node packages/speed/src/page.ts linux/speed.json mac/speed.json`.
