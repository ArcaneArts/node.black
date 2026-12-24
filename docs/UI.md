# node.black interface

Status: draft 2. Read [DESIGN.md](DESIGN.md) first for nodes, traits and types.

Two problems to solve. A light, a calendar and a Git repo should look like they came from the same place. And an agent building the fortieth screen should get it right without taste, because the style rules already work and agents still apply them differently every time.

## Why written rules drift

The style guide is good and it is prose. An agent reads "use a dialog on wide screens and a bottom sheet on phones", then picks a component, a width, a variant, some padding and a class name. Each pick is a chance to be slightly wrong, and forty screens of slightly wrong look like forty apps.

So we take the picks away. Screens say what the user is doing, and one package decides how that looks.

## Intents

A button is a shape. "Restart this server" is an intent. App code writes intents only:

```tsx
<ObjectScreen node={service}>
  <Status of="switch" />
  <Trend of="metrics.cpu" over="24h" />
  <Act on={service} do="deploy.rollback" main />
  <Act on={service} do="switch.set" input={{ on: false }} />
  <Feed of="logs" />
</ObjectScreen>
```

There is no color, size, variant, icon, spacing or class name to pass. `Act` looks up the action in the registry and finds its label, icon, effect and input fields. From that and the space available it decides everything else: a button, a menu entry or a swipe; where it goes; whether it needs input first; which shortcut it gets; what undo looks like.

| Group | Intent | Replaces choosing between |
| --- | --- | --- |
| Show | `Browse` | List, table, grid, cards, board |
| | `Facts` | Label and value layouts |
| | `Status` | Badge, dot, banner |
| | `Trend` | Chart types, sparkline, number |
| | `Feed` | Log view, activity list, comments |
| Do | `Act` | Button, menu item, icon button, swipe |
| | `Edit` | Every form field. The control comes from the field's type. |
| | `Create` | Dialog, sheet, inline form, full page |
| | `Pick` | Select, combobox, file picker, node picker |
| Move | `Open` | Link, row click, new tab |
| | `Sections` | Sidebar, tabs, bottom bar, segmented control |
| Tell | `Notice` | Toast, inline alert, status line |
| | `Nothing` | Empty, loading, offline, no access |
| | `Locked` | The request to widen an unlock |

Fourteen in all. If a screen needs something none of them say, that is a conversation about the list, not a one-off component.

`main` is the only emphasis allowed, once per screen. A second one fails the type check.

### Screens have fixed shapes

| Screen | For | Example |
| --- | --- | --- |
| `BrowseScreen` | Finding one thing among many | Drive, Code, Cloud |
| `ObjectScreen` | Understanding and acting on one thing | Droplet, repo, person |
| `EditorScreen` | Making something | Doc, code, spreadsheet |
| `TimeScreen` | Things arranged by date | Calendar |
| `ThreadScreen` | Conversation | Mail, pull request |
| `SetupScreen` | A few decisions in order | New project, invite |

A new app picks shapes and fills slots. It does not lay out a page.

### The way out

A calendar grid, a code editor and a terminal cannot be built from intents. `<Canvas reason="…">` allows custom drawing inside a fixed frame. CI counts canvases and lists them with their reasons, so each stays a decision someone made.

## Making the wrong thing hard

| Layer | Contains | Who may import it |
| --- | --- | --- |
| `@arcanearts/react` | Button, dialog, menu, sidebar, edge blur | Only the kit |
| `packages/kit` | Intents, screens, faces for generated types | Apps and faces |
| `packages/faces` | One folder per type | The kit's registry |
| `apps/web` | Data and intents | |

- **Types.** Intents have no `className` or `style`. Passing one is a compile error.
- **Lint.** App code cannot use raw HTML elements, import Arcane directly, or contain a color, pixel value or duration. Each error names the intent to use: "`<button>` is not allowed here. Use `<Act>`."
- **Pictures.** Every screen shape has an approved reference screen. CI compares against it. Right is defined by something we can look at.
- **Fresh agent test.** Keep about ten short briefs, such as "a screen for managing backup schedules". An agent with no history gets the brief and the kit docs, and builds it. We score lint errors, accessibility, canvas use and the picture. A kit change that lowers the score does not merge. This tests the kit, not the agent.

### Where each rule lives

| Style rule | Enforced by |
| --- | --- |
| One continuous shell, no dividers | The screens. There is no option for a border. |
| Dialog when wide, bottom sheet on phones | `Create`, `Edit` and `Pick` |
| One action list for right-click, long press, More button and shortcuts | `Act` and the action registry |
| Rows when people scan words, cards when they scan pictures | Each type declares which. `Browse` obeys. |
| Outside click closes, unless it holds a long form | The number of fields |
| One column forms, split into steps when long | `Create` and `SetupScreen` |
| Entrance motion, its 400 ms cap, reduced motion | `Browse` |
| Edge blur that fades out properly | The screens |
| The heading names the object | The `node` slot |
| Does this label help anyone decide? | A person. Some judgment stays judgment. |

