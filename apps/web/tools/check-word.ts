// Changes Word files in the app, on the demo and a real server, and looks at what
// was saved. It needs the program:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:word
// NBK is another path to it, SHOW keeps a picture of every step there, and
// BROWSER=webkit takes that one.

import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { compare } from '@node-black/word/keep';
import { MADE, png } from '@node-black/word/made';
import { pack, unpack } from '@node-black/word/zip';
import { chromium, type FrameLocator, type Page, webkit } from 'playwright';

const NBK = process.env.NBK ?? fileURLToPath(new URL('../../../target/debug/nbk', import.meta.url));
const WEB = fileURLToPath(new URL('../dist', import.meta.url));
const { SHOW } = process.env;
let origin = '';
/** The links that the demo prints, by who they are for. */
const links = new Map<string, string>();
const folder = mkdtempSync(join(tmpdir(), 'nbk-word-'));
const nbk = spawn(NBK, ['demo', '--listen', '127.0.0.1:0', '--folder', folder, '--web', WEB], { stdio: ['ignore', 'pipe', 'inherit'] });
// It goes on running, so a line that never comes would be waited for without an end.
const late = setTimeout(() => { nbk.kill(); }, 180_000);
for await (const line of createInterface(nbk.stdout)) {
  origin ||= /is at (http:\S+)/.exec(line)?.[1] ?? '';
  const [, link, who] = /(http:\S+\/in\/([a-z]+)-\S+)/.exec(line) ?? [];
  if (link && who) links.set(who, link);
  else if (links.size > 0) break;
}
clearTimeout(late);
if (!origin || links.size === 0) throw new Error('the demo did not start');
if (SHOW) mkdirSync(SHOW, { recursive: true });

const browser = await (process.env.BROWSER === 'webkit' ? webkit : chromium).launch();
const wrong: string[] = [];

/** Somebody's own browser, signed in. */
async function as(who: string, size = { width: 1400, height: 950 }): Promise<Page> {
  const page = await (await browser.newContext({ viewport: size })).newPage();
  page.setDefaultTimeout(15_000);
  const link = links.get(who);
  if (!link) throw new Error(`the demo has no link for ${who}`);
  await page.goto(link);
  await page.locator('.nb-shell').waitFor();
  page.on('console', (m) => m.type() === 'error' && !/40[1349]|422|net::ERR_/.test(m.text()) && wrong.push(`${who}: ${m.text()}`));
  // WebKit says the second when somebody leaves while a page is still loading.
  page.on('pageerror', (e) => !/Importing a module script failed/.test(e.message) && wrong.push(`${who}: ${e.message}`));
  page.on('request', (one) => { if (!/^(?:data|blob|about):/.test(one.url()) && !one.url().startsWith(origin)) wrong.push(`${who}: it asked for ${one.url()}`); });
  return page;
}
const put = (page: Page, name: string, bytes: Uint8Array) => page.evaluate(async ([to, all]) => {
  const got = await fetch(`/v1/create?${new URLSearchParams({ in: '/legal', name: to })}`, { method: 'POST', body: new Uint8Array(all) });
  if (!got.ok) throw new Error(await got.text());
}, [name, [...bytes]] as const);
const get = async (page: Page, path: string) => Uint8Array.from(await page.evaluate(async (ref) => {
  const got = await fetch(`/v1/read?${new URLSearchParams({ ref })}`);
  if (!got.ok) throw new Error(`${ref}: ${got.status} ${await got.text()}`);
  return [...new Uint8Array(await got.arrayBuffer())];
}, path));
/** What our own reader finds in it, `nbk-formats`. */
const textIn = async (page: Page, path: string) => new TextDecoder().decode(await get(page, `${path}/text.md`));
const names = (page: Page) => page.evaluate(async () => ((await (await fetch('/v1/list?ref=/legal')).json()) as { items: { name: string }[] }).items.map((one) => one.name));
const go = async (page: Page, name: string): Promise<FrameLocator> => {
  await page.goto(`${origin}/at/legal/${encodeURIComponent(name)}`);
  await page.locator('iframe[data-open]').waitFor();
  return page.frameLocator('iframe');
};
const words = (frame: FrameLocator, text: string) => frame.locator('.docx-line', { hasText: text }).first();
/** Puts the cursor at the end of the line with these words. */
const after = async (page: Page, frame: FrameLocator, text: string) => {
  await words(frame, text).click();
  await page.keyboard.press('End');
};
const saved = async (page: Page) => {
  await page.waitForTimeout(1200);
  await page.getByText('Saving', { exact: true }).waitFor({ state: 'detached' });
};
const must = (is: boolean, why: string) => { if (!is) throw new Error(why); };
const until = async (what: () => Promise<boolean>, why: string) => {
  for (let i = 0; i < 100; i += 1) {
    if (await what()) return;
    await new Promise((done) => { setTimeout(done, 200); });
  }
  throw new Error(why);
};

