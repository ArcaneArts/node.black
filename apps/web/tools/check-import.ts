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
import { chromium, webkit } from 'playwright';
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
page.on('console', (m) => m.type() === 'error' && !/40[1349]|422|net::ERR_|^WebSocket connection/.test(m.text()) && wrong.push(m.text()));
// WebKit says these when a page is left while something loads, and when a letter
// finds its height in two steps.
page.on('pageerror', (e) => !/^Load failed|^ResizeObserver loop/.test(e.message) && wrong.push(e.message));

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
const ask = (op: string, input: unknown) => page.evaluate(async ([what, sent]) => {
  const got = await fetch(`/v1/${what}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(sent) });
  if (!got.ok) throw new Error(`${what}: ${await got.text()}`);
  return (await got.json()) as unknown;
}, [op, input] as const);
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
  await step('IMP-65', async () => {
    for (const [n, text] of [[0, 'With 120, along the grain.'], [1, 'With 240, and wet.']] as const) {
      await at('company/Notion/Handbook/Work');
      await page.getByText('Sand it').nth(n).hover();
      await page.getByRole('button', { name: 'Open', exact: true }).nth(n).click();
      await says(text);
    }
  });
  await step('IMP-67', async () => {
    // What a row says is changed where it is read, and is there again afterwards.
    await page.getByRole('group', { name: 'Write something' }).locator('.cm-content').click();
    await page.keyboard.press('ControlOrMeta+End');
    await page.keyboard.type(' Then rinse it.');
    await page.waitForTimeout(1800);
    await page.reload();
    await says('With 240, and wet. Then rinse it.');
  });
  await step('IMP-66', async () => {
    const rows = async (table: string) => {
      const { ref } = (await ask('get', { ref: `/company/Notion/Handbook/${table}` })) as { ref: string };
      const shown = (await ask('call', { ref, action: 'look', input: { as_text: true } })) as { reply: { rows: { id: string; values?: Record<string, unknown> }[] } };
      return { ref, rows: shown.reply.rows, all: JSON.stringify(shown.reply.rows) };
    };
    const [boats, before] = [await rows('Boats'), await rows('Work')];
    const [plover] = boats.rows;
    await ask('call', { ref: boats.ref, action: 'change', input: { cells: [{ row: plover?.id, set: { Work: [] } }] } });
    const after = await rows('Work');
    if (before.all === after.all) throw new Error(`the other side did not change: ${after.all.slice(0, 600)}`);
  });
  await step('IMP-33', async () => {
    await at('launch');
    await press('Add');
    await page.getByRole('menuitem', { name: 'From another service' }).click();
    await page.getByRole('dialog').getByText('Google', { exact: true }).click();
    await says('Create export');
    await page.getByRole('button', { name: 'Choose the files' }).waitFor();
    await show('IMP-33');
    await page.keyboard.press('Escape');
  });
  await step('IMP-70', async () => {
    await at('avatars/dana/from before/takeout-20250401T080000Z-1-002.zip');
    await says('This is from Google.');
    await press('Bring it in');
    await says('gave you 7 files, 3 photos, 1 album, 2 calendars, 4 notes, 3 tasks, 1 megabyte of mail and 1 closed conversation');
    await says('2 files belong together');
  });
  await step('IMP-71', async () => {
    await says('1 photo in the trash');
    await says('Names of people in photos');
    await show('IMP-71');
  });
  await step('IMP-72', async () => {
    await page.getByRole('switch', { name: /closed conversation/ }).click();
    await press('Bring it in');
    await says('is here.');
    await says('Google Takeout, only for you');
    await show('IMP-72');
  });
  const GOOGLE = 'avatars/dana/from before/Google Takeout';
  await step('IMP-73', async () => {
    for (const [name, words] of [['Plan for the stand.docx', 'room to walk around it'], ['Costs.xlsx', 'Leaflets'], ['Talk.pptx', 'Small boats for small harbors']] as const) {
      await at(`${GOOGLE}/Drive/${name}`);
      // Word files are on pages of their own.
      const where = name.endsWith('.docx') ? page.frameLocator('iframe') : page;
      await where.getByText(words).first().waitFor();
      await show(`IMP-73 ${name}`);
    }
    await at(`${GOOGLE}/Drive`);
    await says('20 Nov 2024');
    await show('IMP-73');
  });
  await step('IMP-74', async () => {
    await at(`${GOOGLE}/Google Photos/Photos from 2024`);
    await says('4 Jul 2024');
    await says('5 Jul 2024');
    await show('IMP-74');
    await at(`${GOOGLE}/Google Photos/Photos from 2024/What was written under them.md`);
    await says(/The first evening, before the/);
    await show('IMP-74 note');
  });
  await step('IMP-75', async () => {
    await at(`${GOOGLE}/Google Photos`);
    await page.getByText(/^A week at the harbor/).first().dblclick();
    // As a picture, although it is only a link. So the folder opens as a gallery.
    await page.locator('main img[src*="small.jpg"]').first().waitFor();
    await says('jetty.jpg');
    await show('IMP-75');
  });
  await step('IMP-76', async () => {
    await at(`${GOOGLE}/Tasks/Before the show`);
    await says('Print the leaflets');
    await show('IMP-76');
  });
  await step('IMP-77', async () => {
    await at('avatars/dana/Google Takeout, only for you/Tom Beck');
    await says('Who has the key to the shed?');
    await page.getByText('1 reply').click();
    await says('it to the hall');
    await says('the way.png');
    await show('IMP-77');
  });
  await step('IMP-79', async () => {
    await at('avatars/dana/Google Takeout, only for you/Mail');
    await page.getByText('Trailer').first().click();
    await says('Brought in from Google by Dana.');
    await says('Then I come at eight.');
    await show('IMP-79');
    // IMP-80: nothing can be sent from there.
    const off = await page.getByRole('button', { name: 'Reply', exact: true }).last().evaluate((el) => el.getAttribute('aria-disabled') === 'true' || (el as HTMLButtonElement).disabled);
    if (!off) throw new Error('an answer can be written');
  });
  await step('IMP-78', async () => {
    const mika = await (await browser.newContext({ viewport: { width: 1300, height: 950 } })).newPage();
    await comeInAs(mika, links, 'mika');
    const found = await mika.evaluate(async () => {
      const got = await fetch('/v1/search', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ text: 'The trailer is ready' }) });
      return got.text();
    });
    await mika.context().close();
    if (/trailer is ready|only for you/.test(found)) throw new Error(`Mika found it: ${found.slice(0, 400)}`);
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