## Built on Arcane

[`@arcanearts/react`](https://github.com/ArcaneArts/arcane/tree/work/tome-prism-style-redesign/packages/arcane) already has about 55 components made to these rules, including adaptive dialogs, adaptive navigation, edge blur and menu targets. It handles the Radix and UI SDK details. We do not need a separate shadcn kit, because Arcane does that job. The kit adds what Arcane should not know: nodes, traits, actions and access.

Arcane's catalog, Tome, becomes the workbench. It already has a page per component with a live example, adjustable parameters, source and docs. It needs these additions:

- **Everything at once.** One view shows every type at one size, where inconsistency is obvious. Switches for theme, width, density and reduced motion.
- **Hard cases on tap.** Empty, loading, offline, no access, a 200-character name, 50,000 children, right-to-left text. A new face gets these without asking.
- **Tune live.** Move a token and watch every face respond. Save writes the token file as a normal diff.
- **Compare.** Two or three versions side by side on the same data. The choice and reason go in a decision file, and the losers are deleted.
- **For agents.** Commands to list intents, render one in a given state and return a screenshot, so an agent can look at its own work next to its neighbors.

## The look

The base stays as it is: one continuous surface, mostly monochrome, near-black in dark mode, flat rows for words and full-bleed cards for pictures, short exponential ease-out motion, following the system theme. These are the additions.

### Five sizes, one node

Every type draws itself at five sizes. We call each drawing a face.

| Size | Where | A droplet shows | A calendar shows |
| --- | --- | --- | --- |
| Chip | Inside text, in picker results | Name, state dot | Name, color |
| Row | Lists | State, region, CPU now | Next event |
| Tile | Grids, dashboards | CPU line for the last hour | Today's events |
| Panel | Side preview, doc embeds | Graphs, restart, latest logs | Week, add event |
| Page | Its own URL | Everything | The full app |

Folder listings, search, the picker, embeds and notifications all use these faces. A type written once appears correctly in all of them, and it shows live state. In most file managers an icon tells you the file type. Here a row tells you the build is failing without opening it.

A type with no custom face gets one built from its traits: `rows` becomes a table, `metrics` a graph, `switch` a toggle, `logs` a tail. The same goes for classes people define.

### Color means something is happening

The shell has no color. Color appears for running, failing, on, unsaved, or a person's cursor. A page with no color on it has nothing that needs you. One accent stays available for the main action and the selection. State always has a shape or a word as well, for people who cannot tell the colors apart.

### Going deeper stays in one place

Opening a node grows its row or tile into the page, and going back shrinks it to where it was. The path bar keeps going past files: `/work/api/db/users/42` is a drive, a project, a database, a table and a row. Every part is clickable, and you can type into it.

### One list of actions

The right-click menu, command bar, shortcuts, CLI and MCP all read one registry. The command bar accepts the same words as the CLI. Any action can be copied as a CLI command, an HTTP request or a flow step, so people learn the API by using the app.

### Time is a control

Pages for nodes with history share one time slider. Drag it back and a doc shows its old text, a graph moves its window and a folder shows what was in it. It also shows what an agent did under an unlock, and can undo it.

### Say where it lives and how fresh it is

References carry a small mark for the service they belong to. When the source is unreachable, the face dims, shows "as of 4 min ago" and disables its actions. It never shows old numbers as current. Files show whether they are on this device, elsewhere, or both.

### The node picker

The file picker for everything. It takes a list of required traits. Nodes that do not match stay visible but dimmed, with the reason, so you are not left wondering where your folder went. It can create what you need on the spot. Picking grants access to that node and nothing else, and the picker says so.

## Applets, later

Because a screen is a tree of intents with no styling and no code, it can be written as data. An agent could make a small app for you by producing that tree. It would look right because the kit draws it, and it could only do what its unlock allows, because `Act` is the only way to do anything.

Nothing to build now. It does mean intents must stay serializable: action names and refs, never inline functions as the only option.

## First thing to build

1. Four intents, `Browse`, `Act`, `Edit` and `Pick`, in two screens, `BrowseScreen` and `ObjectScreen`.
2. Three types to draw with them: a folder, a service and a calendar.
3. Reference pictures for those, approved by a person.
4. Three briefs for the fresh agent test.

If agents pass those three briefs, add the rest. If they do not, the kit is wrong and is still cheap to change.
