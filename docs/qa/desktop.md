# The desktop app and synced folders

Everything here is for a Mac. The app also starts on Windows and Linux, and nobody has gone through these steps there.

A script did every step without a star, on 26 December, in the real app on a real server ([`run.sh`](../../apps/desktop/real/run.sh), and DESK-37 in the same way). It pressed the buttons itself and changed the files itself, and nobody looked at the windows meanwhile. **With a star, you are the first to do it.** Clicking, the menu of Finder and restarting need a person at a Mac.

## Get the app

Build it, which takes a few minutes on a Mac that has nothing else to do:

```sh
pnpm install && node apps/shell/app.ts main desktop --release --bundles app
cp -R apps/target/release/bundle/macos/node.black.app /Applications/
```

Start the demo as [the guide](../QA.md) says, and leave it running. Its address is `127.0.0.1:4748` here.

## The first start

| | Do this | And this happens |
| --- | --- | --- |
| DESK-1 | Open node.black | A window asks "Where is your node.black?". Three dots are in the menu bar. macOS may ask whether the app can send notices. Allow it. Until now a script has only read the notices. |
| DESK-2 | Type `hello there` and continue. Then `127.0.0.1:9`. | "This is no address", and "Nobody answers at 127.0.0.1:9" |
| DESK-3 | Type `127.0.0.1:4748` and continue | It says that this address is not protected. The button now says "Go on without protection". Press it. |
| DESK-4 | Type the code for `sam` that the terminal shows, such as `sam-s5pz42`. Or paste the whole link of the demo in DESK-3, and nothing more is asked. | "What should always be on this Mac?" Sam's own folder is chosen already. Below is how much room there is. "Done" waits until the list is there. |
| DESK-5 | Also choose `booking`, and press Done | The app opens. In Finder, your home has a folder `node.black` with `sam` and `booking` in it, as ordinary files. |
| DESK-31 * | Before DESK-4, stop the demo as soon as the question comes, and wait | "The server does not answer right now", with "Try again" and "Not now". After "Not now" it asks again the next time the app starts. |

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

## A repository

`booking` has one, `boathouse`. Its files are in `~/node.black/booking/boathouse`, and it is a checkout like any other. You need Git, which `xcode-select --install` gets.

| | Do this | And this happens |
| --- | --- | --- |
| DESK-32 | `cd ~/node.black/booking/boathouse && git status && git log -3` | You are on `main`, nothing is changed, and the last commits are those in the app |
| DESK-33 | `git switch -c from-the-mac`, make a file, `git add .`, `git commit -m "From the Mac"` and `git push -u origin from-the-mac` | It asks for no name and no password. The branch is in the app. On `main` the server says "main changes through a pull request", because it is protected there. |
| DESK-34 | Change a file there and do not commit it. Wait a minute, and look at the small window. | Behind `boathouse` stands "1 changed file not pushed". It is no warning, and the icon stays as it is. |
| DESK-35 | In the app, change another file on the branch `from-the-mac`. Wait a minute. | Your change is still there, and the new commit is not in your files yet. After `git stash`, a minute later, it is. |
| DESK-36 * | Move `boathouse` to the trash in Finder | The repository is still in the app, for everybody. The small window says "Not on this Mac", and "Bring it back" in its menu does that. |
| DESK-37 | Leave a file uncommitted, and switch "Always sync" off for `booking` | The other files leave Finder. `boathouse` stays, and the small window says why. |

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
| DESK-29 | Sign out, and sign in as `sam` again | It is not asked again what to keep. The change from DESK-27 goes out, and every folder of Sam goes on where it was. |
| DESK-30 | Stop the demo. Make a new file in `~/node.black/sam`. Quit the app, start the demo, and in a browser, under what is connected to Sam's avatar, switch this Mac off. Open the app. | "This Mac was cut off". What the server has is gone from `~/node.black/sam`, and the new file is still there. Folders from DESK-19 stay as they are. |

To remove everything: switch "Start with this computer" off, quit, and delete `/Applications/node.black.app`, `~/node.black` and `~/Library/Application Support/black.node.main`. The key is in Keychain Access under `black.node.main`.

## What does not work yet

- Without a connection the app shows what it had loaded, and cannot open anything else. The folders on the disk work.
- A calendar, a table or a chat has no file on the disk. Neither has a single file that is always synced, only folders and repositories.
- What somebody did not push on one Mac is on the server, and no button brings it into the checkout on another one.
- An `.app` in a synced folder does not start on another Mac, because links and the right to be started stay behind. A zip of it does.
- At the first start, sizes are only shown for folders you are Admin of.
- A new version of the app is asked for its password by macOS when it wants the key, because builds have no signature of a known developer yet.

## What was never tested

- All of this on Windows and Linux.
- Everything with a star. The small window, closing the app, links and the menu of Finder were tried on a Mac at GitHub before the engine was there, with made-up things.
- Notices on a Mac: whether they appear, and what pressing one does.
- Folders in iCloud, and on a disk that is shared over a network.

## What a script tried, and nobody has to again

On 25 December, on a Mac, with two computers played by two programs on the real server:

| | What came of it |
| --- | --- |
| 5,000 small files | All of them arrive. The folder with all of them gets another name in 4 seconds. A new computer had 1,500 of them after 18 seconds. |
| 3 GB, with the server killed in the middle | There after 30 seconds, and every byte is right |
| The same file changed on both while one was off | Both versions are on both |
| A USB stick (ExFAT), and disks that tell upper and lower case apart | New, changed, renamed, `é`, a colon in the name, saved by another file taking its place: all fine |
| A disk of 60 MB that gets 90 MB | It says that the disk is full, nothing half is ever in its place, and with room again it goes on |
