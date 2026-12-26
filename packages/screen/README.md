# Screen

The screen of a computer in the browser. [COMPUTERS.md](../../docs/COMPUTERS.md#screen) says how a picture is told, and why like that.

```tsx
const session = new Session((ask, hears) => wire.program({ ref, what: 'desktop', ask }, hears));
return <ScreenView session={session} label="The screen of workshop" />;
```

| File | Holds |
| --- | --- |
| `session.ts` | The connection, and putting a picture together from what comes. Knows nothing about a canvas |
| `draw.ts` | Drawing it |
| `place.ts` | Which dot of that screen is where on this one: all of it, larger, moved |
| `keys.ts` | Which key of this keyboard is which there |
| `fingers.ts` | A finger as a mouse |
| `view.tsx` | All of it together |

`pnpm test` runs what needs no browser. `pnpm --dir apps/web check:screen` uses it on a real server, with a computer whose screen is made up.
