// Edits real rich text files at random and lets the Mac's own reader say whether
// it still sees the same as we do. It reads the files and writes only copies.
//   node tools/rich-files.ts list.txt     a file with one path in each line
//   find / -name '*.rtf' 2>/dev/null > list.txt

import { execFile } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { isRich, read, THING } from '../src/rich/read.ts';
import { disturb } from '../test/rich.ts';

const run = promisify(execFile);
const files = readFileSync(process.argv[2] ?? '', 'utf8').trim().split('\n');
const folder = mkdtempSync(join(tmpdir(), 'rich-'));

/** The words, without what programs show in their own way: spaces, and the dots
 * and numbers of lists. */
const words = (text: string) => text.normalize('NFC').replace(/[\s\u00a0\u2028\ufffc\u00ad\u200b\u200e\u200f\ufeff]+/g, ' ').replaceAll('\u2011', '-').trim();
function mine(source: string, dots: boolean): string {
  const { text, things } = read(source);
  let out = text;
  for (const [at, { is, shown }] of [...things].reverse()) if (text[at] === THING) out = `${out.slice(0, at)}${is !== 'dot' ? ' ' : dots ? ` ${shown} ` : ''}${out.slice(at + 1)}`;
  return words(out);
}
async function mac(source: string, name: string): Promise<string> {
  const file = join(folder, `${name}.rtf`);
  writeFileSync(file, source, 'latin1');
  // With several at once it sometimes gives nothing, and no error.
  for (let tries = 0; ; tries++) {
    const { stdout } = await run('textutil', ['-convert', 'txt', '-stdout', '-encoding', 'UTF-8', file], { maxBuffer: 64 << 20, timeout: 8000 });
    if (stdout !== '' || tries === 3) return words(stdout);
  }
}

const count = { same: 0, wrong: 0, 'read differently before': 0 };
async function one(file: string, at: number): Promise<void> {
  const source = readFileSync(file, 'latin1');
  if (!isRich(source)) return;
  const agree = async (text: string, name: string) => { const seen = await mac(text, name); return seen === mine(text, true) || seen === mine(text, false); };
  if (!(await agree(source, `${at}`))) { count['read differently before'] += 1; console.log(` --  ${file}`); return; }
  // Large ones take long to look at after each step.
  const steps = source.length > 200_000 ? 4 : 25;
  const after = disturb(source, at + 1, steps);
  if (await agree(after, `${at}-after`)) { count.same += 1; return; }
  count.wrong += 1;
  const [a, b] = [mine(after, false), await mac(after, `${at}-after`)];
  let i = 0;
  while (a[i] === b[i] && i < a.length) i += 1;
  const show = (text: string) => JSON.stringify(text.slice(Math.max(0, i - 30), i + 40)).replace(/[^\x20-\x7e\u00c0-\u024f\u4e00-\u9fff]/g, (char) => `<${char.charCodeAt(0).toString(16)}>`);
  console.log(`FAIL ${file}\n     we see   ${show(a)}\n     it sees  ${show(b)}`);
}

const queue = files.map((file, at) => [file, at] as const);
await Promise.all(Array.from({ length: 6 }, async () => {
  for (let next = queue.shift(); next; next = queue.shift()) await one(...next).catch((e: unknown) => { count.wrong += 1; console.log(`FAIL ${next?.[0]}\n     ${String(e).slice(0, 600)}`); });
}));
rmSync(folder, { recursive: true, force: true });
console.log(Object.entries(count).map(([what, many]) => `${many} ${what}`).join(', '));
if (count.wrong > 0) process.exitCode = 1;