const AGREEMENT = 'agreement with Aldersund.docx';
const checks: Readonly<Record<string, () => Promise<Page[]>>> = {
  'text and formatting are changed and saved': async () => {
    const page = await as('dana');
    const path = `/legal/${AGREEMENT}`;
    const before = unpack(await get(page, path));
    const frame = await go(page, AGREEMENT);
    await after(page, frame, 'Spruce with knots goes back.');
    await page.keyboard.type(' Two of three is enough.');
    await page.keyboard.press('Enter');
    await page.keyboard.press('ControlOrMeta+b');
    await page.keyboard.type('Bold words');
    await page.keyboard.press('ControlOrMeta+b');
    await page.keyboard.press('Enter');
    await page.keyboard.type('A new part');
    await page.getByRole('button', { name: /^(?:Style|Text|Normal|Heading|Title)/ }).click();
    await page.getByRole('menuitem', { name: 'Heading 1' }).or(page.getByRole('menuitemcheckbox', { name: 'Heading 1' })).or(page.getByRole('menuitemradio', { name: 'Heading 1' })).click();
    // A cell of the table.
    await after(page, frame, '160 sheets');
    await page.keyboard.type(' or more');
    await saved(page);
    // It stays open where it was, with everything that can be undone.
    must(await page.getByRole('button', { name: 'Undo' }).isEnabled(), 'saving forgot what can be undone');
    await page.keyboard.type(' if dry');
    await page.getByRole('button', { name: 'Add', exact: true }).last().click();
    await page.getByRole('menuitem', { name: 'Row below' }).click();
    await saved(page);
    const rows = new TextDecoder().decode(unpack(await get(page, path)).get('word/document.xml')).match(/<w:tr[ >]/g)?.length;
    must(rows === 5, `the table has ${rows} rows`);
    const text = await textIn(page, path);
    for (const part of ['Two of three is enough.', '**Bold words**', '# A new part', '160 sheets or more if dry', 'Okoume plywood 6 mm', 'Ines, for Tidewater']) must(text.includes(part), `${part} is not in ${text}`);
    const { gone, other } = compare(before, unpack(await get(page, path)));
    if (SHOW) writeFileSync(join(SHOW, 'agreement.docx'), await get(page, path));
    must(gone.length === 0 && other.join() === 'word/document.xml', `more changed than the text: ${[...gone, ...other].join(', ')}`);
    return [page];
  },
  'a list, a link, a picture, and all of it undone': async () => {
    const page = await as('dana');
    await put(page, 'list.docx', MADE.styles?.() ?? new Uint8Array());
    const frame = await go(page, 'list.docx');
    await after(page, frame, 'A notice in a style');
    await page.keyboard.press('Enter');
    await page.keyboard.type('First point');
    await page.getByRole('button', { name: 'List', exact: true }).click();
    await page.locator('[aria-pressed=true][aria-label=List]').waitFor();
    await page.keyboard.press('Shift+Home');
    await page.getByRole('button', { name: 'Add', exact: true }).last().click();
    await page.getByRole('menuitem', { name: 'Link', exact: true }).click();
    await page.getByRole('dialog').getByRole('textbox', { name: 'Address' }).fill('ferry.example/times');
    await page.getByRole('dialog').getByRole('button', { name: 'Add' }).click();
    await page.keyboard.press('End');
    await page.getByRole('button', { name: 'Add', exact: true }).last().click();
    const choosing = page.waitForEvent('filechooser');
    await page.getByRole('menuitem', { name: 'Picture' }).click();
    await (await choosing).setFiles({ name: 'pier.png', mimeType: 'image/png', buffer: Buffer.from(png(80, 40, [31, 111, 139])) });
    await frame.locator('img').first().waitFor();
    await saved(page);
    const parts = unpack(await get(page, '/legal/list.docx'));
    const text = await textIn(page, '/legal/list.docx');
    must(/- .*First point.*https:\/\/ferry\.example\/times/s.test(text), `the list or the link is not in ${text}`);
    must([...parts.keys()].some((one) => /^word\/media\/.+\.png$/.test(one)), 'the picture is not in it');
    const undo = page.getByRole('button', { name: 'Undo' });
    // It turns grey once there is nothing left, maybe right before a click.
    for (let i = 0, more = true; i < 40 && more; i += 1) more = await undo.click({ timeout: 1500 }).then(() => true, () => false);
    await saved(page);
    must(!(await textIn(page, '/legal/list.docx')).includes('First point'), 'undo left something');
    return [page];
  },
  'an earlier version is shown, and brought back': async () => {
    const page = await as('dana');
    await put(page, 'versions.docx', MADE.lists?.() ?? new Uint8Array());
    // Somebody else's version, so that there are two marks.
    const ines = await as('ines');
    const theirs = await go(ines, 'versions.docx');
    await after(ines, theirs, 'Clear the pier');
    await ines.keyboard.type(' today');
    await saved(ines);
    const frame = await go(page, 'versions.docx');
    await words(frame, 'Clear the pier today').waitFor();
    await page.getByRole('slider', { name: 'Version' }).focus();
    await page.keyboard.press('ArrowLeft');
    await words(frame, 'Clear the pier').waitFor();
    await words(frame, 'today').waitFor({ state: 'detached' });
    must((await page.getByRole('toolbar', { name: 'Formatting' }).count()) === 0, 'an earlier version can be changed');
    // Typed, and the history moved before it was saved.
    await page.keyboard.press('ArrowRight');
    await words(frame, 'Clear the pier today').waitFor();
    await after(page, frame, 'Paint the hall');
    await page.keyboard.type(' in white');
    await page.getByRole('slider', { name: 'Version' }).focus();
    await page.keyboard.press('Home');
    await words(frame, 'Clear the pier').waitFor();
    await words(frame, 'in white').waitFor({ state: 'detached' });
    await until(async () => (await textIn(page, '/legal/versions.docx')).includes('in white'), 'the last words are gone');
    await page.keyboard.press('End');
    await words(frame, 'Paint the hall in white').waitFor();
    await page.getByRole('slider', { name: 'Version' }).focus();
    await page.keyboard.press('Home');
    await words(frame, 'today').waitFor({ state: 'detached' });
    await page.getByRole('button', { name: /bring .*back/i }).click();
    await until(async () => !(await textIn(page, '/legal/versions.docx')).includes('today'), 'the earlier version did not come back');
    await page.getByRole('toolbar', { name: 'Formatting' }).waitFor();
    return [page, ines];
  },
  'two people: who comes second sees who is editing, and nobody loses anything': async () => {
    const [dana, ines] = await Promise.all([as('dana'), as('ines')]);
    await put(dana, 'two.docx', MADE.tables?.() ?? new Uint8Array());
    const [one, two] = await Promise.all([go(dana, 'two.docx'), go(ines, 'two.docx')]);
    await after(dana, one, 'After the table');
    await dana.keyboard.type(' by Dana');
    await ines.getByText('Dana is editing this.').waitFor();
    // What she saved comes to the other by itself.
    await words(two, 'After the table by Dana').waitFor();
    // Now both, without having seen the other's.
    await Promise.all([ines.context().setOffline(true), after(dana, one, 'Harbor plan')]);
    await after(ines, two, 'Harbor plan');
    await ines.keyboard.type(' as Ines sees it');
    await dana.keyboard.type(' as Dana sees it');
    await saved(dana);
    await ines.waitForTimeout(1500);
    // She goes on typing while it is sorted out.
    await Promise.all([ines.context().setOffline(false), ines.keyboard.type(' and she goes on for a while, without looking up', { delay: 20 })]);
    await until(async () => (await names(dana)).some((name) => /^two \(from Ines\).*\.docx$/.test(name)), 'there is no copy of what Ines wrote');
    const copy = (await names(dana)).find((name) => name.startsWith('two (from Ines)')) ?? '';
    must((await textIn(dana, '/legal/two.docx')).includes('as Dana sees it'), 'what Dana wrote is gone');
    must((await textIn(dana, `/legal/${copy}`)).includes('as Ines sees it'), 'what Ines wrote is gone');
    return [dana, ines];
  },
  'what saving would lose is said before the first change': async () => {
    const page = await as('dana');
    const signed = unpack(MADE.notes?.() ?? new Uint8Array());
    signed.set('_xmlsignatures/sig1.xml', new TextEncoder().encode('<Signature xmlns="http://www.w3.org/2000/09/xmldsig#"/>'));
    const bytes = pack(signed);
    await put(page, 'signed.docx', bytes);
    await go(page, 'signed.docx');
    await page.getByText(/^Changing this would lose .*its signature/).waitFor();
    must((await page.getByRole('toolbar', { name: 'Formatting' }).count()) === 0, 'it can be changed all the same');
    await page.getByRole('button', { name: 'Edit a copy' }).click();
    await page.getByRole('heading', { name: 'signed 2.docx', level: 1 }).waitFor();
    const same = await get(page, '/legal/signed.docx');
    must(same.length === bytes.length && same.every((byte, i) => byte === bytes[i]), 'the signed one was touched');
    // The copy can be changed right away, and is not signed any more.
    const frame = page.frameLocator('iframe[data-open]');
    await after(page, frame, 'Harbor plan');
    await page.keyboard.type(' and spring');
    await saved(page);
    must((await textIn(page, '/legal/signed 2.docx')).includes('winter and spring'), 'the copy was not changed');
    must(![...unpack(await get(page, '/legal/signed 2.docx')).keys()].some((name) => name.startsWith('_xmlsignatures/')), 'a signature is left that does not fit');
    return [page];
  },
  'a file that marks changes says that ours are not marked': async () => {
    const page = await as('dana');
    await put(page, 'tracked.docx', MADE.tracked?.() ?? new Uint8Array());
    const frame = await go(page, 'tracked.docx');
    await page.getByText('This file marks changes in Word.').waitFor();
    await after(page, frame, 'In between');
    await page.keyboard.type(' the tides');
    await saved(page);
    const xml = new TextDecoder().decode(unpack(await get(page, '/legal/tracked.docx')).get('word/document.xml'));
    must(xml.includes('In between the tides'), 'what was typed is not in it');
    must(['w:moveFrom ', 'w:moveTo ', 'w:delText', 'w:rPrChange', 'w:pPrChange'].every((one) => xml.includes(one)), 'a mark of somebody else is gone');
    return [page];
  },
  'leaving right after the last letter loses nothing': async () => {
    const page = await as('dana');
    await put(page, 'leaving.docx', MADE.comments?.() ?? new Uint8Array());
    const frame = await go(page, 'leaving.docx');
    await after(page, frame, 'Harbor plan');
    await page.keyboard.type(' to the last letter');
    // Safari cannot move a frame aside, so there it takes this much of a rest.
    if (process.env.BROWSER === 'webkit') await page.waitForTimeout(400);
    await page.getByRole('link', { name: 'legal' }).first().click();
    await page.locator('[role=row]').first().waitFor();
    await until(async () => (await textIn(page, '/legal/leaving.docx')).includes('to the last letter'), 'the last words are gone');
    must((await page.locator('.wd-aside').count()) === 0, 'the frame stayed');
    return [page];
  },
  'a phone shows the text, and so does whatever cannot be opened': async () => {
    const page = await as('dana', { width: 390, height: 844 });
    await put(page, 'broken.docx', new TextEncoder().encode('this is no Word file at all'));
    await page.goto(`${origin}/at/legal/${encodeURIComponent(AGREEMENT)}`);
    await page.getByText('Spruce with knots goes back.').first().waitFor();
    must((await page.locator('iframe').count()) === 0, 'a phone loads the pages');
    // A tablet has room for them, and they fit into it.
    await page.setViewportSize({ width: 820, height: 1100 });
    await page.locator('iframe[data-open]').waitFor();
    const frame = page.frameLocator('iframe[data-open]');
    await words(frame, 'Lee decides what a knot is.').waitFor();
    must(await frame.locator('main').evaluate((it) => it.scrollWidth <= it.clientWidth + 1), 'the page is wider than the window');
    if (SHOW) await page.screenshot({ path: join(SHOW, 'tablet.png') });
    await put(page, 'smaller.docx', MADE.notes?.() ?? new Uint8Array());
    await after(page, await go(page, 'smaller.docx'), 'Harbor plan');
    await page.keyboard.type(' in a small window');
    if (process.env.BROWSER === 'webkit') await page.waitForTimeout(400);
    await page.setViewportSize({ width: 390, height: 844 });
    await until(async () => (await textIn(page, '/legal/smaller.docx')).includes('in a small window'), 'making the window smaller lost the last words');
    await page.setViewportSize({ width: 1400, height: 950 });
    await page.goto(`${origin}/at/legal/broken.docx`);
    await page.getByText('this is no Word file at all').waitFor();
    return [page];
  },
};

