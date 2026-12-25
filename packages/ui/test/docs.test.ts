// The docs are what an agent builds from, so they are held to the code.

import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { test } from 'node:test';
import { promisify } from 'node:util';

const at = (path: string) => new URL(`../${path}`, import.meta.url);
const read = (path: string) => readFile(at(path), 'utf8');

/** The names a module exports, without its types. */
function namesIn(source: string): string[] {
  const lists = [...source.matchAll(/export \{([^}]*)\}/g)].flatMap((one) => (one[1] ?? '').split(','));
  const listed = lists.map((one) => one.trim()).filter((one) => one && !one.startsWith('type '));
  const declared = [...source.matchAll(/^export (?:const|function) (\w+)/gm)].map((one) => one[1] ?? '');
  return [...listed.map((one) => one.split(' as ').at(-1) ?? one), ...declared];
}
const typesIn = (source: string): string[] => [
  ...[...source.matchAll(/export (type )?\{([^}]*)\}/g)].flatMap((one) => (one[2] ?? '').split(',').map((name) => name.trim()).filter((name) => one[1] || name.startsWith('type ')).map((name) => name.replace('type ', ''))),
  ...[...source.matchAll(/^export (?:interface|type) (\w+)/gm)].map((one) => one[1] ?? ''),
].filter(Boolean);

const docs = (await Promise.all((await readdir(at('docs'))).filter((one) => one.endsWith('.md')).map(async (name) => ({ name, text: await read(`docs/${name}`) }))));
const exported = namesIn(await read('src/index.ts'));
const components = exported.filter((one) => /^[A-Z][a-z]/.test(one));

test('every component has a page, and every page a component', () => {
  const described = docs.flatMap(({ text }) => [...text.matchAll(/^## (\w+)$/gm)].map((one) => one[1] ?? ''));
  assert.ok(components.length > 45, `only ${components.length} components were found`);
  assert.deepEqual(components.filter((one) => !described.includes(one)), [], 'these are not described in docs/');
  assert.deepEqual(described.filter((one) => !exported.includes(one)), [], 'these are described and do not exist');
});

test('every component can be seen in the workbench', async () => {
  const shown = new Set<string>();
  for (const name of await readdir(at('workbench/parts'))) for (const one of (await read(`workbench/parts/${name}`)).matchAll(/\bof: '(\w+)'/g)) shown.add(one[1] ?? '');
  const screens = await read('workbench/screens/index.tsx');
  assert.deepEqual(components.filter((one) => !shown.has(one) && !screens.includes(`<${one}`)).filter((one) => one !== 'Ui'), [], 'these have no specimen');
});

test('every example compiles', async () => {
  const ours = await read('src/index.ts');
  const given = await read('test/given.tsx');
  await rm(at('.examples'), { recursive: true, force: true });
  await mkdir(at('.examples'), { recursive: true });
  let many = 0;
  for (const { name, text } of docs) {
    const bodies = [...text.matchAll(/```tsx\n([\s\S]*?)```/g)].map((one) => one[1] ?? '');
    many += bodies.length;
    const drawn = bodies.map((body, i) => `export function Example${i + 1}() {\n${body.trimStart().startsWith('<') ? `return (\n${body});` : body}\n}`);
    const file = [
      `import { ${namesIn(ours).join(', ')} } from '../src/index.ts';`,
      `import type { ${typesIn(ours).join(', ')} } from '../src/index.ts';`,
      `import { ${namesIn(given).join(', ')} } from '../test/given.tsx';`,
      ...drawn,
    ].join('\n');
    await writeFile(at(`.examples/${name.replace('.md', '.tsx')}`), file);
  }
  assert.ok(many > 45, `only ${many} examples were found`);
  await writeFile(at('.examples/tsconfig.json'), JSON.stringify({ extends: '../tsconfig.json', compilerOptions: { noUnusedLocals: false, noUnusedParameters: false }, include: ['*.tsx'] }));
  const { stdout } = await promisify(execFile)('pnpm', ['exec', 'tsc', '--noEmit', '-p', '.examples'], { cwd: at('.') }).catch((e: { stdout: string }) => e);
  assert.equal(stdout, '', 'the examples do not compile');
});

test('only stylesheets hold colors, and only the base holds new ones', async () => {
  const wrong: string[] = [];
  for (const name of await readdir(at('src'))) {
    // Those two are where the colors are made that somebody chose for themselves.
    if (!/\.tsx?$/.test(name) || ['colors.ts', 'wear.ts'].includes(name)) continue;
    for (const one of (await read(`src/${name}`)).matchAll(/#[0-9a-f]{6}\b|\brgba?\(|\bhsla?\(/gi)) wrong.push(`${name}: ${one[0]}`);
  }
  assert.deepEqual(wrong, []);
});
