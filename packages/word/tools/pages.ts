// Looks at the pages before and after, as LibreOffice draws them. It needs
// `soffice` and `pdftoppm`, so it runs on GitHub:
//   gh workflow run Try --ref your/branch -f web=true -f run='sudo apt-get update -qq && sudo apt-get install -y -qq --no-install-recommends libreoffice-writer poppler-utils fonts-liberation fonts-crosextra-carlito && KEEP=/tmp/keep pnpm --dir packages/word check && node packages/word/tools/pages.ts /tmp/keep'

import { execFileSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const from = process.argv[2] ?? '';
const out = mkdtempSync(join(tmpdir(), 'pages-'));
const files = readdirSync(from).filter((one) => one.endsWith('.docx'));
execFileSync('soffice', ['--headless', '--convert-to', 'pdf', '--outdir', out, ...files.map((one) => join(from, one))], { stdio: 'ignore' });

/** Each page as raw gray pixels. */
function pagesOf(name: string): { wide: number; high: number; pixels: Uint8Array }[] {
  const pdf = join(out, `${name}.pdf`);
  execFileSync('pdftoppm', ['-r', '50', '-gray', pdf, join(out, name)]);
  return readdirSync(out).filter((one) => one.startsWith(`${name}-`) && one.endsWith('.pgm')).sort().map((one) => {
    const bytes = readFileSync(join(out, one));
    const [head = '', wide, high] = /^P5\s+(\d+)\s+(\d+)\s+\d+\s/.exec(bytes.subarray(0, 60).toString('latin1')) ?? [];
    return { wide: Number(wide), high: Number(high), pixels: bytes.subarray(head.length) };
  });
}

let bad = 0;
for (const name of files.filter((one) => one.endsWith('.before.docx')).map((one) => one.replace('.before.docx', '')).sort()) {
  const [before, after] = [pagesOf(`${name}.before`), pagesOf(`${name}.after`)];
  const differ = before.flatMap((one, i) => {
    const other = after[i];
    if (!other || other.wide !== one.wide || other.high !== one.high) return [`${i + 1} has another size`];
    const rows = Array.from({ length: one.high }, (_, y) => y).filter((y) => !Buffer.from(one.pixels.subarray(y * one.wide, (y + 1) * one.wide)).equals(Buffer.from(other.pixels.subarray(y * one.wide, (y + 1) * one.wide))));
    return rows.length > 0 ? [`${i + 1} (${Math.round((100 * rows.length) / one.high)}% of its height)`] : [];
  });
  const fine = before.length === after.length && before.length > 0 && differ.length > 0;
  if (!fine) bad += 1;
  console.log(`${fine ? 'ok ' : 'NO '} ${name}: ${before.length} pages before, ${after.length} after. Different: page ${differ.join(', ') || 'none'}`);
}
process.exitCode = bad > 0 ? 1 : 0;
