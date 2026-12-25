// Makes the WebAssembly out of `wasm/`, with cargo. It takes half a minute the
// first time and nothing after that, because cargo knows what changed.
//
// It needs `rustup target add wasm32-unknown-unknown` once.

import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

const HERE = new URL('./wasm/', import.meta.url).pathname;

export function make(): Uint8Array {
  const said = execFileSync('cargo', ['build', '--quiet', '--locked', '--target', 'wasm32-unknown-unknown', '--profile', 'web', '--message-format', 'json-render-diagnostics'], { cwd: HERE, stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 1 << 28, encoding: 'utf8' });
  // Cargo says where it put it, because that can be anywhere.
  const files = said.split('\n').filter((line) => line.startsWith('{')).flatMap((line) => (JSON.parse(line) as { filenames?: string[] }).filenames ?? []);
  const made = files.findLast((name) => name.endsWith('nbk_settings_web.wasm'));
  if (!made) throw new Error('cargo did not say where it put nbk_settings_web.wasm');
  return readFileSync(made);
}
