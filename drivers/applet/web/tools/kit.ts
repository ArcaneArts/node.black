// Writes `src/kit.js`, which the server uses to try an app, and `src/guide.md`,
// which an AI reads. `--check` only says whether they are up to date.
import { readFileSync, writeFileSync } from 'node:fs';
import { kitForServer } from './build.ts';

import { GUIDE } from '../src/kit/guide.ts';

const kit = `// Made by \`pnpm --dir drivers/applet/web kit\`. Never changed by hand.\n// It holds React and react-reconciler (MIT, Meta), acorn and acorn-jsx (MIT), and our own code.\n${(await kitForServer()).trimEnd()}\n`;
for (const [name, made] of [['kit.js', kit], ['guide.md', GUIDE]] as const) {
  const at = new URL(`../../src/${name}`, import.meta.url);
  if (!process.argv.includes('--check')) writeFileSync(at, made);
  else if (readFileSync(at, 'utf8') !== made) {
    console.error(`drivers/applet/src/${name} is old. Run: pnpm --dir drivers/applet/web kit`);
    process.exitCode = 1;
  }
}
