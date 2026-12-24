# Drafts

Throwaway screens with made-up data. [docs/UI.md](../docs/UI.md) says what they are for. Nothing imports them and they talk to no server.

```
cd drafts
pnpm install
pnpm dev
```

Then open <http://localhost:5180/#/_>. It lists every screen with its awkward cases, and the phone beside each one shows it at phone width.

| Command | Does |
| --- | --- |
| `pnpm pictures` | Takes every case on a desktop and a phone, light and dark, into `pictures/`. Fails if a page logs an error, asks another server for something, or scrolls sideways. |
| `pnpm pictures tree-many` | The same, for cases whose name starts with that |
| `pnpm check` | Uses each screen with a mouse, a finger and a keyboard, and measures scrolling through 50,000 files |
| `pnpm build` | Type check and production build |

Both picture and check commands use a browser nobody sees. If it is missing, `pnpm exec playwright install chromium` gets it.

## Adding a screen

- One folder in `src/screens/`, with its own `cases.ts` and `check.ts`. Add those two to `src/cases.ts` and `tools/check.ts`, and the screen itself to `src/app.tsx`.
- The address is the path of the thing in the tree, and the thing decides which screen opens. `?case=` pretends something, such as `?case=offline`. Sharing also takes `?as=lee`, to see it as someone else.
- `src/shared/` has the window, the marks, the menu, the dialog and the made-up store. This is not a component library. That comes later, out of the screens the owner approves.
- Color means something is happening. Nothing else has any.
