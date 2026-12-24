# node.black interface

Status: draft 1. Read [DESIGN.md](DESIGN.md) first for nodes, traits and types.

The problem to solve is consistency across things that have nothing in common. A light, a calendar and a Git repo should look like they came from the same place, and the fiftieth type should fit as well as the first.

## The base we keep

- The shell is one continuous surface. No divider lines between sidebar, header and content.
- Mostly monochrome, on a near-black canvas in dark mode. Light, Dark and System, defaulting to System.
- Flat rows when people scan names and numbers. Image-first cards when they scan pictures.
- Bottom tabs and bottom flyouts at phone width. Sidebar and dialogs when wider. Width decides, not the device.
- Dialogs close on an outside click unless they hold a long form. Forms are one column.
- Short exponential ease-out motion, off when the system asks for reduced motion.

## What is new here

### Five sizes, one node

Every type draws itself at five sizes. We call each drawing a face.

| Size | Where | A droplet shows | A calendar shows |
| --- | --- | --- | --- |
| Chip | Inside text, in picker results | Name, state dot | Name, color |
| Row | Lists | State, region, CPU now | Next event |
| Tile | Grids, dashboards | CPU line for the last hour | Today's events |
| Panel | Side preview, doc embeds | Graphs, restart, latest logs | Week, add event |
| Page | Its own URL | Everything | The full app |

Folder listings, search results, the picker, doc embeds, dashboards and notifications all use these faces. A new type written once appears correctly in all of them.

A face shows live state. In most file managers an icon tells you the file type. Here a row tells you the build is failing without opening it.

### A face you did not have to write

A type with no custom face gets one built from its traits. `rows` becomes a table, `metrics` a graph, `switch` a toggle, `logs` a tail, and actions become buttons in order of effect. A provider author ships something usable with no frontend code, then replaces only the sizes worth improving.

### Color means something is happening

The shell has no color. Color appears for running, failing, on, unsaved, or a person's cursor. A page with no color on it has nothing that needs you. One accent stays available for the main action and the current selection. State always has a shape or a word as well, for people who cannot tell the colors apart.

### Going deeper stays in one place

Opening a node grows its row or tile into the page, and going back shrinks it to where it was. The path bar keeps going past files: `/work/api/db/users/42` is a drive, a project, a database, a table and a row, and every part is clickable. You can also type into it.

### One list of actions

The right-click menu, the command bar, keyboard shortcuts, the CLI and MCP all read the same action registry. The command bar accepts the same words as the CLI. Any action's menu can copy it as a CLI command, an HTTP request or a flow step. People learn the API by using the app.

Destroy, spend and send actions sit apart from the rest in every one of those places, and the button names the thing: "Destroy api-prod-1", never "OK".

### Time is a control

Many nodes have history, so pages for those nodes share one time slider. Drag it back and a doc shows its old text, a graph moves its window and a folder shows what was in it. It appears only for types with real history.

### Say where it lives and how fresh it is

People need to know whether they are changing a file or a real server. References carry a small mark with the service they belong to. When the source is unreachable, the face dims, shows "as of 4 min ago" and disables its actions. It never shows old numbers as current.

### The node picker

This is the file picker for everything, and it gets as much care as any app. It takes a list of required traits. Nodes that do not match stay visible but dimmed, with the reason, so you are not left wondering where your folder went. It can create the thing you need on the spot. Picking grants access to that node and nothing else, and the picker says so.

## Layers

| Layer | Contains | May use |
| --- | --- | --- |
| Tokens | Color, spacing, type, radius, motion | Nothing |
| Controls | Button, field, dialog, menu, built on shadcn | Tokens |
| Node parts | Row, tile, path bar, picker, action menu | Controls |
| Faces | One folder per type | Node parts, controls |
| Apps | Drive, Calendar, Code, Cloud | Everything above |

Lint enforces it. Apps and faces cannot import shadcn or Radix, and cannot contain a raw color, pixel radius or duration. If a face needs something the controls lack, the control gets added for everyone.

## The workbench

`apps/workbench` is where the interface gets designed, before and apart from the product. It runs on fixture nodes with no server.

**See everything.** Each component and face on a plain stage, across theme, width, density, input type and reduced motion. One view shows every type at one size, which is where inconsistency becomes obvious.

**Hard cases on tap.** Every fixture set includes empty, loading, offline, no access, a 200-character name, 50,000 children, and right-to-left text. A new face gets these without asking.

**Tune live.** Change a token with a slider and watch all the faces respond. Save writes the token file, so a design change is a normal diff.

**Compare options.** Put two or three versions of a component side by side on the same data, use them, and pick one. The choice and the reason go in a short decision file. The rejected versions get deleted.

**Face studio.** Point it at a type's schema and get the generated face at all five sizes. Then override one.

**Usable by agents.** The workbench has commands to list components, render one in a given state and return a screenshot. An agent designing a face can look at its own work and compare it with its neighbors.

**A gate.** CI renders the grid and compares screenshots. An intended change updates the images in the same pull request, so reviewers see the visual diff.

Users could later get a version of this for building dashboards, because tiles, the picker and flows are already the parts. That is question 12 in the design.

## A component is done when

- It works by keyboard and touch, with visible focus.
- It has every hard-case fixture in light and dark, at phone and wide widths.
- It uses tokens only.
- It has appeared next to at least two unrelated types in the workbench and looks like it belongs.

## First thing to design

The shell, the row and the picker, using a folder, a droplet and a calendar as the sample types. If those three look right together, the rest has a pattern to follow. The workbench should hold two or three real directions for them before we pick a typeface, an accent or a density.
