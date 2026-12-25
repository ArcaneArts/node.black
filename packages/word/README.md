# Word files

Shows a `.docx` on its pages and changes it, without losing what is in it. [FORMATS.md](../../docs/FORMATS.md#changing-word-files) says what is kept.

```tsx
import { Word, type WordHandle } from '@node-black/word';

const word = useRef<WordHandle>(null);

<Word
  ref={word} label={node.name} bytes={bytes} locked={!can}
  onOpened={(losses, tracks) => …}   // what saving would lose, in words
  onRefused={(why) => …}             // show its text instead
  onChange={() => later(save)}
/>

const saved = await word.current.save(0);   // null if nothing was changed
```

Put it in a `Canvas`, and load it with `lazy`. The app that contains it needs the plugin in its `vite.config.ts`: `wordFrame()` from `@node-black/word/vite`. [The page of a file](../../drivers/files/web/src/word-page.tsx) shows how to save, and what to do when two people change it.

## How it is made

| Folder | What |
| --- | --- |
| `frame/` | Runs in a frame with `sandbox="allow-scripts"` and nothing more. The only place where a file is opened. |
| `src/` | The frame around it, the bar, and `line.ts`: all that the two say to each other |
| `src/keep/` | Compares what was saved with what was there, and puts back what nobody touched |
| `vite.ts` | Builds the frame as one plain script. A frame without an address can load that, and no module. It is kept in `node_modules/.cache`, so only the first build takes long. |

**A message is the only way in or out.** The frame asks for fonts by name. The app answers for names on its list, and for nothing else.

**A new version of the editor** has to pass `pnpm check` first. Only `core`, `fonts` and `i18n` may come in. The other packages need a paid license.

## Trying it

| Command | Does |
| --- | --- |
| `pnpm test` | The keeper, with all 24 files |
| `pnpm check` | Types a word into each file in Chromium, saves, and compares everything. Tries to get out of the frame. `pnpm check tables` takes only some, `BROWSER=webkit` another browser, `KEEP=folder` keeps files and pictures. |
| `node tools/pages.ts folder` | Draws the kept files with LibreOffice, before and after |
| `NBK=path pnpm --dir apps/web check:word` | The whole page on a real server, with two people |
