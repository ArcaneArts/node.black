// Every screen shows what people wrote and has a place to write. Neither may
// bring the whole editor along.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { test } from 'node:test';

/** Everything a file needs right away. What it loads later does not count. */
function needs(file: string, seen = new Set<string>()): Set<string> {
  if (seen.has(file)) return seen;
  seen.add(file);
  if (!/\.tsx?$/.test(file)) return seen;
  for (const found of readFileSync(file, 'utf8').matchAll(/^(?:import|export) (?!type )(?:[^'";]*? from )?'([^']+)';/gm)) {
    const [, name = ''] = found;
    // An import of types alone is gone once it is built.
    const inner = /\{([^}]*)\}/.exec(found[0])?.[1];
    if (inner && !/^import \w/.test(found[0]) && inner.split(',').every((one) => !one.trim() || one.trim().startsWith('type '))) continue;
    if (name.startsWith('.')) needs(resolve(dirname(file), name), seen);
    else seen.add(name);
  }
  return seen;
}

test('writing and showing something short does not need the editor', () => {
  const all = [...needs(new URL('../src/small.tsx', import.meta.url).pathname)].map((one) => one.replace(/^.*\/src\//, ''));
  assert.ok(all.includes('markdown/outline.ts') && all.includes('@lezer/markdown'), all.join(' '));
  assert.deepEqual(all.filter((one) => one.startsWith('@codemirror') || ['editor.ts', 'small-editor.ts', 'editor.css', 'colors.ts', 'lucide-react'].includes(one)), []);
});
