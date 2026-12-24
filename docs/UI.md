# node.black interface

Status: draft 3. Read [DESIGN.md](DESIGN.md) first. The first screens are being drafted in [`drafts/`](../drafts/README.md). Since [round 5](DECISIONS.md#2026-12-24-round-5-answers) they are taken as the look, and the owner's yes or no comes at the end, when everything can be tried.

Two goals. Everything should look like it came from the same place. And an AI building the fortieth screen should get it right without taste, because the style rules already work and agents still apply them differently every time.

Draft 2 tried to design the component system first. We do it the other way round now: make real screens, get them right by looking at them, then take the components out of what we approved.

## How screens get made

1. **Draft.** Build a screen quickly with made-up data. Any markup is allowed. It lives in `drafts/`, runs in a browser, and nothing imports it.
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
| Sharing | People and avatars in one list, Read, Write or Admin, only this folder, until |
| A user | Their account, devices, connected AIs, what each can reach and has opened, storage. The same screen for a person and an avatar. |

**Batch two**

| Screen | Must show |
| --- | --- |
| Activity and storage | One screen that works on any folder: what changed, who opened what, what uses the space, what is stuck |
| Sync | What this device keeps, what is still moving, conflicts |
| A repository | Files, branches, a pull request, unfinished work on another computer |
| A document | The editor on a Markdown file and an RTF file, with different toolbars |
| Calendar | A draft only, to check that an app and the tree feel like one product |
| The tray | What is moving, what is stuck, what needs a decision, pause |
| Removing a person | Who gets their things, or decide later. Impersonating, with a bar that never lets you forget it. |

**Drafted so far**

| Screen | State |
| --- | --- |
| The tree | Drafted |
| A file | Drafted |
| Sharing | Drafted |
| A user | Drafted |

Every draft gets the awkward cases before it can be approved: empty, loading, offline, no access, a 200-character name, 50,000 files, and a phone.

## Components say what, not how

When we break the screens apart, a component is named for what the person is doing. "Button" is a shape. "Do this action" is an intent. A screen that says only what it means has nothing left to get wrong:

```tsx
<ObjectScreen node={file}>
  <Preview of={file} />
  <Act on={file} do="share.open" main />
  <Act on={file} do="file.download" />
  <Feed of="history" />
</ObjectScreen>
```

There is no color, size, icon or class name to pass. `Act` finds its label, icon and shortcut from the action itself, then decides whether to be a button, a menu entry or a swipe.

The real list comes out of step 3. This is a guess at what it will hold, to check against and not to build from:

| Group | Likely components |
| --- | --- |
| Show | `Browse` for lists and grids, `Facts`, `Status`, `Trend`, `Feed`, `Preview` |
| Do | `Act`, `Edit`, `Create`, `Pick` |
| Move around | `Open`, `Sections` |
| Tell | `Notice`, `Nothing` for empty and offline, `NoAccess` |
| Whole screens | `BrowseScreen`, `ObjectScreen`, `EditorScreen`, later `TimeScreen` and `ThreadScreen` |

Some things cannot be made from parts, such as a code editor. `<Canvas reason="…">` allows custom drawing inside a fixed frame. CI lists every canvas with its reason, so each stays a decision someone made.

## Keeping it that way

These switch on at step 6, when there is something worth protecting.

- **Types.** Components have no `className` or `style`. Passing one is a compile error.
- **Lint.** Screens cannot use raw HTML or contain a color, pixel value or duration. Each error names the component to use.
- **Pictures.** CI compares each screen to its approved picture.
- **Fresh agent test.** Keep about ten short briefs, such as "a screen for managing backup schedules". An agent with no history gets the brief and the component docs, and builds it. If the result looks wrong, the components are wrong. This tests them, not the agent.
- **A workbench.** One page showing every component in every state, side by side, where inconsistency is obvious. Agents can ask it for a picture of their own work.

## What sits underneath

Focus, menus, dialogs and keyboard handling are hard to get right and invisible when they are. [Radix](https://www.radix-ui.com/primitives) handles those with no look of its own, so it is the default base once we reach step 3. Drafts can use anything.

ArcaneArts also has a React component library in the [Arcane](https://github.com/ArcaneArts/arcane) repository, on an unmerged branch. We do not depend on it. Its edge blur and adaptive dialogs are worth reading when we need those.

## The look

The base is the existing `$ux` style: one continuous surface with no dividers, mostly monochrome, near-black in dark mode, flat rows for words and full-bleed cards for pictures, short exponential ease-out motion, following the system theme.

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
