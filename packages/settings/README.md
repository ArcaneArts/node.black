# Files with settings, in the browser

Reads JSON, YAML, TOML, `.properties`, INI and XML, says where each value stands, and works out the few letters that change one. All of that is Rust, in [`crates/nbk-settings`](../../crates/nbk-settings/src/lib.rs), which the server uses as well. This package makes WebAssembly of it and gives it types. [What it does and what it refuses](../../docs/FORMATS.md#files-with-settings).

```ts
const settings = await loadSettings();
const found = settings.read(text, 'yaml');
if (found.how === 'read') settings.set(text, 'yaml', 4, { kind: 'text', text: 'no' }); // { how: 'fine', puts: [{ from: 31, to: 35, insert: '"no"' }] }
```

A text has `\n` at the end of its lines and no mark at its start, as in the editor. Places are counted as JavaScript counts letters.

| | |
| --- | --- |
| `src/index.ts` | What the web app uses |
| `wasm/` | The functions that JavaScript calls. They hold no rules of their own |
| `make.ts` | Runs `cargo`. Half a minute the first time, nothing after that. It needs `rustup target add wasm32-unknown-unknown` once |
| `vite.ts` | Puts it in an app, inside of a script, because the apps for phones and desktops may not fetch anything |

The page needs `'wasm-unsafe-eval'` in its policy. Without it, or in a browser that is too old, files open as code.
