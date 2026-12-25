# The desktop app and synced folders

Everything here is for a Mac. The app also starts on Windows and Linux, and nobody has gone through these steps there.

A script did every step without a star, in the real app on a real server. It pressed the buttons itself and changed the files itself, and nobody looked at the windows meanwhile. **With a star, you are the first to do it.** Clicking, the menu of Finder and restarting need a person at a Mac.

## Get the app

GitHub builds it for a Mac with Apple silicon whenever something in it changes:

```sh
gh run download --name mac --dir /tmp/nbk-app $(gh run list --workflow Apps --branch main --status success --limit 1 --json databaseId --jq '.[0].databaseId')
open $(find /tmp/nbk-app -name '*.dmg')
```

Drag node.black into Applications. Or build it: `pnpm install && node apps/shell/app.ts main desktop --release --bundles app`. It is then in `apps/target/release/bundle/macos`.

Start the demo as [the guide](../QA.md) says, and leave it running. Its address is `127.0.0.1:4748` here.

## The first start

| | Do this | And this happens |
| --- | --- | --- |
| DESK-1 | Open node.black | A window asks "Where is your node.black?". Three dots are in the menu bar. macOS may ask whether the app can send notices. Allow it. Until now a script has only read the notices. |
| DESK-2 | Type `hello there` and continue. Then `127.0.0.1:9`. | "This is no address", and "Nobody answers at 127.0.0.1:9" |
| DESK-3 | Type `127.0.0.1:4748` and continue | It says that this address is not protected. The button now says "Go on without protection". Press it. |
| DESK-4 | Sign in as `sam`, with the password of the demo | "What should always be on this Mac?" Sam's own folder is chosen already. Below is how much room there is. |
| DESK-5 | Also choose `booking`, and press Done | The app opens. In Finder, your home has a folder `node.black` with `sam` and `booking` in it, as ordinary files. |

## Both ways

Keep Finder with `~/node.black/booking` and the app with `booking` beside each other. A browser at `http://localhost:4748`, signed in as Sam, does as well as the app.

| | Do this | And this happens |
| --- | --- | --- |
| DESK-6 | Open `how it works.md` with any editor, change a line and save | The app shows the change within a few seconds |
| DESK-7 | Drag a file and a folder from somewhere into `~/node.black/booking` | Both are in the app |
| DESK-8 | Make a new file in `booking` in the app | It is in Finder |
| DESK-9 | Rename it in the app | It has the new name in Finder |
| DESK-10 | Throw it away in Finder | It is in the trash of the app, and can be put back there |
| DESK-11 * | Click the dots in the menu bar | A small window: "Everything is in step", what changed last, and the folders with their places |

## Without a connection

| | Do this | And this happens |
| --- | --- | --- |
| DESK-12 | Put a large file into `booking` in Finder, and stop the demo with Ctrl+C right after | The small window says "No connection" |
| DESK-13 | Change `how it works.md` in Finder, and make a new file there | "2 changes go out when it is back". The number can be another one, because the large file may count. |
| DESK-14 | Start the demo again with `nbk demo`, without `--reset` | "Everything is in step". All of it is on the server, and the large file is whole. |
| DESK-15 | Stop the demo. Change `settings.toml` in Finder. Start the demo, and change the same file in a browser at once. | Both versions are there. The one from this Mac has its name in brackets. The small window says so, and so does a notice. |

## Pause, and off this Mac

| | Do this | And this happens |
| --- | --- | --- |
| DESK-16 | In the small window, press the two bars and choose "For an hour". Change a file in Finder. | "Paused", and when it goes on. The change does not go out. |
| DESK-17 | Press "Go on" | It goes out |
| DESK-18 | In the app, open `booking` and switch "Always sync" off | The folder leaves Finder. On the server nothing is missing. |

## A folder you have

| | Do this | And this happens |
| --- | --- | --- |
| DESK-19 * | Right-click any folder of yours in Finder and choose "Sync with node.black". It can be under "Services". | It stays where it is. A notice says that it is syncing, and that only you can open it. In the app it is in Sam's own folder. |
| DESK-20 | Change something in it on either side | It arrives on the other |
| DESK-21 | In the app, open the menu of `workshop` and choose "Sync a folder here" | It asks for a folder, and syncs it into `workshop`. The notice says that everybody who can open that can see it. |
| DESK-22 * | In the menu of a synced folder in the app, choose "Show the files" | Finder shows it |
| DESK-23 | In the small window, open the menu of one of these folders and choose "Stop syncing" | The files stay on both sides, and changes do not travel any more |

## Without a window

| | Do this | And this happens |
| --- | --- | --- |
| DESK-24 * | Close the window of the app. Change a file in `~/node.black/sam`. | The app leaves the Dock. The dots stay, and the change arrives in a browser. |
| DESK-25 * | In the menu of the small window, switch on "Start with this computer". Restart the Mac. | The dots are there, without a window |
| DESK-26 * | `open "nodeblack:http://localhost:4748/booking"` in a terminal | The app comes to the front, at that folder |

## Signing out, and being cut off

| | Do this | And this happens |
| --- | --- | --- |
| DESK-27 | Sign out in the app. Change a file in `~/node.black/sam`. | The small window says "Signed out". The files stay, and nothing goes out. |
| DESK-28 | Sign in as `jo` and press Done | Jo has a folder beside Sam's. Nothing of Sam goes to the server. |
| DESK-29 | Sign out, and sign in as `sam` again | It is not asked again what to keep. The change from DESK-27 goes out. |
| DESK-30 | Stop the demo. Make a new file in `~/node.black/sam`. Quit the app, start the demo, and in a browser, under what is connected to Sam's account, switch this Mac off. Open the app. | "This Mac was cut off". What the server has is gone from `~/node.black/sam`, and the new file is still there. Folders from DESK-19 stay as they are. |

To remove everything: switch "Start with this computer" off, quit, and delete `/Applications/node.black.app`, `~/node.black` and `~/Library/Application Support/black.node.main`. The key is in Keychain Access under `black.node.main`.

## What does not work yet

- Without a connection the app shows what it had loaded, and cannot open anything else. The folders on the disk work.
- A calendar, a table, a chat or a repository has no file on the disk. Neither has a single file that is always synced, only folders.
- At the first start, sizes are only shown for folders you are Admin of.
- A new version of the app is asked for its password by macOS when it wants the key, because builds have no signature of a known developer yet.

## What was never tested

- All of this on Windows and Linux.
- Everything with a star. The small window, closing the app, links and the menu of Finder were tried on a Mac at GitHub before the engine was there, with made-up things.
- Notices on a Mac: whether they appear, and what pressing one does.
- More than a few hundred files, and folders on another disk or in iCloud.
