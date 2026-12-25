# Speed

How node.black behaves with a very large organization, measured from the outside: through HTTP and the WebSocket of a running `nbk serve`, the way a browser uses it.

**There are no numbers here yet.** They come from the first run on `main`.

## What a person notices

About 0.1 seconds for something they press, and 1 second for opening something large. The tables mark whatever is over that.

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