const only = process.argv.slice(2);
const left = Object.entries(checks).filter(([name]) => only.length === 0 || only.some((one) => name.includes(one)));
const AT_ONCE = 3;
await Promise.all(Array.from({ length: AT_ONCE }, async () => {
  for (let next = left.shift(); next; next = left.shift()) {
    const [name, does] = next;
    const began = Date.now();
    const had = browser.contexts().length;
    try {
      const pages = await does();
      if (SHOW) await Promise.all(pages.map((page, i) => page.screenshot({ path: join(SHOW, `${name.slice(0, 40)} ${i + 1}.png`) })));
      await Promise.all(pages.map((page) => page.context().close()));
      console.log(` ok  ${name} (${Date.now() - began} ms)`);
    } catch (e) {
      wrong.push(`${name}: ${String(e).slice(0, 700)}`);
      console.log(` NO  ${name} (${Date.now() - began} ms, ${had})`);
      if (SHOW) await Promise.all(browser.contexts().flatMap((one) => one.pages()).map((page, i) => page.screenshot({ path: join(SHOW, `NO ${name.slice(0, 40)} ${i + 1}.png`) }).catch(() => {})));
    }
  }
}));
for (const one of wrong) console.log(`\n${one}`);
await browser.close();
const ended = once(nbk, 'exit');
nbk.kill();
await ended;
rmSync(folder, { recursive: true, force: true });
process.exit(wrong.length > 0 ? 1 : 0);
