// Goes through docs/qa/import.md in the app, on the demo and a real server. Each
// step here has the number it has there. It needs the program:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:import
// NBK is another path to it, SHOW keeps pictures there, and ONLY does the steps
// that begin so: ONLY=IMP-6

import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, type Page, webkit } from 'playwright';
import { comeInAs, readDemo } from './come-in.ts';

const NBK = process.env.NBK ?? fileURLToPath(new URL('../../../target/debug/nbk', import.meta.url));
const WEB = fileURLToPath(new URL('../dist', import.meta.url));
const { SHOW, ONLY, WITH } = process.env;
const folder = mkdtempSync(join(tmpdir(), 'nbk-import-'));
const nbk = spawn(NBK, ['demo', '--listen', '127.0.0.1:0', '--folder', folder, '--web', WEB], { stdio: ['ignore', 'pipe', 'inherit'] });
const { origin, links } = await readDemo(nbk);
if (SHOW) mkdirSync(SHOW, { recursive: true });

const browser = await (WITH === 'webkit' ? webkit : chromium).launch();
const wrong: string[] = [];
const failed: string[] = [];
const page = await (await browser.newContext({ viewport: { width: 1300, height: 950 } })).newPage();
// Others may keep the computer busy.
page.setDefaultTimeout(30_000);
await comeInAs(page, links, 'dana');
page.on('console', (m) => m.type() === 'error' && !/40[1349]|422|net::ERR_/.test(m.text()) && wrong.push(m.text()));
page.on('pageerror', (e) => wrong.push(e.message));

/** What is on the screen now, on a computer and a phone, light and dark. */
async function show(id: string): Promise<void> {
  if (!SHOW) return;
  for (const [size, width, height] of [['computer', 1300, 950], ['phone', 390, 844]] as const) {
    for (const colorScheme of ['light', 'dark'] as const) {
      await page.setViewportSize({ width, height });
      await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' });
      await page.waitForTimeout(250);
      await page.screenshot({ path: join(SHOW, `${id} ${size} ${colorScheme}.png`) });
    }
  }
  await page.setViewportSize({ width: 1300, height: 950 });
  await page.emulateMedia({ colorScheme: null, reducedMotion: null });
}
/** One step. If it fails, the others about the same service are left out, because
 * they need what it made. */
async function step(id: string, does: () => Promise<unknown>): Promise<void> {
  if (ONLY && !id.startsWith(ONLY)) return;
  const tens = id.slice(0, -1);
  if (failed.some((one) => one.startsWith(tens))) return void failed.push(id);
  const start = Date.now();
  try {
    await does();
    console.log(` ok  ${id} (${Date.now() - start} ms)`);
  } catch (e) {
    failed.push(id);
    console.log(`FAIL ${id}: ${(e instanceof Error ? e.message : String(e)).split('\n').slice(0, 12).join('\n     ')}`);
    console.log(`     ${(await page.locator('body').innerText().catch(() => '')).replaceAll('\n', ' | ').slice(0, 1500)}`);
    if (SHOW) await page.screenshot({ path: join(SHOW, `${id} failed.png`) }).catch(() => {});
  }
}
const says = (text: string | RegExp) => page.getByText(text).first().waitFor();
const press = (name: string | RegExp) => page.getByRole('button', { name }).first().click();
const at = (path: string) => page.goto(`${origin}/at/${path.split('/').map(encodeURIComponent).join('/')}`);
const row = (name: string) => page.locator(`[role=row]:has(b:text-is("${name}"))`).first();

try {
  await step('IMP-30', async () => {
    await at('launch');
    await press('Add');
    await page.getByRole('menuitem', { name: 'From another service' }).click();
    await says('Where are your things now?');
    await show('IMP-30');
    await page.getByRole('dialog').getByText('Notion', { exact: true }).click();
    await says('Export all workspace content');
    await show('IMP-30 Notion');
    await page.getByRole('button', { name: 'Back' }).first().click();
    await says('Where are your things now?');
    await page.keyboard.press('Escape');
  });

  await step('IMP-60', async () => {
    await at('company/Export-5b1d0c3e-Tidewater handbook.zip');
    await says('This is from Notion.');
    await press('Bring it in');
    await says('gave you 2 pages, 4 rows with a page, 2 tables and 3 files');
    await says('Where it goes');
    await show('IMP-60');
  });
  await step('IMP-61', async () => {
    await press('Bring it in');
    await says('is here.');
    await says('1 link in a table to something that is not in the file');
    await show('IMP-61');
    await press('Open it');
    await row('Handbook.md').waitFor();
  });
  await step('IMP-62', async () => {
    await at('company/Notion/Handbook.md');
    await says('Everything about how we build boats.');
    await show('IMP-62');
    await page.locator('main').getByText('Work', { exact: true }).click();
    await page.getByText('Open', { exact: true }).click();
    await says('Order oars');
  });
  await step('IMP-63', async () => {
    await at('company/Notion/Handbook/Work');
    await says('second round');
    await show('IMP-63');
    await page.getByText('Plover').first().waitFor();
  });
  await step('IMP-64', async () => {
    await at('company/Notion/Handbook/Boats');
    await page.getByText('Plover').first().hover();
    await page.getByRole('button', { name: 'Open', exact: true }).first().click();
    await says('39 kilos');
    await show('IMP-64');
  });
} finally {
  await browser.close();
  nbk.kill();
  await once(nbk, 'exit');
  rmSync(folder, { recursive: true, force: true, maxRetries: 5 });
}
if (wrong.length > 0) console.log(`The browser complained:\n  ${wrong.join('\n  ')}`);
if (failed.length > 0 || wrong.length > 0) {
  console.log(`Failed: ${failed.join(', ') || 'only what the browser said'}`);
  process.exit(1);
}
