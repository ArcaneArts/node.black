# Apps

How the desktop app and the phone apps are built. Decided on 2026-12-24 by building two small apps and running them. [DESIGN.md](DESIGN.md#on-your-computer) says what the apps do.

## The answer

**Tauri 2, for everything.** One code base makes the Mac, Windows, Linux, iPhone, iPad and Android apps. Each app has its own name, icon and start, and our own Rust with SQLite inside it.

Nothing essential failed, so Capacitor was not built. What it would cost us is [below](#why-not-capacitor).

It is not free. We have one phone plugin of our own, and we replace two pieces of what Tauri generates.

## What was seen

"Yes" means it ran and we looked at it. iPhones were simulators with iOS 26 and 27, Android was an emulator with Android 16 and a web view from early 2025. No real phone was used.

| | Mac | Windows | Linux | iPhone | Android |
| --- | --- | --- | --- | --- | --- |
| The main app starts, and its page gets an answer from Rust and SQLite | Yes | Yes | Yes | Yes | Yes |
| The web app in it, signed in to a real server | Not tried | Not tried | Not tried | Yes | First page only |
| Two apps side by side from one workspace | Not tried | Not tried | Not tried | Yes | Not tried |
| Rust goes on with no window | Yes | Not tried | Not tried | See [background](#syncing-in-the-background) | Yes, as a job |

GitHub's machines build all five for every change to the shell. They also start each one, take a picture, and fail if the page gets no answer from Rust. On the phones a page then tries what the phone plugin does. On Android a script adds what only another app or an empty phone can do: it shares a text, ends the app and waits for its reminder ([`check-android.sh`](../apps/shell/check-android.sh)). It does so on Android 16 with a web view from 2025.

### Speed between Rust and the page

Debug builds, on an M4 Max that other work kept very busy (a load of 150 to 570 on 16 cores). So these are worse than what people will get.

| | Mac | iPhone simulator |
| --- | --- | --- |
| A call and its answer | 1 ms or less | 1 ms or less |
| 100 rows out of SQLite | 1 ms | 1 ms |
| 50 MB of bytes to the page | 23 ms | 27 ms |
| 10 MB of bytes to Rust | 5 ms | 6 ms |
| 50 MB in 200 pieces, streamed | 71 ms | 98 ms |
| 2,000 events, in order | 197 ms | 245 ms |
| 10 MB as text instead of bytes | 508 ms | 408 ms |

- **Send bytes, not text.** Text goes through JSON and took 80 times as long.
- **On Android, bytes from the page to Rust turn into JSON.** 1 MB arrived as 2 MB of text and took 3.6 seconds on the busy emulator. Bytes to the page are fine. So our plugin has a way of its own around it. 12 MB take 0.2 to 0.5 seconds that way, on an emulator of GitHub.

### Smoothness

iPhone simulator, which draws 60 frames a second:

| | Typical frame | Slowest 1% | Late frames |
| --- | --- | --- | --- |
| A list of 100,000 rows, scrolled at 3,000 pixels a second | 17 ms | 18 ms | 1 of 298 |
| The same at 20,000 pixels a second | 17 ms | 18 ms | 0 of 240 |
| Typing on every frame in a Markdown file of 5,000 lines | 17 ms | 31 ms | 2 of 178 |

One key in that file cost 8 ms. The list was TanStack Virtual, the editor CodeMirror.

**Android.** An emulator says little about drawing, because it has no graphics card of a phone. So `nbk-main:/lists` also measures our own share of each frame: the code, the styles and the layout. A frame has 17 ms. On GitHub's emulator with Android 16 and a debug build:

| | Ours, typically | Slowest 1% |
| --- | --- | --- |
| 50,000 files, 1,500 pixels a second | 7 ms | 49 ms |
| 50,000 files, 6,000 pixels a second | 6 ms | 22 ms |
| 300 messages, 1,500 pixels a second | 2 ms | 61 ms |
| 300 messages, 6,000 pixels a second | 3 ms | 15 ms |
| Reading a page of 5,000 lines | 1 to 2 ms | 7 ms |

That leaves enough for a phone to draw. Whether it does was not seen on a real one.

### Sizes and times

| Release build | Size | Built from nothing on GitHub |
| --- | --- | --- |
| Mac | 7.4 MB app, 2.9 MB to download | 4 minutes |
| Windows | 2.1 MB installer | 24 minutes |
| Linux | 3.3 MB `.deb`, 82 MB AppImage, which brings its own web view | 4 minutes |
| iPhone | 8.2 MB app, before compressing | 4 minutes |
| Android | 8.6 MB, for 64-bit phones | 5 minutes |

These have a placeholder page. The web app and the sync engine come on top. With what GitHub keeps from the last time, Windows takes 5 minutes and the iPhone 1.

The page appeared 1.4 to 2.2 seconds after starting on the busy Mac, in a debug build. Release builds were not timed. After a change to the shell, a Mac build took 46 seconds and an iPhone build 27 to 95. A second app took 2 minutes, because only the app itself is compiled again.

## Layout

```text
apps/
  Cargo.toml        A workspace of its own. See below.
  shell/            What every app shares
    app.ts          Builds any app for any platform
    shell.json      Tauri settings of every app
    web/            The page of every app: the web app, and the question where your server is
    src/            The Rust: window, links, and the line to the server
    phone/          Our plugin for phones, in Swift and Kotlin
    app/            The three Rust files every app is made of
    build/          Lets an app depend on the shell alone
    ios/            The Xcode project of every app, and the extension that takes what others share
  desktop/          What only a computer does: tray, notices, links, folders
    src/            The Rust, without Tauri. Builds and tests in seconds.
    web/            The window of the tray
  main/             The app with everything
  chat/ and others  One job each, as an app of its own
  web/              The same page for a browser
```

**Why a workspace of its own.** Work on the server then never compiles Tauri, and needs none of the system libraries it wants on Linux. The apps can still use any crate in `crates/`.

**What is not in Git.** Xcode and Android projects and all sizes of the icon are about 120 files per app that differ only in a name. `app.ts` makes them again in seconds. Do not edit them: a change belongs in `shell/ios/project.yml`, in `shell.json` or in a plugin.

## Trying an app

**Take one from GitHub.** Its machines build the phone apps for every change here, and keep them for three days. They fit a simulator and an emulator on a Mac with Apple silicon:

```sh
gh run list --workflow Apps
gh run download <run> --name iphone    # ditto -x -k main.zip . && xcrun simctl install booted node.black.app
gh run download <run> --name android   # adb install -r main.apk
```

**Change a screen without a new app.** These builds can load their pages from your computer:

```sh
pnpm --filter @node-black/shell dev
adb reverse tcp:5183 tcp:5183          # only for Android
```

Then open the link `nbk-main:/dev` on the phone. Only Swift, Kotlin and Rust need a new build.

Two more links lead to pages that only these builds have. `nbk-main:/try` tries everything the phone plugin does and says what failed. `nbk-main:/lists` measures scrolling and typing.

**When something is wrong on a phone**, look in its log. What Rust prints and what breaks on the page is there: `adb logcat -s RustStdoutStderr`, or `xcrun simctl spawn booted log stream --predicate 'process == "node.black"'`. While pages come from `vite`, it prints their errors on your computer.

## Building

```sh
rustup target add wasm32-unknown-unknown      # once
pnpm install
node apps/shell/app.ts main desktop
node apps/shell/app.ts main iphone            # for the simulator
node apps/shell/app.ts main iphone --device   # for a phone, unsigned
node apps/shell/app.ts main android
```

`--release` makes it small and fast, without the pages for trying. The last line printed is the file it made. None of this needs an account.

You need Rust 1.93 with the targets of the platform, and for phones Xcode with XcodeGen, or the Android SDK with an NDK and Java 21. The first Android build downloads version 37 of the Android platform into your SDK folder.

## Adding an app

An app is a folder with three files, one of them a picture:

| | Shows | The share sheet offers it | Quick add from its icon |
| --- | --- | --- | --- |
| node.black | Everything | Anything | Search |
| Chat | Channels and conversations | Anything | New message |

1. `apps/notes/tauri.conf.json`:

   ```json
   {
     "productName": "Notes",
     "identifier": "black.node.notes",
     "version": "0.0.1",
     "build": { "frontendDist": "../shell/dist" },
     "plugins": {
       "node-black": {
         "only": "notes",
         "takes": ["text/plain", "text/markdown", "image/*"],
         "adds": [{ "name": "New note", "link": "/apps/notes?new" }]
       }
     }
   }
   ```

   `only` is the app that a driver brings in its `web/index.ts`. `takes` is what the share sheet of a phone offers to it. `adds` is what touching and holding the icon offers. Each is a link, and the screen of the app opens a new thing when its address has `?new`. A calendar also says `"exact": true`, for reminders to the minute. An app with [calls](CALLS.md) says `"calls": true`: only then may it ask for the microphone and the camera, and sound goes on in the background on an iPhone.

2. `apps/notes/Cargo.toml`, copied from `apps/main` with the name changed in two places.
3. `apps/notes/icon.svg`. All icons are the same: nearly black, white lines 64 wide with round ends on 1024, and one spot in the color of the app. The spot means something in each: today, the last word, a commit, the message being written, the seal, the cell you are in, the wheel of the door.

Then add `"notes"` to `members` in `apps/Cargo.toml`, and to `apps` in `.github/workflows/apps.yml`. There is no page, Rust, Swift or Kotlin to write. An identifier can never change once people have the app.

## One job on a phone

An app with `only` has no bar of tabs. Its list is the app, and [`Shell`](../packages/ui/docs/app.md#shell) puts the rest around that:

| Where | What |
| --- | --- |
| Top right | Search, the bell with its count, and your face. Behind it are your avatar, the trash and "What you hear about" |
| Bottom right | What people add: a message, an event, a mail, a note |
| Pulling the list | Looks again. In Mail it asks the mail servers |
| Swiping a row | Chat: read, or quiet. Mail: what somebody chose. Notes: the trash. In Calendar it is the next day or the one before |
| Holding a row | Everything that can be done to it |

- **The bell is about the app alone**, and so is the number on the icon. The core knows which notice belongs to which kind of node (`kinds` in `notices` and `see_notices`), so marking them in one app leaves the others.
- **Search finds what belongs to the app.** "Look everywhere" is a choice. On a phone, what that finds of another kind opens in the app for it, or else in the main app, or else right there. Nothing asks first which apps there are: iOS and Android say no when nobody takes the link.
- **The first page has nothing behind it.** The arrow and the swipe from the edge lead to it from anywhere, also after a notice started the app.
- **On a computer** these apps have their sidebar.

## The line to the server

An app belongs to one server. The first screen asks for its address, or takes an invitation. Typing `files.example.org` is enough: the app tries `https` first, and `http` only for addresses at home, with a warning.

- **The page never talks to the server and never sees the key.** It asks Rust, in `src/line`. For the page it is the same line as in a browser, with another `fetch` and another socket under it. The key is in the keychain of the iPhone or computer, or encrypted with a key that Android's hardware holds.
- **Live changes** come over one lasting connection, which Rust opens and passes on.
- **An app where nobody is signed in begins at the address**, with the last one filled in, and its page for signing in has "Use another address". Signing out works without a connection. So a wrong address is never for good, and neither is a server that moved.
- **Signing in.** The code of an authenticator app or one that somebody kept is typed into the app. Rust passes it on and keeps the key that comes back. Passkeys belong to a web address, so an app cannot use them itself. For those it asks the server for a code, opens the browser of the device at `/let-in?code=…`, and waits. Somebody signs in there and says yes, and the app goes on when they come back to it. Rust only opens that page of our own server, and an authenticator app.
- **Large files go in parts of 8 MB.** A break costs one part.
- **Pictures and films** come from `nbk://localhost/read?ref=…`, which Rust answers in pieces.
- **Later the sync engine answers in the same place.** For the page nothing changes.

Certificates are checked against the list Mozilla keeps, which is built in, and not against the system's. A server with a certificate from your company's own authority does not work yet.

## What makes a phone app feel at home

| | iPhone | Android | Who does it |
| --- | --- | --- | --- |
| Drawing up to the edges of the screen | The page | The page, and our plugin for web views before 144 | Page and plugin |
| The keyboard | Our plugin makes the page smaller with it | The same | Plugin |
| Going back | About 40 lines in the page. The web view's own swipe did not work. | The system's Back closes what is open, then goes back, and on the first page steps aside. Tauri would end the app there. | Page and plugin |
| Haptics | Tauri's `haptics` | The same | |
| Dark mode, and the clock's color | By themselves, and our plugin for a page that is dark while the phone is not | Our plugin colors the clock | Plugin |
| Colors that somebody chose, behind the page and before it is there | Our plugin remembers them | Our plugin remembers them | Plugin |
| Notices, now and later | Our plugin | Our plugin | Plugin |
| Being allowed to show them | The page of the notices offers it, once | The same | The page |
| The number on the icon | Our plugin, for an app with one job | The phone counts by itself | Plugin |
| Going to another app of ours | A link, `nbk-chat:https://…` | The same | Plugin |
| Sharing out and in | Our plugin and a small extension | Our plugin | Plugin |
| A link into the right app and place | `nbk-main:/…`. iOS asks "Open in node.black?" first. | The same, without a question | `src/links.rs` |
| Taking and choosing pictures | An ordinary file field gives the system's menu | The same | The page |
| Calendar | Every calendar in one | Calendar files | New event |
| Notes | Every note you can open | Text and pictures | New note |
| Mail | Your inboxes | Anything | New mail |
| Code | Repositories, changes and issues | Not offered | Nothing |
| Vaults | Every vault, and what is in those that are open | Not offered | New sign-in |

### The phone plugin

`apps/shell/phone`, about 1,000 lines of Swift and Kotlin.

- **Reminders** wait in the system, so they come when the app is dead and after the phone restarts. Tauri's own plugin reads UTC as local time on the iPhone, which is hours off. iOS keeps 64 at most, so the 60 soonest are handed to it, and the next ones when the app is opened or works in the background. Android delivers to the minute only for apps that say `exact`.
- **Sharing in.** On the iPhone an extension copies the item into a folder that both can reach. On Android it arrives with the start of the app. Either way it is a file in the app before the page hears of it.
- **Files on Android.** Bytes from the page to Rust would turn into JSON there. So they go around Tauri, as bytes, into a file.
- **Another app cannot get at our files.** It can only share what belongs to itself, and the page gets a name for it and never a path.
- **All commands of the iPhone are in one Swift file.** In a debug build a linker leaves out a file that only adds to a class, and then the command does not exist.
- **An open vault is in no picture.** Both systems keep one of each app for the list of open ones. While a vault is open the app is blank there, with a lock on the iPhone. The page says when, and the system does it, because it does not wait for the page. On Android that also keeps screenshots out.
- **A copied password goes away.** The iPhone forgets it by itself after a minute, also if the app is closed, and does not hand it to other devices of the same person. Android has no such date, so the app empties the clipboard while it still runs.
- **Work in the background.** A short time after leaving, given back the moment nothing is moving, and the regular job of each system.
- **Later:** widgets and push.

## On the desktop

| | Seen on a Mac |
| --- | --- |
| Tray icon | Works, with its menu and its small window |
| "Sync with node.black" in Finder | Works. The app gets the folder. |
| A `nodeblack:` link | Opens the app |
| Starting with the computer | The switch works. Restarting a Mac with it was not tried. |
| A notice | macOS asks whether the app may. Nobody has pressed one yet. |
| Syncing with every window closed | Works. The app also leaves the Dock. |
| Opening the app twice | The first one gets the second one's link, and the second one ends |
| Watching a folder | Works, with the `notify` crate. New, changed, renamed and deleted files arrive. |
| A shortcut that works everywhere | Registers. Pressing it was not tried. |
| No title bar | Works, with the three buttons on the page |
| Starting without coming to the front | Works, which matters when it starts with the computer |

This was seen on GitHub's Macs, with a script that pressed everything and took pictures. Choosing a folder in the system's own dialog was not tried. On Linux the same was done with a small desktop and a panel for tray icons: the icon, its menu, the small window, the first pages in the window of the app, and a notice. A full desktop such as GNOME was not tried. On Windows a script pressed the icon among the hidden ones: the small window opens above the taskbar, closes with a click beside it, and the menu and the first pages work. The app still has the system's title bar there.

### The tray

Its icon has a shape for each state, because a Mac takes all color out of it. Elsewhere it is white with a dark edge, so it can be read on any bar. The words come from one place, [`apps/desktop/src`](../apps/desktop/src/say.rs), so the icon, a notice and the window never say different things.

| Shape | Means |
| --- | --- |
| Three filled dots, connected | Everything is in step |
| One filled dot that goes round | Something is on its way |
| An exclamation mark | Something does not go on without you |
| Two bars | Paused |
| Three dots without lines | No connection, or signed out |

- **What is stuck** says why in one sentence, with one or two things to do about it. A hundred files with the same problem are one line.
- **What is only good to know**, such as a file that was changed on two computers, comes after that and does not change the icon.
- **A pause ends by itself**, after an hour or the next morning, unless you choose otherwise.
- **A folder whose files are gone** is never taken for "everything was deleted". The tray asks, and "Put them back" comes first.
- **A link only ever leads somewhere.** Anybody can write one, so nothing happens by opening it. A link to another server says which one.

The window is looked at and checked in a browser, with scenes that the Rust code writes:

```sh
cargo test --manifest-path apps/Cargo.toml -p nbk-desktop
pnpm --dir apps/desktop pictures     # every scene, light and dark
pnpm --dir apps/desktop check        # uses it like a person
```

To see the real one in every state without a server, start a debug build with `NBK_SCENE=stuck`, or `in-step`, `moving`, `offline`, `signed-out` or `new`.

### Trying it

[The steps for a person](qa/desktop.md) are for a Mac and the demo. A script goes through most of them by itself, on the real app and a real server:

```sh
node apps/shell/app.ts main desktop --bundles app
apps/desktop/real/run.sh apps/target/debug/bundle/macos/node.black.app/Contents/MacOS/nbk-main nbk
```

Somebody can work on the same Mac meanwhile. The app stays behind every other window, prints notices and shows none, and never asks for a folder. It has a home and a keychain of its own, and all of that is gone at the end. What the script does with a page is JavaScript that it puts in the folder `NBK_DRIVE`, which only builds for ourselves look at. With `NBK_SEEN` as well, the windows are shown as usual, for pictures.

It takes about two minutes. A page that nobody sees gets its timers later and later, up to minutes, because the web view saves power there. So the script waits with answers from Rust and never with a timer. The app itself is not slowed down: after a minute without anybody, and with no window, a change on the disk was on the server within two seconds.

To look at the tray without a server, start a build for ourselves with `NBK_SCENE` set to `stuck`, `moving`, `offline` or `in-step`.

### The first start

1. **Where is your node.black?** Somebody types an address or pastes an invitation. Every answer has its own words: nobody is there, something else is there, it is not protected, the server is too old, or the app is. Without a connection it goes on by itself once that is back.
2. **Signing in**, on the web app's own pages.
3. **What should always be on this Mac?** Only on a computer. Their own folder is chosen to begin with, unless it takes more than a quarter of what is free. More than fits cannot be chosen. Starting with the computer is offered here, and off.

The pages are in [`apps/desktop/web/first`](../apps/desktop/web/first/where.tsx). `pnpm --dir apps/desktop pictures` takes all of them, in the window of the app and on a phone.

### Folders on the disk

- **What is always synced** stands in `~/node.black`, each folder under its own name. Two with the same name are told apart: `photos` and `photos (dana)`. A name that is on the disk already is never taken over.
- **Switching "Always sync" off** takes the files off the disk that the server has confirmed. Each is looked at once more right before it goes. A file the server does not have stays where it is, and the tray says so.
- **A repository** is a checkout, also inside of a synced folder. [DESIGN.md](DESIGN.md#repositories-sync-as-checkouts) says what happens in one by itself. It needs the Git of the computer. Without one the tray says how to get it.
- **Signing out** stops everything and leaves every file. The app stops its engine first, and only then does the server hear of it, because a key that was signed out gets the same answer as one that somebody cut off.
- **"Everything is in step"** is only said once everything was read. A file that somebody just saved waits for a moment of quiet, and counts as on its way from the first look.
- **After the lid was closed,** or in another network, the app notices within three seconds and asks the server at once.
- **A folder somebody has** stays where it is. "Sync a folder" in the tray, or a right-click in Finder, puts it in their own folder in the tree, where only they can open it. Moving it elsewhere or sharing it comes after that. So there is no question between wanting it and having it.

"Sync with node.black" is a service, which any Mac app may offer in its `Info.plist` ([`mac.plist`](../apps/main/mac.plist)). On macOS 26 it stands right in the menu of a folder. With more than a few services, macOS moves all of them one level down, to "Services". It works with the signature that every build has, comes and goes with the app, and starts the app if it is not running. A Finder extension was tried as well and loaded. It could put marks on icons, but somebody has to allow it in System Settings first, so it is not used.

### Links, notices and starting with the computer

- `nodeblack:/node/k29x` opens the app at that place, and so does `nodeblack:` in front of any link to the server.
- A notice opens what it is about. During quiet hours it goes on the list of the system without a sound. What somebody has in front of them is not told at all.
- Starting with the computer is a switch in the tray, and off until somebody uses it. Then the app starts without a window, and stays out of the Dock.

## Syncing in the background

**Desktop:** always, as long as the app is in the tray.

**Android:** a job, at most every 15 minutes, when the system likes. Seen: with the app dead, Android started it alone, our Rust ran without a page and wrote to SQLite. [The rules](https://developer.android.com/develop/background-work/background-tasks/persistent/getting-started/define-work).

**iPhone:** [Apple's rules](https://developer.apple.com/documentation/backgroundtasks/choosing-background-strategies-for-your-app), not ours:

- A short time after leaving the app, to finish what is moving.
- Now and then up to 30 seconds, when iOS decides. A simulator cannot show this.
- Up to 30 seconds after a silent push, about three times an hour.
- Longer work at night on the charger.

How long the grace time lasts could not be measured. The Mac was so busy that an app in the background got no processor time at all. It did show one danger: iOS ends an app that keeps this time for too long. So give it back the moment the work is done.

What follows for sync: it has to survive being stopped at any point, do the newest and smallest things first, and never rely on running. People should see how old a view is.

**What is new on the server** becomes a notice of the phone whenever the app is let work. The app for one job tells about its own things, and the main app about the rest, and about those too if the other app is not on the phone. So nothing is told twice. The server says for each notice which kind of node it is about, so this needs no second question. More than three at once become a single one. During quiet hours it goes on the list without a sound.

**Reminders for events** are kept by the phone, for 14 days and 60 of them at most, because an iPhone takes 64. They need no connection. When the server says the same thing a moment later, the phone does not repeat it.

**Push and widgets.** A phone only hears about a new message at once through Apple's or Google's push service. [What that takes](NEEDS-YOU.md#push) starts with the owner's accounts. Widgets need nothing from the owner on a simulator. They are written in Swift and Kotlin and read a small file the app leaves for them.

## Real phones

**Simulators and emulators need no account.** Neither do unsigned builds of every platform.

| For | The owner has to |
| --- | --- |
| Their iPhone | Ask for the `ota` skill. It signs with their account and installs from a link. |
| Shared folders between app, share target and widget, and push | Create an explicit profile per app, once, with the skill's `manage-profile.sh` |
| An Android phone | Allow installing from a file. We need a key of our own to sign with, which must never be lost. |
| Macs of other people | Sign and notarize with an Apple developer account. Without it macOS warns. |
| Windows | Buy a certificate, or live with a warning |

Six apps went to real phones this way on 25 December. `--no-share` leaves out the share sheet, which is the one thing that needs a profile per app:

```sh
node apps/shell/app.ts main iphone --device --release --no-share   # prints the .app it made
<ota>/scripts/deploy-ota.sh <that .app> --name "node.black" --slug nodeblack-main
```

For one sign-in in all of them, add `--entitlements` with a file that has `keychain-access-groups` with `<team>.black.node.shared` in it. That needs no step on Apple's site.

It chooses its own identifier for the app, so links and shared folders that depend on ours have to follow it.

## Why not Capacitor

| | Tauri | Capacitor |
| --- | --- | --- |
| Desktop | Yes | None of its own, so we would keep Tauri for it and have two shells |
| Our Rust | The app is Rust | A plugin with a C layer for Swift and a JNI layer for Kotlin, both written by us |
| Data to and from the page | Bytes, except from the page on Android | [JSON only](https://github.com/ionic-team/capacitor/blob/main/ARCHITECTURE.md) |
| Work in the background | Our Rust | [A JavaScript runner](https://capacitorjs.com/docs/apis/background-runner) without our engine, or our own native code |
| Phone plugins | Few, some with bugs | Many, and well used |

The last row is what we give up. If Tauri fails on phones later, the pages, the Rust engine and most of our Swift and Kotlin move to Capacitor. The shell does not.

## Risks

1. **No real Android phone was tried.** Our own share of a frame is small, and drawing could not be measured.
2. **Phones are the younger half of Tauri.** One afternoon found four faults: the wrong reminder time, an Xcode project that only its own tool can build, a check that refuses to build when the simulator is older than Xcode, and a setup step that changes Homebrew. Expect more.
3. **Versions move together.** We are on Tauri 2.12. 2.13 needs Rust 1.94 for its file dialog, and this repository uses 1.93. Version 3 is in alpha.
4. **We replace two generated pieces**, the Xcode project and one line for Gradle. A Tauri update can break them. The build on GitHub notices.
5. **Four different web views.** Safari's on Apple, Chrome's on Android, Edge's on Windows and WebKitGTK on Linux. Old Android phones may have an old one.
6. **iPhones do not sync when we want.** No framework changes that.

## Surprises worth knowing

- On Windows an app can stop for good by itself. A plugin's command that is not `(async)` may not change a window, and a window may not be made while an event is handled. Both work on a Mac and on Linux. The tray had both mistakes, and only a trial on Windows showed it.
- `tauri ios init` installs `libimobiledevice` with Homebrew if it is missing, and upgrades other packages on the way. `app.ts` prevents this. Do not run Tauri's command by hand on a Mac without it.
- A new phone project has Tauri's logo until the icons are made again, which `app.ts` does.
- Tauri applies `--config` only in what its own command builds. `shell/build` applies `shell.json` for Xcode and plain Cargo. Without it an iPhone app builds, starts and waits for Rust forever.
- Tauri tells a build script only about plugins an app uses directly. `shell/build` passes them on. Without it every app would repeat the list.
- macOS does not draw a window that is fully covered, so pictures and frame rates of a hidden window are worthless.
