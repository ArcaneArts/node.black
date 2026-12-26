# node.black interface

Status: draft 5. Read [DESIGN.md](DESIGN.md) first. The first four screens are drafted, rebuilt from components, and open in [`apps/web`](../packages/app/README.md#trying-it). Since [round 5](DECISIONS.md#2026-12-24-round-5-answers) the drafts are taken as the look, and the owner's yes or no comes at the end, when everything can be tried.

Two goals. Everything should look like it came from the same place. And an AI building the fortieth screen should get it right without taste, because the style rules already work and agents still apply them differently every time.

Draft 2 tried to design the component system first. We do it the other way round now: make real screens, get them right by looking at them, then take the components out of what we approved.

## How screens get made

1. **Draft.** Build a screen quickly with made-up data. Any markup is allowed. It lives in a folder of its own, runs in a browser, and nothing imports it.
2. **Get it close.** The owner looks at it, and it changes until they say yes. Pictures are saved at desktop and phone width, light and dark. Those pictures are now the definition of right.
3. **Break it apart.** Go through the approved screens together and list every part. Parts that do the same job become one component, even if the drafts drew them slightly differently. The owner picks which drawing wins.
4. **Rebuild.** Write each screen again using only components. No raw HTML, no colors, no spacing. If something cannot be said with a component, the component is missing or wrong, so fix that.
5. **Compare.** Put the rebuilt screen next to its picture. Every difference is fixed, or the owner prefers it and the picture is replaced.
6. **Delete the draft.** From here on, screens may only be made from components.

Breaking apart needs several screens at once. One screen cannot show which parts repeat, so step 3 waits until the first batch is approved.

## The first screens

**Batch one**

| Screen | Must show |
| --- | --- |
| The tree | The organization from the top, path, contents of a folder, upload by dropping, preview beside the list. Mixed kinds in one list: folders, files, a repository, a person. Right-click or touch and hold, with "Always sync". |
| A file | Preview, versions, comments, activity, who has it |
| Sharing | Everybody in one list, Read, Write or Admin, only this folder, until |
| An avatar | Its two ways in, devices, keys, what each can reach and has opened, storage. The same screen whether a person comes in or an AI. |

**Batch two**

| Screen | Must show |
| --- | --- |
| Activity and storage | One screen that works on any folder: what changed, who opened what, what uses the space, what is stuck |
| Sync | What this device keeps, what is still moving, conflicts |
| A repository | Files, branches, a pull request, unfinished work on another computer |
| A document | The editor on a Markdown file and an RTF file, with different toolbars |
| Calendar | An app that feels like one product with the tree. It is built, see [CALENDAR.md](CALENDAR.md#the-screens). |
| The tray | What is moving, what is stuck, what needs a decision, pause |
| Removing a person | Who gets their things, or decide later. Impersonating, with a bar that never lets you forget it. |

**Drafted so far**

| Screen | State |
| --- | --- |
| The tree | Rebuilt from components, in [`packages/app`](../packages/app/README.md) |
| A file | Rebuilt from components, in [`drivers/files/web`](../drivers/files/web/src/file.tsx) |
| Sharing | Rebuilt from components |
| An avatar | Rebuilt from components, in [`packages/users`](../packages/users/src/user.tsx) |

The four drafts are deleted. They are in the history before 2026-12-25, in `drafts/`.

Where the rebuilt screens differ from their drafts on purpose:

- A calendar date is picked for the end of a share, with "Tomorrow", "In a week" and "In a month" in the same place.
- Each folder that gives access has a link to its own list, and the nearest one comes first.
- "Lately" and the faces at the top show who is looking right now.
- On a phone, switching between a list and pictures is in the menu.
- Text has no "Edit" button. Whoever may change it types right where they read, and it saves by itself.
- A sitting is one version. Saves by the same person less than ten minutes apart are one mark in the history.
- The history of a picture stands at the bottom of the window, as it does for text, and a zoomed picture has all the room above it.
- There is no "Act as Lee" on the page of an avatar yet.
- What a line in "Lately" changed is seen by moving the history, not by pressing the line.

Every draft gets the awkward cases before it can be approved: empty, loading, offline, no access, a 200-character name, 50,000 files, and a phone.

## Components say what, not how

Step 3 is done for the four drafts. The parts are in [`packages/ui`](../packages/ui/README.md), and that page is where to start when making a screen. This section says why they are the way they are.

A component is named for what the person is doing. "Button" is a shape. "Do this action" is an intent. A screen that says only what it means has nothing left to get wrong:

```tsx
<Screen path={path} acts={fileActs} on={file} main={<Act main do={file.edit} on={it} />}
  panel={{ name: 'Comments', children: <Comments talks={talks} … /> }}
  foot={<History versions={versions} … />}>
  …
</Screen>
```

There is no color, size or class name to pass. An action is declared once, with its words, icon, keys, command, and why someone may not use it. `Act` draws it as a button. The same action is an entry in the one menu, a key, a swipe, and a line in the command bar.

| Group | Components |
| --- | --- |
| The app | `Shell`, `CommandBar`, `DropArea` |
| A screen | `Screen`, `Split`, `Section`, `Tabs`, `Headline`, `Text` |
| Show | `Browse`, `Board`, `List`, `Summary`, `Facts`, `Feed`, `History`, `Used`, `Trend`, `Status` |
| Do | `Act`, `ActMenu`, `Dialog` |
| Ask | `Form`, `Settings`, `Switch`, `OneOf`, `PickPerson`, `PickPlace`, `PickTime`, `Find` |
| Talk | `Comments`, `Thread`, `Compose` |
| Tell | `say`, `Strip`, `Nothing`, `NoAccess`, `Offline`, `Loading` |

What the drafts drew several times and is one component now:

| In the drafts | Now |
| --- | --- |
| The bars of the tree, a file, an avatar and "Opened by" | `Screen` |
| The menus of a row, a tile, a connection, a device and a page | One menu, opened the same four ways |
| Devices, facts, people who have access, "what you both have" | `List` |
| Levels, "only open things", when a share ends | `OneOf` |
| Empty, no access and not here, in three screens | `Nothing`, `NoAccess`, `NotHere` |
| The bars for a comment and a reply | `Compose`, which also writes chat messages and mail |

Parts that only one screen has, such as the map of what an AI can reach and the line for undoing a morning, are made when that screen is rebuilt.

`Form` is made from field definitions that use the same words as the driver contract, so the input of a driver's action becomes a form with no code written for it.

Some things cannot be made from parts, such as a code editor. `<Canvas reason="…">` allows custom drawing inside a fixed frame. `pnpm lint` lists every canvas with its reason, also on GitHub, so each stays a decision someone made.

## Keeping it that way

The first four exist. The other two come next.

- **Types.** Components have no `className` or `style`. Passing one is a compile error, and a component that starts to take one fails the type check.
- **A workbench.** One page showing every component in every state, side by side, where inconsistency is obvious. Agents can ask it for a picture of one component or of a whole screen.
- **Docs that cannot go stale.** Every component has to be described and shown, and every example in the docs has to compile.
- **Lint.** `pnpm lint` reads every screen. None may use raw HTML, a class name, a style, a color or a size outside a `Canvas`. Each error names the component to use.
- **Pictures.** CI compares each screen to its approved picture.
- **Fresh agent test.** Keep about ten short briefs, such as "a screen for managing backup schedules". An agent with no history gets the brief and the component docs, and builds it. If the result looks wrong, the components are wrong. This tests them, not the agent.

## So it stays one product

Found by going through every screen as somebody new. Each of these was broken somewhere.

- **What can be undone needs a place to do it later.** A message with "Undo" is gone after nine seconds. The trash is in the sidebar, and with the apps on a phone.
- **An arrow means there are things inside that somebody put there.** Not comments, and not files a driver makes by itself.
- **A line that says what happened says to what.** "Noor added it" only works on the page of that thing. In a folder it is "Noor added list.md", and pressing it leads there.
- **A link is a way, not a place.** It opens what it leads to, and looks like a link in a list.
- **Space shows, Enter goes.** In every list of things from the tree, Space opens a quick look and Space closes it. The address stays, the list behind it goes on with the arrow keys, and Back closes it. It is one component with one frame (`QuickLook`), and pictures in messages use it too. Nothing opens a second one on top.
- **No half of a window is empty.** With nothing chosen, `Split` says what to do first.
- **The name comes first.** Where a bar is too narrow, faces go before the name is cut. The menu has the same way to share.
- **The tab is called what is on the screen.** Ten tabs called "node.black" are one tab ten times.
- **What is chosen looks chosen in one way**, a light gray fill, whether it is one of a few or several. Black is for the one thing a screen is for. In a menu, one of a few has a check mark, and a switch is for something that is on by itself.
- **A line about people begins with who and what they did.** "Mika mentioned you", and below it where, when and the words. Not a name by itself.
- **A menu is for what somebody would look for there**, about ten entries at most. `menu` in a driver's `web/index.ts` names the actions that belong in it. The rest stays in the command line and in MCP.
- **A column that is empty for everybody is left out.**
- **What stands still is not in what scrolls.** The bar of a page, and both ends of the sidebar, stand over the contents, or a Mac moves them along when the contents bounce. `useBar` gives them the wheel and leaves the scrollbar its place. Where a head has to be in what scrolls, such as the names of columns, `overscroll-behavior: none` ends the bouncing.
- **The top of the sidebar is where everything begins, and its bottom is about you.** Places are in between.
- **An app opens up to what is in it.** Being in Calendar shows each calendar below it, so somebody who needs two calendars and an inbox gets to each with one press, and not through Recent. Pressing one shows it alone, and pressing the app shows all of them again. The one that is open has the gray fill, and the app above it a firmer name. Five at most, then "Show more". The room grows and the rows show up with it, for 360 ms on `--ease`, while the app somebody left closes in the same moment. A driver asks for it with [`beside`](DRIVERS.md#what-is-below-an-app-in-the-sidebar).
- **No address in the corner.** A link of the app gives its address away while the mouse is on it (`corner.ts`). Links in what people wrote, and those that leave the app, say where they lead. Make the first kind with `useLink`, the other with `useWrittenLink`.
- **The same thing has one word.** `Open`, `Put back`, `Add`. A person reads Note, not Document in one menu and Note in the next.
- **Nobody reads our words.** No driver, node, ref or kind on a screen.
- **Only what cannot be taken back asks first.** That is deleting for good, and nothing else.

## What sits underneath

Focus, menus, dialogs and keyboard handling are hard to get right and invisible when they are. [Radix](https://www.radix-ui.com/primitives) handles menus, dialogs and what opens under a button. Lists, boards, forms and the rest are ours. Drafts can use anything.

ArcaneArts also has a React component library in the [Arcane](https://github.com/ArcaneArts/arcane) repository, on an unmerged branch. We do not depend on it. Its edge blur and adaptive dialogs are worth reading when we need those.

## The look

The base is the existing `$ux` style: one continuous surface with no dividers, mostly monochrome, near-black in dark mode, flat rows for words and full-bleed cards for pictures, short exponential ease-out motion, following the system theme.

### Colors that somebody chooses

Everybody can choose light or dark, high contrast, and a hue and a saturation for two things: the accent, which is buttons and what is chosen, and the background. An Admin chooses the hues that everybody starts with, in the settings of the organization.

- **Nobody chooses how light a color is.** [`colors.ts`](../packages/ui/src/colors.ts) works it out from what the color stands on. Text keeps the contrast it has without a color, at every hue, and buttons have at least 4.5 to 1. `colors.test.ts` checks more than a thousand combinations, light and dark.
- **Every color comes from `base.css` or follows from there.** A style sheet that writes a gray of its own stays gray when everything around it is blue. Mix it from `--ground` and `--text`.
- **What means something stays as it is**: trouble, attention, somebody else's cursor, the colors of calendars and labels, and code.
- **High contrast is pure black or pure white**, whatever hue somebody chose. What floats has a thin edge there (`--rim`), because black on black has none.
- **A page never appears in other colors first.** `early.ts` runs before anything is drawn and puts on what this device had on last. It belongs to one avatar, and is forgotten when that signs out. With each page the server says in a cookie who is signed in (`nbk_who`), so whoever was cut off meanwhile leaves no colors behind. Signing in, an invitation, a code and a link for anybody are always plain: other colors would say whose server it is, or who was here before.
- **The phone apps** paint their bars and the space behind the page in the same colors, and remember them for the next start. The picture an app starts with is fixed when it is built, so that one is always the plain one.

### How a screen comes in

What is in sight when a screen loads fades up, one part after the other, in the order it is read. [`enter.ts`](../packages/ui/src/enter.ts) does it for every `Screen`, `Split`, `Front` and `Dialog`, so no screen has to. The three times stand in `base.css`: `--enter`, `--enter-step` and `--enter-most`.

- **Only when it loads.** That is a new page, another week, another chat, and what takes the place of a `Loading`. Never by scrolling, typing, sorting or a new message, nor after a gesture that moved the page itself. Whoever goes through a list with the arrow keys sees things change, and nothing moves. The bar at the top, the sidebar and the bar for writing always stand still.
- **Nothing is drawn while something loads, for half a second.** It is nearly always there by then. After that three small dots fade in, and the contents come in when they are there. No gray shapes. A part below something that is still missing waits for it, at most 300 ms, so it does not jump.
- **What somebody presses stands still.** Pressing ends all of it, and what is under the finger shows at once, where it is. It only goes to its place after they let go. Otherwise a small button would move away in the middle of a click, and the click would be lost.
- **The page before stays for up to 120 ms** if the next one still waits. Going at once was tried too: it left an empty page for a tenth of a second, and was done no sooner.
- **It stays cheap.** At most 40 things move, and only what is in sight is looked at. With more, whole groups go together, such as the weeks of a full month. It uses the Web Animations API and no classes, because an editor reacts to those.
- **Drawing by hand** in a `Canvas`, say with `data-enter` what is a part: `one`, `each`, `parts` or `still`. Say `aria-busy` while some of it is on its way. Whoever measures something right after a page appears uses `shiftOf`, or finds it up to 10 pixels lower.

### Colors and signs of things

Any node can have a color, and an emoji or a picture ([what is kept](DESIGN.md#how-a-node-looks)). `leadOf` in the app says what stands in front of a name, and `LeadMark` draws it, everywhere. A screen that draws an icon of its own adds `lookOf(node)` to it.

- **A folder with something in it is full, and an empty one is an outline**, with or without a color. If nobody knows yet, it is drawn full, because hardly any are empty.
- **An emoji or a picture stands on the front of a folder.** Below 24 pixels it could not be told apart there, so it is larger and sticks out at the corner.
- **With anything else it stands in place of the icon.** Pictures have round corners, like the thumbnails of files, because what is round is a person. A sign that somebody chose also takes the place of a thumbnail. A color alone is a line around one.
- **`drawn` in `colors.ts` works out how light a color is**, from the hardest surface there is: a chosen row on any background that somebody may have. It has 3 to 1 there and 4.5 to 1 in high contrast, and `colors.test.ts` tries every hue. So orange and yellow are darker in the light.
- **Color is never all there is.** The name stands beside it, the color that is chosen has a ring, and each has a name for screen readers.

### Ideas

Ideas to try in the drafts. Each stays only if it survives being looked at.

- **Color means something is happening.** The shell has none. It appears for syncing, failing, unsaved, or another person's cursor. State always has a shape or a word too.
- **One list of actions.** Right-click, the command bar, shortcuts, the CLI and MCP read the same registry. Any action can be copied as a CLI command.
- **The path bar goes past files.** `/projects/api/code/src/main.rs` is two folders, a repository, a folder and a file. Every part is clickable, and you can type into it.
- **One node, several sizes.** The same file drawn as a word in a sentence, a row, a tile, a side panel or a full page, always recognizable. A row can show live state, such as a failing merge, where most file managers show only an icon.
- **Going deeper stays in one place.** Opening something grows it out of its row, and going back shrinks it to where it was.
- **History is a slider.** Drag it back and a document shows its old text and a folder shows what was in it. It is also where you undo what an AI did.
- **Say where a thing is.** Online, on this device or always synced, with one small mark that is the same for a file and an inbox. When the server is unreachable, say how old the view is.
- **Two ways in, one step apart.** Any item in an app can be shown in the tree, and any calendar in the tree opens in its app.
- **One picker for everything.** Things that do not fit stay visible but dimmed, with the reason, so nobody wonders where their folder went.
