# Terminal

A terminal in the browser for one on a computer. [COMPUTERS.md](../../docs/COMPUTERS.md#terminal) says what goes over the line. The letters are drawn by [xterm.js](https://xtermjs.org), and everything around them is here.

```tsx
const session = new Session({ open: (ask, hears) => wire.program({ ref, what: 'terminal', ask }, hears) });
return <TerminalView session={session} shown label="Terminal on workshop" />;
```

| File | Holds |
| --- | --- |
| `session.ts` | One terminal and its connection: opening it, going back to it, saying what was seen. Knows nothing about a screen |
| `view.tsx` | The screen: xterm.js, finding, links, what to say about the connection |
| `paste.ts` | What of the clipboard may go in |
| `keys.ts`, `keyrow.tsx` | The keys that a phone has not |
| `touch.ts` | Scrolling, pinching and holding with a finger |

`pnpm test` runs what needs no browser. `pnpm --dir apps/web check:terminal` uses all of it on a real server and a real computer, in Chromium and in WebKit as a phone.
