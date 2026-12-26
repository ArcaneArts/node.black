# Components

Every screen in node.black is made from these, and from nothing else. A screen says what it means, and the components decide how that looks. So there is no color, size, space or class name to pass, and passing one is a type error.

Read this page, then the one page below that covers your job. Copy from the [example screens](workbench/screens/index.tsx): there is one for a folder, mail, chat, tasks, a calendar, a note, a pull request and a form.

| Page | Covers |
| --- | --- |
| [The app](docs/app.md) | `Ui`, `Shell`, `CommandBar`, `DropArea` |
| [A screen](docs/screen.md) | `Screen`, `Split`, `Section`, `Beside`, `Tabs`, words, `Canvas` |
| [Show](docs/show.md) | `Browse`, `Board`, `List`, `Summary`, `Feed`, `History`, charts, marks |
| [Do](docs/do.md) | Actions, `Act`, `ActMenu`, `Dialog`, `rename` |
| [Ask](docs/ask.md) | `Form`, `Settings`, choices, pickers, `Addresses`, `Find`, `Found` |
| [Talk](docs/talk.md) | `Comments`, `Thread`, `Compose`, `Letter` |
| [Tell](docs/tell.md) | `say`, `Strip`, `Offline`, `Nothing`, `NoAccess`, `Loading` |

## Which one

| You have | Use |
| --- | --- |
| Many things people scan by name | `Browse` |
| Many things people know by sight | `Browse as="pictures"` |
| Things in stages, moved from one to the next | `Board` |
| A handful of things in a panel or a dialog | `List` |
| One thing, chosen from a list | `Summary`, in the `panel` of the `Screen` |
| One thing, for a moment, without leaving the list | `QuickLook`, in the `quick` of the list |
| One thing, by itself | `Screen` with a `Heading` or a `Headline` |
| A list with what is chosen from it beside it | `Split` |
| Messages between people | `Thread` with `Compose` in the `foot` |
| A mail somebody writes | `Letter` |
| Passwords, keys or variables | `Covered` |
| Remarks about a thing | `Comments`, in the `panel` |
| What a program printed | `Printed` |
| Several fields to fill in | `Form` |
| One setting that is on or off | `Switch` |
| Hundreds of values somebody else named, such as in a file | `Settings` |
| What a search found, with some of its text | `Found` |
| One of up to five | `OneOf` |
| One of many | `PickOne` |
| A color | `PickColor` |
| The color, the emoji or the picture of a thing | `Appearance` |

## Rules

1. **One `Screen` for each page**, with at most one `main` action: the thing people came to do.
2. **Declare actions once**, with `acts`. The button, the menu, the key, the swipe and the command bar all come from there.
3. **Never ask "are you sure".** Do it, then `say` what happened, with a way to undo it.
4. **Show why something cannot be done** with `not`. Do not hide it. Use `fits` only where it makes no sense at all.
5. **Color means something is happening.** Use `live` and `Status` for that. Content may have a `tint`, always beside its name.
6. **Handle every state**: `Loading`, `Nothing`, `Offline`, `NotHere`, `NoAccess`.
7. **Keep words short.** `Add`, not `Create new item`. No sentence that explains what is already in sight.
8. **If something is missing, say so.** Do not build it from other markup. `pnpm lint` refuses it. `Canvas` is for an editor, a calendar grid, a table grid or a code view, and needs a reason.

## The workbench

```
pnpm --dir packages/ui dev
```

Then open <http://localhost:5181>. It shows every component in every state, and the example screens.

| Command | Does |
| --- | --- |
| `pnpm pictures` | Takes everything on a desktop and a phone, light and dark, into `pictures/`. Fails if a page logs an error, asks another server for something or scrolls sideways. |
| `pnpm pictures chat Board` | Only these screens, sheets or components |
| `pnpm check` | Uses them with a mouse, a finger and a keyboard |
| `pnpm lint`, at the top of the repository | Reads every screen, and refuses raw HTML, class names, colors and sizes outside a `Canvas`. It says what to use instead, and lists every canvas. |
| `pnpm test` | Checks the docs: every component is described and shown, and every example compiles |

## Adding or changing one

A new component needs a specimen in `workbench/parts/`, a section in `docs/` and, if it reacts to anything, a check in `tools/checks.ts`. Name it for what a person does with it. Give it no way to change how it looks.
