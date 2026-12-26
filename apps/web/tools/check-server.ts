// Uses the app on a real server, from the first link on. It needs the program:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:server
// NBK is another path to it, and SHOW keeps pictures of every step there.

import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { crc32 } from 'node:zlib';
import { chromium, type Page } from 'playwright';
import { comeIn, shows } from './come-in.ts';
import { settingsTogether } from './server-settings.ts';

const NBK = process.env.NBK ?? fileURLToPath(new URL('../../../target/debug/nbk', import.meta.url));
const WEB = fileURLToPath(new URL('../dist', import.meta.url));
const { SHOW } = process.env;
const folder = mkdtempSync(join(tmpdir(), 'nbk-web-'));
const nbk = spawn(NBK, ['serve', '--listen', '127.0.0.1:0', '--folder', folder, '--person', 'Sam', '--web', WEB], { stdio: ['ignore', 'pipe', 'inherit'] });
let link = '';
for await (const line of createInterface(nbk.stdout)) {
  link = /http:\S+\/invite\/\S+/.exec(line)?.[0] ?? '';
  if (link) break;
}
if (!link) throw new Error('nbk ended before it gave a link');

/** A zip with one file in it, not packed. */
function zipOf(name: string, bytes: Buffer): Buffer {
  const head = Buffer.alloc(26);
  head.writeUInt16LE(20, 0);
  head.writeUInt32LE(crc32(bytes), 10);
  head.writeUInt32LE(bytes.length, 14);
  head.writeUInt32LE(bytes.length, 18);
  head.writeUInt16LE(Buffer.byteLength(name), 22);
  const file = Buffer.concat([Buffer.from('PK\x03\x04'), head, Buffer.from(name), bytes]);
  const list = Buffer.concat([Buffer.from('PK\x01\x02\x14\0'), head, Buffer.alloc(14), Buffer.from(name)]);
  const end = Buffer.alloc(22);
  end.write('PK\x05\x06', 0, 'latin1');
  end.writeUInt16LE(1, 8);
  end.writeUInt16LE(1, 10);
  end.writeUInt32LE(list.length, 12);
  end.writeUInt32LE(file.length, 16);
  return Buffer.concat([file, list, end]);
}

const browser = await chromium.launch();
const wrong: string[] = [];
/** What Sam's authenticator app knows, and the codes that Sam keeps. */
let secret = '';
let codes: string[] = [];
const row = (name: string) => `[role=row]:has(b:text-is("${name}"))`;
/** Waits until the server has a new row and the page draws it from there. It is drawn
 * once before that, and a double click of which each half hits another one opens
 * nothing. */
async function arrives(page: Page, path: string, name: string): Promise<void> {
  await page.waitForFunction(async (ref) => (await fetch(`/v1/get?ref=${encodeURIComponent(ref)}`)).ok, path);
  for (;;) {
    const drawn = await page.locator(row(name)).elementHandle();
    await page.waitForTimeout(300);
    if (await drawn?.evaluate((one) => one.isConnected)) return;
  }
}
const heading = (page: Page, name: string) => page.getByRole('heading', { name, level: 1, exact: true }).waitFor();
let steps = 0;
let at = 'starting';

async function open(address: string): Promise<Page> {
  const page = await (await browser.newContext({ viewport: { width: 1280, height: 800 } })).newPage();
  // It really writes to the disk. A crowded one takes seconds to rename a file.
  page.setDefaultTimeout(Number(process.env.PATIENCE ?? 180_000));
  page.on('console', (m) => m.type() === 'error' && !/40[1349]|422|net::ERR_/.test(m.text()) && wrong.push(`${at}: ${m.text()}`));
  page.on('pageerror', (e) => wrong.push(`${at}: ${e.message}`));
  await page.goto(address);
  return page;
}
async function step(name: string, page: Page, does: () => Promise<unknown>): Promise<void> {
  at = name;
  const start = Date.now();
  try {
    await does();
  } finally {
    steps += 1;
    if (SHOW) await page.screenshot({ path: join(SHOW, `${String(steps).padStart(2, '0')} ${name}.png`) }).catch(() => {});
  }
  console.log(` ok  ${name} (${Date.now() - start} ms)`);
}

try {
  const sam = await open(link);
  const { origin } = new URL(link);
  await step('the first link lets somebody in', sam, async () => {
    await sam.getByRole('heading', { name: 'Make your organization' }).waitFor();
    await sam.getByRole('textbox', { name: 'What is it called?' }).fill('Tidewater');
    await sam.getByRole('textbox', { name: 'What are you called?' }).fill('Sam');
    await sam.getByRole('button', { name: 'Continue' }).click();
    ({ secret, codes } = await comeIn(sam, 'Sam'));
    await sam.getByRole('treegrid').or(sam.getByText(/^Nothing in/)).first().waitFor();
  });
  await step('a folder is made and named', sam, async () => {
    await sam.getByRole('button', { name: 'Add', exact: true }).click();
    await sam.getByRole('menuitem', { name: 'Folder', exact: true }).click();
    await sam.getByRole('textbox', { name: 'Name' }).fill('projects');
    await sam.keyboard.press('Enter');
    await arrives(sam, '/projects', 'projects');
    await sam.locator(row('projects')).dblclick();
    await heading(sam, 'projects');
  });
  await step('files are dropped into it', sam, async () => {
    const data = await sam.evaluateHandle(() => {
      const all = new DataTransfer();
      all.items.add(new File(['# Launch\n\nWe open in January.\n\nAsk Lee.\n'], 'launch.md'));
      all.items.add(new File([new Uint8Array(5 << 20)], 'five megabytes.bin'));
      return all;
    });
    // Once a row is there it stays, from being sent until it has arrived.
    await sam.evaluate(() => {
      const seen = new Set<string>();
      const gone = new Set<string>();
      Object.assign(window, { gone });
      new MutationObserver(() => {
        const now = new Set([...document.querySelectorAll('[role=row] b')].map((one) => one.textContent));
        for (const one of seen) if (!now.has(one)) gone.add(one);
        for (const one of now) seen.add(one);
      }).observe(document.body, { childList: true, subtree: true });
    });
    await sam.dispatchEvent('.nb-screen', 'dragenter', { dataTransfer: data });
    await sam.dispatchEvent('.nb-screen', 'drop', { dataTransfer: data });
    await sam.locator(row('launch.md')).waitFor();
    await sam.locator(row('five megabytes.bin')).waitFor();
    await sam.waitForFunction(() => !document.body.innerText.includes('Sending,'));
    await sam.waitForTimeout(500);
    const gone = await sam.evaluate(() => [...(window as unknown as { gone: Set<string> }).gone]);
    if (gone.length > 0) throw new Error(`gone for a moment: ${gone.join(', ')}`);
  });
  await step('text is typed and saved', sam, async () => {
    await sam.locator(row('launch.md')).dblclick();
    await sam.locator('.nb-canvas .cm-line', { hasText: 'We open in January.' }).click();
    await sam.keyboard.press('End');
    await sam.keyboard.type(' On the 14th.');
    await sam.waitForTimeout(1500);
    await sam.getByText('Saving', { exact: true }).waitFor({ state: 'detached' });
    const text = await sam.evaluate(async () => (await fetch('/v1/read?ref=/projects/launch.md')).text());
    if (text !== '# Launch\n\nWe open in January. On the 14th.\n\nAsk Lee.\n') throw new Error(`it says ${JSON.stringify(text)}`);
  });
  await step('the versions are there', sam, async () => { await sam.getByText(/^\d+ versions$/).waitFor(); });
  await step('an old version comes back, and undo takes it out', sam, async () => {
    const says = (what: string) => sam.waitForFunction(async (want) => (await (await fetch('/v1/read?ref=/projects/launch.md')).text()).includes('On the 14th.') === (want === 'new'), what);
    await sam.getByRole('slider', { name: 'Version' }).focus();
    await sam.keyboard.press('ArrowLeft');
    await sam.getByRole('button', { name: 'Bring this back' }).click();
    await says('old');
    await sam.getByRole('button', { name: 'Undo', exact: true }).last().click();
    await says('new');
  });
  // Unsupported until the tree has them.
  const talks = await sam.evaluate(async () => (await fetch('/v1/comments?ref=/projects/launch.md')).status !== 422);
  if (!talks) console.log(' --  comments are not there yet');
  else await step('a comment is written', sam, async () => {
    await sam.locator('.nb-compose [contenteditable=true]').click();
    await sam.keyboard.type('Is the 14th a Thursday?');
    await sam.keyboard.press('Enter');
    await sam.locator('.nb-talk', { hasText: 'Is the 14th a Thursday?' }).waitFor();
  });
  let invitation = '';
  await step('somebody is invited', sam, async () => {
    const me = await sam.evaluate(async () => (await (await fetch('/v1/me')).json()) as { users: string });
    await sam.goto(`${origin}/node/${me.users.slice(5)}`);
    await sam.getByRole('button', { name: 'Add', exact: true }).click();
    await sam.getByRole('menuitem', { name: 'Avatar' }).click();
    await sam.getByRole('dialog').getByRole('textbox', { name: 'Name' }).fill('Lee');
    await sam.getByRole('dialog').getByRole('button', { name: 'Make it' }).click();
    await sam.getByRole('dialog').getByRole('button', { name: 'Make a link' }).click();
    invitation = await sam.getByRole('dialog').getByText(/\/invite\//).innerText();
    await sam.getByRole('dialog').getByRole('button', { name: 'Done' }).click();
    await heading(sam, 'lee');
  });
  const lee = await open(invitation.replace(/\s/g, ''));
  // The browser plays a device that knows Lee's finger.
  const device = await lee.context().newCDPSession(lee);
  await device.send('WebAuthn.enable');
  await device.send('WebAuthn.addVirtualAuthenticator', { options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true } });
  await step('they come in with a passkey, and see nothing that is not theirs', lee, async () => {
    await lee.getByRole('heading', { name: 'Welcome, Lee' }).waitFor();
    await lee.getByRole('button', { name: 'Make a passkey' }).click();
    await lee.getByRole('button', { name: 'I have them' }).click();
    await heading(lee, 'Shared with me');
    await lee.getByText('Nothing yet', { exact: true }).waitFor();
    await lee.locator('.nb-side').getByRole('link', { name: 'Lee' }).click();
    await lee.getByText('Open folder', { exact: true }).click();
    await heading(lee, 'lee');
    await lee.getByText('Nothing in lee yet').waitFor();
    if (await lee.getByText('Organization').count()) throw new Error('their folder is taken for the top');
    if (await lee.getByRole('link', { name: 'Home' }).count()) throw new Error('there is a way to a top they cannot open');
    const got = await lee.evaluate(async () => (await fetch('/v1/read?ref=/projects/launch.md')).status);
    if (got === 200) throw new Error('Lee can read what was never shared');
  });
  await step('a log opens at its end, stored and packed, follows it, and is searched', sam, async () => {
    const refs = await sam.evaluate(async () => {
      const lines = Array.from({ length: 300_000 }, (_, i) => `2026-12-25 14:03:01 INFO tide ${i}\n`).join('');
      const packed = await new Response(new Blob([lines]).stream().pipeThrough(new CompressionStream('gzip'))).blob();
      const make = async (name: string, body: BodyInit) => ((await (await fetch(`/v1/create?in=/&name=${name}`, { method: 'POST', body })).json()) as { entry: { ref: string } }).entry.ref;
      return [await make('tide.log', lines), await make('packed.log.gz', packed)];
    });
    const seen = (words: string) => sam.locator('.log-row', { hasText: words }).last().waitFor();
    for (const name of ['tide.log', 'packed.log.gz']) {
      await sam.goto(`${origin}/at/${name}`);
      await seen('tide 299999');
      await sam.getByRole('searchbox', { name: 'Find in this log' }).fill('TIDE 12345');
      await sam.getByText('11 of 11 lines').waitFor();
      await seen('tide 123459');
    }
    await sam.goto(`${origin}/at/tide.log`);
    await seen('tide 299999');
    await sam.evaluate(async () => {
      const before = await (await fetch('/v1/read?ref=/tide.log')).blob();
      await fetch('/v1/write?ref=/tide.log', { method: 'POST', body: new Blob([before, 'something new\n']) });
    });
    await seen('something new');
    // Somebody who cannot open them hears no more about what is in them than about
    // the files, also now that the server knows its way through the packed one.
    const said = await lee.evaluate(async (all) => {
      const ask = async (ref: string) => {
        const got = await fetch(`/v1/read?ref=${encodeURIComponent(ref)}`);
        return `${got.status} ${await got.text()}`;
      };
      const out: string[] = [];
      for (const ref of all) for (const part of ['', '/log.json', '/log/find/0/9000000/tide', '/log/lines/0/9000000/tide', '/inside/packed.log']) out.push(await ask(`${ref}${part}`));
      return out;
    }, refs);
    if (new Set(said).size !== 1 || !said[0]?.startsWith('403')) throw new Error(`Lee hears ${said.join('\n')}`);
  });
  await step('an archive opens like a folder, and a part of what is in it can be read', sam, async () => {
    const inner = Buffer.from(Array.from({ length: 300_000 }, (_, i) => i % 251));
    const zip = zipOf('films/a.mp4', inner).toString('base64');
    const got = await sam.evaluate(async (packed) => {
      const body = Uint8Array.from(atob(packed), (letter) => letter.charCodeAt(0));
      await fetch('/v1/create?in=/&name=films.zip', { method: 'POST', body });
      const part = await fetch('/v1/read?ref=/films.zip/inside/films/a.mp4', { headers: { range: 'bytes=200000-200003' } });
      return [part.status, part.headers.get('content-range'), [...new Uint8Array(await part.arrayBuffer())].join()];
    }, zip);
    const wanted = [206, 'bytes 200000-200003/300000', [0, 1, 2, 3].map((i) => (200_000 + i) % 251).join()];
    if (JSON.stringify(got) !== JSON.stringify(wanted)) throw new Error(`it says ${JSON.stringify(got)}`);
    await sam.goto(`${origin}/at/films.zip`);
    await sam.locator(row('films')).dblclick();
    await sam.locator(row('a.mp4')).waitFor();
    await sam.goBack();
    await sam.locator(row('films')).waitFor();
  });
  await step('a phone that is signed in lets the device beside it in', lee, async () => {
    const computer = await open(origin);
    await computer.getByRole('button', { name: 'Use a phone that is signed in' }).click();
    const code = await computer.locator('.nb-scan figcaption').innerText();
    // What the camera of a phone would open.
    await lee.goto(`${origin}/let-in?code=${code}`);
    await lee.getByRole('button', { name: 'Sign it in' }).click();
    await lee.getByRole('heading', { name: 'Done' }).waitFor();
    await computer.locator('.nb-side').getByRole('link', { name: 'Lee' }).waitFor();
    await computer.context().close();
    // Once.
    await lee.goto(`${origin}/let-in?code=${code}`);
    await lee.getByText('this code was used, or is too old').waitFor();
  });
  await step('a photo of an iPhone is shown, though this browser cannot draw it', sam, async () => {
    const photo = readFileSync(new URL('../../../crates/nbk-formats/tests/two.heic', import.meta.url)).toString('base64');
    const ref = await sam.evaluate(async (bytes) => {
      const body = Uint8Array.from(atob(bytes), (letter) => letter.charCodeAt(0));
      return ((await (await fetch('/v1/create?in=/&name=jetty.heic', { method: 'POST', body })).json()) as { entry: { ref: string } }).entry.ref;
    }, photo);
    await sam.goto(`${origin}/at`);
    // The small one in the list, and then the large one.
    await sam.waitForFunction(() => [...document.querySelectorAll<HTMLImageElement>('[role=row] img')].some((one) => one.src.includes('small.jpg') && one.naturalWidth === 192));
    await sam.locator(row('jetty.heic')).dblclick();
    await sam.waitForFunction(() => document.querySelector<HTMLImageElement>('.nb-picture-frame img')?.naturalWidth === 192);
    await sam.getByText('This browser cannot draw it').waitFor();
    const said = await lee.evaluate(async (of) => {
      const out: string[] = [];
      for (const part of ['', '/small.jpg', '/preview.jpg', '/plays.json', '/about.json']) {
        const got = await fetch(`/v1/read?ref=${encodeURIComponent(`${of}${part}`)}`);
        out.push(`${got.status} ${await got.text()}`);
      }
      return out;
    }, ref);
    if (new Set(said).size !== 1 || !said[0]?.startsWith('403')) throw new Error(`Lee hears ${said.join('\n')}`);
  });
  await step('a folder is shared with them, and they are told', sam, async () => {
    await sam.goto(`${origin}/at/projects?share=${await sam.evaluate(async () => ((await (await fetch('/v1/get?ref=/projects')).json()) as { ref: string }).ref)}`);
    await sam.getByRole('searchbox', { name: 'Add or find someone' }).fill('le');
    await sam.getByRole('dialog').getByRole('button', { name: /Lee/ }).click();
    await sam.getByRole('dialog').getByRole('radio', { name: /Write/ }).click();
    await sam.getByRole('dialog').getByRole('button', { name: 'Share', exact: true }).click();
    await lee.goto(`${origin}/shared`);
    await lee.getByRole('main').getByRole('link', { name: /projects/ }).click();
    await lee.locator(row('launch.md')).dblclick();
    await lee.locator('.nb-canvas .cm-line', { hasText: 'On the 14th.' }).waitFor();
  });
  // Colors. Lee cannot open the top, and starts with those of the organization.
  const ground = (page: Page) => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  const differs = (page: Page, from: string) => page.waitForFunction((was) => getComputedStyle(document.body).backgroundColor !== was, from);
  const choose = (page: Page, op: string, values: object) => page.evaluate(async ([what, sent]) => { const got = await fetch(`/v1/${what}`, { method: 'POST', body: JSON.stringify({ values: sent }) }); if (!got.ok) throw new Error(await got.text()); }, [op, values] as const);
  const BLUE = { hue: 250, saturation: 100 };
  const PLAIN = 'rgb(251, 251, 250)';
  /** Keeps every color that its next pages have, from the first frame on. */
  const watch = (page: Page) => page.addInitScript(() => {
    const seen = new Set<string>();
    const look = () => {
      const [behind, body] = [document.documentElement, document.body].map((one) => one && getComputedStyle(one).backgroundColor);
      if (behind) seen.add(!body || body === 'rgba(0, 0, 0, 0)' ? behind : body);
      requestAnimationFrame(look);
    };
    look();
    Object.assign(window, { seen });
  });
  const onlySaw = async (page: Page, wanted: string) => {
    const seen = await page.evaluate(() => [...(window as unknown as { seen: Set<string> }).seen]);
    if (seen.length !== 1 || seen[0] !== wanted) throw new Error(`it was ${seen.join(', ')}, and not only ${wanted}`);
  };
  await step('the colors an Admin chose arrive at everybody', sam, async () => {
    const [plain, theirs] = [await ground(sam), await ground(lee)];
    await sam.goto(`${origin}/settings`);
    await sam.getByRole('slider', { name: 'Background, saturation' }).focus();
    await sam.keyboard.press('End');
    await differs(lee, theirs);
    await differs(sam, plain);
    if ((await ground(lee)) !== (await ground(sam))) throw new Error('the two do not have the same');
  });
  await step('a color of their own opens with the page, and never another one first', lee, async () => {
    const blue = await ground(lee);
    await choose(lee, 'set_choices', { 'colors/surface': { hue: 25, saturation: 100 } });
    await differs(lee, blue);
    const red = await ground(lee);
    if ((await ground(sam)) !== blue) throw new Error('it is not theirs alone');
    await watch(lee);
    await lee.reload();
    await lee.locator('.nb-side').waitFor();
    await lee.waitForTimeout(1500);
    await onlySaw(lee, red);
    await choose(lee, 'set_choices', { 'colors/surface': null });
    await lee.waitForFunction((was) => getComputedStyle(document.body).backgroundColor === was, blue);
  });
  const there = await open(origin);
  await step('whoever was cut off while the page was closed leaves no colors behind', there, async () => {
    await there.getByRole('button', { name: 'Use a code I kept' }).click();
    await there.getByRole('textbox', { name: 'Code' }).fill(codes[1] ?? '');
    await there.keyboard.press('Enter');
    await there.locator('.nb-side').waitFor();
    await watch(there);
    await there.reload();
    await there.locator('.nb-side').waitFor();
    // Those of the organization, which are not the plain ones by now.
    await onlySaw(there, await ground(sam));
    // The one that was made last is this one.
    const id = await there.evaluate(async () => ((await (await fetch('/v1/connections')).json()) as { id: string; made: number }[]).sort((a, b) => b.made - a.made)[0]?.id);
    await there.goto('about:blank');
    await sam.evaluate(async (which) => { const got = await fetch('/v1/set_connection', { method: 'POST', body: JSON.stringify({ id: which, on: false }) }); if (!got.ok) throw new Error(await got.text()); }, id);
    await there.goto(origin);
    await there.getByRole('heading', { name: 'Sign in' }).waitFor();
    await onlySaw(there, PLAIN);
    await there.context().close();
  });
  await step('the default is taken back with undo', sam, async () => {
    const blue = await ground(sam);
    await choose(sam, 'set_defaults', { 'colors/surface': { hue: BLUE.hue + 90, saturation: 100 } });
    await differs(sam, blue);
    const last = await sam.evaluate(async () => ((await (await fetch('/v1/history?ref=/')).json()) as { items: { change: number }[] }).items[0]?.change);
    await sam.evaluate(async (change) => { await fetch('/v1/undo', { method: 'POST', body: JSON.stringify({ changes: [change] }) }); }, last);
    for (const page of [sam, lee]) await page.waitForFunction((was) => getComputedStyle(document.body).backgroundColor === was, blue);
    await choose(sam, 'set_defaults', { 'colors/surface': null });
    await differs(lee, blue);
    await sam.goBack();
  });
  await step('what one types arrives at the other', lee, async () => {
    await lee.locator('.nb-canvas .cm-line', { hasText: 'Ask Lee.' }).click();
    await lee.keyboard.press('End');
    await lee.keyboard.type(' That is me.');
    await sam.goto(`${origin}/at/projects/launch.md`);
    await sam.locator('.nb-canvas .cm-line', { hasText: 'That is me.' }).waitFor();
  });
  await step('two people write in one page at the same moment', sam, async () => {
    const line = (page: Page, text: string) => page.locator('.nb-canvas .cm-line', { hasText: text });
    // Each sees where the other one is.
    await line(lee, 'Ask Lee.').click();
    await sam.locator('.ed-guest').first().waitFor();
    await line(sam, 'We open in January.').click();
    await Promise.all([sam.keyboard.press('End'), lee.keyboard.press('End')]);
    await Promise.all([sam.keyboard.type(' Sam writes this here.', { delay: 25 }), lee.keyboard.type(' And Lee writes that there.', { delay: 25 })]);
    for (const page of [sam, lee]) {
      await line(page, 'On the 14th. Sam writes this here.').waitFor();
      await line(page, 'That is me. And Lee writes that there.').waitFor();
    }
    const text = await sam.evaluate(async () => (await fetch('/v1/read?ref=/projects/launch.md')).text());
    if (text !== '# Launch\n\nWe open in January. On the 14th. Sam writes this here.\n\nAsk Lee. That is me. And Lee writes that there.\n') throw new Error(`it says ${JSON.stringify(text)}`);
    // Undo takes back what one wrote, and nothing of the other.
    await sam.keyboard.press('ControlOrMeta+z');
    await line(lee, 'Sam writes this here.').waitFor({ state: 'detached' });
    await line(lee, 'And Lee writes that there.').waitFor();
  });
  await step('they hear that it was shared, and that they are mentioned', lee, async () => {
    await sam.locator('.nb-compose [contenteditable=true]').click();
    await sam.keyboard.type('Can you open that day, @le');
    await sam.getByRole('option', { name: /Lee/ }).waitFor();
    await sam.keyboard.press('Enter');
    await sam.keyboard.press('Enter');
    await sam.locator('.nb-talk', { hasText: 'Can you open that day' }).waitFor();
    await lee.locator('.nb-side').getByRole('link', { name: /Notices/ }).click();
    const heard = lee.getByRole('list', { name: 'Notices' }).or(lee.getByLabel('Notices')).last();
    await heard.getByText(/shared/).waitFor();
    await heard.getByText(/Can you open that day/).waitFor();
  });
  await settingsTogether({ sam, lee, origin, step });
  await step('the passkey lets them in again', lee, async () => {
    await lee.locator('.nb-side').getByRole('link', { name: 'Lee' }).click();
    await lee.getByRole('button', { name: 'Sign out', exact: true }).click();
    await lee.getByRole('heading', { name: 'Sign in' }).waitFor();
    await lee.getByRole('button', { name: 'Use a passkey' }).click();
    await lee.locator('.nb-shell').waitFor();
  });
  const mine = async (page: Page) => page.locator('.nb-side').getByRole('link', { name: /(Lee|Helper)$/ }).click();
  const into = (page: Page) => page.getByRole('list', { name: 'Ways in' });
  const change = async (page: Page, way: string, what: string) => {
    await page.getByRole('button', { name: `More for ${way}` }).click();
    await page.getByRole('menuitem', { name: what }).click();
  };
  await step('an AI comes in as an avatar made for it, goes to another one, and is taken off', lee, async () => {
    const back = 'http://127.0.0.1:9/back';
    const post = async (path: string, body: string, headers: Record<string, string>) => {
      const got = await fetch(`${origin}${path}`, { method: 'POST', headers, body });
      return { status: got.status, body: (await got.json()) as Record<string, unknown> };
    };
    const { body: program } = await post('/auth/register', JSON.stringify({ client_name: 'Claude', redirect_uris: [back] }), { 'content-type': 'application/json' });
    const verifier = 'only the program knows this, and nobody who listens does';
    const challenge = createHash('sha256').update(verifier).digest('base64url');
    let answer = '';
    await lee.route(`${back}**`, (route) => { answer = route.request().url(); return route.fulfill({ body: 'The program has it.' }); });
    await lee.goto(`${origin}/auth/authorize?${new URLSearchParams({ response_type: 'code', client_id: String(program.client_id), redirect_uri: back, code_challenge: challenge, code_challenge_method: 'S256' })}`);
    await lee.getByRole('heading', { name: 'Let Claude in?' }).waitFor();
    await lee.getByRole('button', { name: 'Make a new avatar for it' }).click();
    await lee.getByRole('dialog').getByRole('textbox', { name: 'Name' }).fill('Helper');
    await lee.getByRole('dialog').getByRole('button', { name: 'Make it' }).click();
    await lee.getByRole('radio', { name: /Helper/, checked: true }).waitFor();
    await lee.getByRole('button', { name: 'Let it in' }).click();
    await lee.getByText('The program has it.').waitFor();
    const code = new URL(answer).searchParams.get('code') ?? '';
    const { body: got } = await post('/auth/token', new URLSearchParams({ grant_type: 'authorization_code', code, client_id: String(program.client_id), redirect_uri: back, code_verifier: verifier }).toString(), { 'content-type': 'application/x-www-form-urlencoded' });
    const who = async () => {
      const ask = { jsonrpc: '2.0', id: 1, method: 'initialize', params: {} };
      const { status, body } = await post('/mcp', JSON.stringify(ask), { 'content-type': 'application/json', authorization: `Bearer ${String(got.access_token)}` });
      return status === 200 ? (/You (?:are|work as) (\w+)/.exec(JSON.stringify(body))?.[1] ?? 'nobody') : `${status}`;
    };
    const says = async (want: string) => { const is = await who(); if (is !== want) throw new Error(`the AI is ${is}, and not ${want}`); };
    await says('Helper');
    await lee.goto(origin);
    const id = await lee.evaluate(async () => ((await (await fetch('/v1/avatars')).json()) as { items: { id: string; name: string }[] }).items.find((one) => one.name === 'Helper')?.id);
    await lee.goto(`${origin}/node/${id}`);
    await into(lee).getByText(/^Claude/).waitFor();
    await change(lee, 'An AI, over MCP', 'Move to another avatar');
    await lee.getByRole('dialog').getByRole('button', { name: 'Which avatar gets it' }).click();
    await lee.getByRole('option', { name: /Lee/ }).click();
    await lee.getByRole('dialog').getByRole('button', { name: 'Move it' }).click();
    await into(lee).getByText('Nothing is connected').waitFor();
    await says('Lee');
    await mine(lee);
    await change(lee, 'An AI, over MCP', 'Take off');
    await lee.getByRole('dialog').getByRole('button', { name: 'Take it off' }).click();
    await into(lee).getByText('Nothing is connected').waitFor();
    await says('401');
  });
  await step('a person goes to another avatar with their passkey, and comes back', lee, async () => {
    for (const [from, to] of [['Lee', 'Helper'], ['Helper', 'Lee']] as const) {
      await mine(lee);
      await change(lee, 'A person', 'Move to another avatar');
      await lee.getByRole('dialog').getByRole('button', { name: 'Which avatar gets it' }).click();
      await lee.getByRole('option', { name: new RegExp(to) }).click();
      await lee.getByRole('dialog').getByRole('button', { name: 'Move it' }).click();
      await lee.getByRole('heading', { name: 'Sign in' }).waitFor();
      await lee.getByRole('button', { name: 'Use a passkey' }).click();
      await lee.locator('.nb-side').getByRole('link', { name: new RegExp(`${to}$`) }).waitFor();
      if (await lee.locator('.nb-side').getByRole('link', { name: new RegExp(`${from}$`) }).count()) throw new Error(`they are still ${from}`);
    }
  });
  await step('somebody is removed, and comes back', sam, async () => {
    // Not from their folder, because that one is closed to Sam.
    const id = await sam.evaluate(async () => ((await (await fetch('/v1/avatars')).json()) as { items: { id: string; name: string }[] }).items.find((one) => one.name === 'Lee')?.id);
    await sam.goto(`${origin}/node/${id}`);
    await sam.getByRole('button', { name: 'Remove Lee' }).click();
    const dialog = sam.getByRole('dialog', { name: 'Remove Lee' });
    await dialog.getByRole('button', { name: 'Who gets their things' }).click();
    await sam.getByRole('option', { name: /Sam/ }).click();
    await dialog.getByText('Lee loses', { exact: true }).waitFor();
    await dialog.getByRole('button', { name: 'Remove Lee' }).click();
    await heading(sam, 'avatars');
    await sam.locator(row('sam')).waitFor();
    await sam.locator(row('lee')).waitFor({ state: 'detached' });
    await lee.getByRole('heading', { name: 'Sign in' }).waitFor();
    await sam.getByRole('button', { name: 'Undo' }).click();
    await sam.locator(row('lee')).waitFor();
    await lee.getByRole('button', { name: 'Use a passkey' }).click();
    await lee.locator('.nb-shell').waitFor();
  });
  await step('somebody without an account opens a link, until it is ended', sam, async () => {
    await sam.evaluate(async () => {
      const make = (input: object) => fetch('/v1/create', { method: 'POST', body: JSON.stringify(input) });
      await make({ in: '/projects', name: 'deep', kind: 'folder' });
      await make({ in: '/projects/deep', name: 'code.ts', text: 'export const boats = 3;\n' });
      await make({ in: '/projects', name: 'payroll', kind: 'folder' });
      await fetch('/v1/limit', { method: 'POST', body: JSON.stringify({ ref: '/projects/payroll', on: true }) });
    });
    const ref = await sam.evaluate(async () => ((await (await fetch('/v1/get?ref=/projects')).json()) as { ref: string }).ref);
    await sam.goto(`${origin}/at/projects?share=${ref}`);
    const dialog = sam.getByRole('dialog');
    await dialog.getByRole('button', { name: 'Make a link' }).click();
    await dialog.getByRole('textbox', { name: 'What it is for' }).fill('Press');
    await dialog.getByRole('button', { name: 'Make the link' }).click();
    const address = (await dialog.getByText(/\/open\/link_/).innerText()).replace(/\s/g, '');
    const anybody = await open(address);
    await heading(anybody, 'projects');
    await anybody.locator(row('launch.md')).dblclick();
    await anybody.locator('.nb-canvas .cm-line', { hasText: 'On the 14th.' }).waitFor();
    await anybody.goBack();
    await anybody.locator(row('deep')).dblclick();
    await anybody.locator(row('code.ts')).dblclick();
    await anybody.locator('.nb-canvas .cm-line', { hasText: 'boats' }).waitFor();
    const seen = [await anybody.locator('body').innerText()];
    await anybody.goto(address);
    await anybody.locator(row('launch.md')).waitFor();
    seen.push(await anybody.locator('body').innerText());
    const told = seen.join('\n').match(/Sam|Lee|payroll|made it|users|avatars/);
    if (told) throw new Error(`a stranger reads ${told[0]}`);
    await anybody.goto(`${address}/at/payroll`);
    await anybody.getByText('payroll is not here').waitFor();
    // Lee has an account and colors. The link shows what everybody sees who has it.
    await choose(lee, 'set_choices', { 'colors/surface': { hue: 25, saturation: 100 } });
    await differs(lee, PLAIN);
    const theirs = await ground(lee);
    await lee.goto(address);
    await lee.locator(row('launch.md')).waitFor();
    await onlySaw(lee, PLAIN);
    await lee.goto(origin);
    await lee.locator('.nb-shell').waitFor();
    await onlySaw(lee, theirs);
    await choose(lee, 'set_choices', { 'colors/surface': null });
    await differs(lee, theirs);
    await dialog.getByRole('button', { name: 'Done' }).click();
    await dialog.getByText('Press', { exact: true }).waitFor();
    await dialog.getByRole('button', { name: /^More/ }).last().click();
    await sam.getByRole('menuitem', { name: 'End it' }).click();
    await dialog.getByText('Press', { exact: true }).waitFor({ state: 'detached' });
    await anybody.goto(address);
    await anybody.getByText('This link does not work any more').waitFor();
  });
  await step('somebody without an account fills in a form, and goes on with it', sam, async () => {
    const key = await sam.evaluate(async () => {
      const post = async (op: string, input: object) => (await fetch(`/v1/${op}`, { method: 'POST', body: JSON.stringify(input) })).json() as Promise<{ key: string; reply: { id: string } }>;
      const at = '/projects/harbor day';
      await post('create', { in: '/projects', name: 'harbor day', kind: 'form', input: { intro: 'We open in **January**.', thanks: 'See you there.' } });
      const ask = (input: object) => post('call', { ref: at, action: 'add_question', input });
      await ask({ label: 'Your name', type: 'text', must: true });
      const { reply } = await ask({ label: 'Do you come?', type: 'yes_no', must: true });
      await ask({ label: 'How many are you?', type: 'number', show: { question: reply.id, is: 'is', value: true } });
      await ask({ label: 'Photos', type: 'files' });
      await post('call', { ref: at, action: 'fill_in', input: { values: { 'Your name': 'Sam himself', 'Do you come?': false } } });
      await ask({ label: 'Which calendar?', type: 'node', kind: 'calendar', must: true });
      return (await post('make_link', { ref: at })).key;
    });
    const anybody = await open(`${origin}/open/${key}`);
    await heading(anybody, 'harbor day');
    await anybody.getByRole('textbox', { name: 'Your name' }).fill('Rosa Blum');
    await anybody.getByText('Yes', { exact: true }).click();
    await anybody.getByRole('textbox', { name: 'How many are you?' }).fill('4');
    if (await anybody.getByText('Which calendar?').count()) throw new Error('a stranger is asked for something in here');
    // More than one part, which somebody without an account does not get.
    await anybody.locator('input[type=file]').setInputFiles([{ name: 'pier.png', mimeType: 'image/png', buffer: Buffer.concat([Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64'), Buffer.alloc(5 << 20)]) }]);
    await anybody.getByRole('button', { name: 'Send', exact: true }).click();
    await anybody.getByText('See you there.').waitFor();
    await anybody.reload();
    await anybody.getByText('You sent this a moment ago.').waitFor();
    await anybody.getByRole('button', { name: 'Change it' }).click();
    await anybody.getByText('pier.png').waitFor();
    await anybody.getByRole('textbox', { name: 'How many are you?' }).fill('5');
    await anybody.getByRole('button', { name: 'Send the change' }).click();
    await anybody.getByText('See you there.').waitFor();
    const told = (await anybody.locator('body').innerText()).match(/Sam|Lee|calendar|projects/);
    if (told) throw new Error(`a stranger reads ${told[0]}`);
    // Somebody else with the same link hears nothing of it.
    const other = await open(`${origin}/open/${key}`);
    await other.getByRole('textbox', { name: 'Your name' }).waitFor();
    await other.waitForTimeout(500);
    if (await other.getByText('You sent this').count()) throw new Error('the next one is offered an answer that is not theirs');
    await sam.goto(`${origin}/at/projects/harbor%20day`);
    await sam.locator(row('Rosa Blum')).dblclick();
    await heading(sam, 'Rosa Blum');
    await sam.getByText('5', { exact: true }).waitFor();
    await sam.getByRole('link', { name: 'pier.png' }).first().click();
    await heading(sam, 'pier.png');
    // In the tree the answers are inside of the form.
    await sam.goto(`${origin}/at/projects`);
    await sam.locator(row('harbor day')).getByRole('button', { name: 'Look inside' }).click();
    await sam.locator('[role=row]', { hasText: 'Rosa Blum' }).waitFor();
  });
  await step('the trash gives it back', sam, async () => {
    await sam.goto(`${origin}/at/projects`);
    await sam.locator(row('five megabytes.bin')).click({ button: 'right' });
    await sam.getByRole('menuitem', { name: 'Move to trash' }).click();
    await sam.locator(row('five megabytes.bin')).waitFor({ state: 'detached' });
    await sam.getByRole('button', { name: 'Undo' }).click();
    await sam.locator(row('five megabytes.bin')).waitFor();
  });
  const list = (page: Page) => page.getByRole('treegrid', { name: 'Conversations' });
  const said = (page: Page, words: string) => page.locator('[data-message]', { hasText: words });
  const write = async (page: Page, words: string) => {
    await page.locator('.nb-foot .cm-content').click();
    await page.keyboard.type(words);
    await page.keyboard.press('Enter');
  };
  await step('two people talk in a channel, and see each other write', sam, async () => {
    await sam.goto(`${origin}/apps/chat`);
    await sam.getByRole('button', { name: 'New channel', exact: true }).click();
    await sam.getByRole('dialog').getByRole('button', { name: /^Folder/ }).click();
    await sam.getByRole('dialog').last().getByText('projects').click();
    await sam.getByRole('button', { name: 'Choose' }).click();
    await sam.getByRole('dialog').getByRole('textbox', { name: 'Name' }).fill('harbor');
    await sam.getByRole('dialog').getByRole('button', { name: 'Make the channel' }).click();
    await heading(sam, 'harbor');
    await lee.goto(`${origin}/apps/chat`);
    await list(lee).locator(row('harbor')).click();
    await heading(lee, 'harbor');
    await lee.locator('.nb-foot .cm-content').click();
    await lee.keyboard.type('Do we need the long ropes?');
    await sam.getByText('Lee is writing').waitFor();
    await lee.keyboard.press('Enter');
    await said(sam, 'Do we need the long ropes?').waitFor();
  });
  await step('a message written without a connection arrives after it, once', sam, async () => {
    await sam.context().setOffline(true);
    await write(sam, 'All four of them.');
    await said(sam, 'All four of them.').getByText('Goes out when you are back online').waitFor();
    await sam.context().setOffline(false);
    await said(lee, 'All four of them.').waitFor();
    await sam.getByText('Goes out when you are back online').waitFor({ state: 'detached' });
    const times = await Promise.all([sam, lee].map((page) => said(page, 'All four of them.').count()));
    if (times.some((one) => one !== 1)) throw new Error(`it is there ${times.join(' and ')} times`);
  });
  await step('what one says to the other alone comes first in their list', sam, async () => {
    await sam.getByRole('button', { name: 'New', exact: true }).click(); await sam.getByRole('menuitem', { name: 'New message' }).click();
    await sam.getByRole('dialog').getByRole('option', { name: /Lee/ }).click();
    await sam.getByRole('dialog').getByRole('button', { name: 'Write', exact: true }).click();
    await heading(sam, 'Lee');
    await write(sam, 'Bring the soup as well');
    await list(lee).locator(row('Sam')).locator('.nb-count', { hasText: '1' }).waitFor();
    await list(lee).locator(row('Sam')).click();
    await said(lee, 'Bring the soup as well').waitFor();
    await list(lee).locator(row('Sam')).locator('.nb-count').waitFor({ state: 'detached' });
  });
  /** What stands under the apps in the sidebar. */
  const beside = (page: Page, group: string) => page.locator(`.nb-side-group:has(h2:text-is("${group}"))`).locator('a.nb-place > span:not(.nb-face)');
  const stands = (page: Page, group: string, wanted: string[]) => page.waitForFunction(([of, all]) => {
    const found = [...document.querySelectorAll('.nb-side-group')].find((one) => one.querySelector('h2')?.textContent === of);
    const names = [...(found?.querySelectorAll('a.nb-place > span:not(.nb-face)') ?? [])].map((one) => one.textContent);
    return names.slice(0, all.length).join('|') === all.join('|') && (of !== 'Pinned' || names.length === all.length);
  }, [group, wanted] as const).catch(async (e: unknown) => { throw new Error(`${group} has ${(await beside(page, group).allInnerTexts()).join(', ')}, and not ${wanted.join(', ')}: ${String(e)}`); });
  await step('what somebody pinned and where they were goes with them, and tells nothing that was closed', lee, async () => {
    // The channel and the conversation, which their app opened. Not one message.
    await stands(lee, 'Recent', ['Sam', 'harbor']);
    await lee.goto(`${origin}/at/projects`);
    for (const name of ['deep', 'launch.md']) {
      await lee.locator(row(name)).click({ button: 'right' });
      await lee.getByRole('menuitemcheckbox', { name: 'Pin to sidebar' }).click();
      await beside(lee, 'Pinned').getByText(name, { exact: true }).waitFor();
    }
    await stands(lee, 'Pinned', ['deep', 'launch.md']);
    const second = await lee.context().newPage();
    second.setDefaultTimeout(30_000);
    await second.goto(`${origin}/at/projects/deep/code.ts`);
    await second.locator('.nb-canvas .cm-line', { hasText: 'boats' }).waitFor();
    await stands(second, 'Recent', ['code.ts', 'Sam', 'harbor']);
    await second.locator('.nb-side').getByRole('link', { name: 'launch.md' }).focus();
    await second.keyboard.press('Alt+ArrowUp');
    for (const page of [second, lee]) await stands(page, 'Pinned', ['launch.md', 'deep']);
    // Nobody else has any of it.
    if (await beside(sam, 'Pinned').count()) throw new Error('Sam sees what Lee pinned');
    const limit = (on: boolean) => sam.evaluate(async (is) => { const got = await fetch('/v1/limit', { method: 'POST', body: JSON.stringify({ ref: '/projects/deep', on: is }) }); if (!got.ok) throw new Error(await got.text()); }, on);
    await limit(true);
    await second.goto(`${origin}/at/projects`);
    for (const page of [second, lee]) {
      await stands(page, 'Pinned', ['launch.md']);
      await stands(page, 'Recent', ['projects', 'Sam', 'harbor']);
      const told = /deep|code\.ts/.exec(await page.locator('.nb-side').innerText());
      if (told) throw new Error(`the sidebar still says ${told[0]}`);
    }
    await limit(false);
    for (const page of [second, lee]) await stands(page, 'Pinned', ['launch.md', 'deep']);
    await second.close();
  });
  await step('what an account can open is a list one can read', sam, async () => {
    const id = await sam.evaluate(async () => ((await (await fetch('/v1/avatars')).json()) as { items: { id: string; name: string }[] }).items.find((one) => one.name === 'Lee')?.id);
    const was = sam.url();
    await sam.goto(`${origin}/node/${id}`);
    const all = sam.getByRole('list', { name: 'What Lee can open' });
    const projects = all.getByRole('button', { name: /^projects/ });
    await projects.waitFor();
    if (!/Shared with Lee here[^]*Write/.test(await all.innerText())) throw new Error(`it says ${await all.innerText()}`);
    await projects.click();
    const inside = all.getByRole('list', { name: 'In projects' });
    await inside.getByText('payroll', { exact: true }).waitFor();
    const words = (await inside.innerText()).replace(/\s*\n\s*/g, ' | ');
    if (!/payroll \| It has a list of people of its own \| Closed/.test(words) || !/launch\.md \| From projects \| Write/.test(words)) throw new Error(`in projects it says ${words}`);
    await sam.goto(was);
  });
  await step('a program is let in through the browser', sam, async () => {
    // What `nbk login` does: it waits on this computer, and trades the code for a key.
    const verifier = 'a secret that only this program knows, long enough';
    let hear: (code: string | null) => void = () => {};
    const heard = new Promise<string | null>((done) => { hear = done; });
    const waits = createServer((ask, answer) => { answer.end('You can close this page.'); hear(new URL(ask.url ?? '/', origin).searchParams.get('code')); });
    await new Promise<void>((done) => waits.listen(0, '127.0.0.1', done));
    const { port } = waits.address() as AddressInfo;
    try {
      const wants = new URLSearchParams({ app: 'nbk on this Mac', back: `http://127.0.0.1:${port}/done`, challenge: createHash('sha256').update(verifier).digest('base64url'), state: '7' });
      await sam.goto(`${origin}/auth/app?${wants}`);
      await sam.getByRole('heading', { name: 'Let nbk on this Mac in?' }).waitFor();
      await sam.getByRole('button', { name: 'Let it in' }).click();
      const proof = sam.getByRole('dialog', { name: 'Is it still you?' });
      await proof.or(sam.getByText('You can close this page.')).first().waitFor();
      if (await proof.count()) {
        await proof.getByRole('textbox', { name: 'Code from your authenticator app' }).fill(shows(secret, 30_000));
        await sam.keyboard.press('Enter');
      }
      const got = await fetch(`${origin}/auth/app_key`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ code: await heard, verifier }) });
      const { key, user } = (await got.json()) as { key?: string; user?: { name: string } };
      if (!key || user?.name !== 'Sam') throw new Error(`the program got ${got.status}`);
    } finally {
      waits.close();
    }
    await sam.goto(origin);
  });
  await step('signing out, and in again with a code on paper', sam, async () => {
    await sam.locator('.nb-side').getByRole('link', { name: 'Sam' }).click();
    await sam.getByRole('button', { name: 'Sign out', exact: true }).click();
    await sam.getByRole('heading', { name: 'Sign in' }).waitFor();
    await sam.getByRole('button', { name: 'Use a code I kept' }).click();
    await sam.getByRole('textbox', { name: 'Code' }).fill(codes[0] ?? '');
    await sam.keyboard.press('Enter');
    await sam.locator('.nb-shell').waitFor();
  });
  const note = (name: string) => sam.locator('.nb-bar').getByRole('heading', { name, exact: true }).waitFor();
  /** What the server has in one of Sam's own files. */
  const has = (path: string, words: string) => sam.waitForFunction(async ([ref, find]) => {
    const got = await fetch(`/v1/read?ref=${encodeURIComponent(ref)}`);
    return got.ok && (await got.text()).includes(find);
  }, [path, words] as const, { polling: 300 });
  await step('a note is called what its title says, and links to another', sam, async () => {
    await sam.goto(`${origin}/apps/notes`);
    await sam.locator(row('launch')).waitFor();
    await sam.keyboard.press('n');
    await sam.locator('.cm-content:focus').waitFor();
    await sam.keyboard.type('Winter storage\nTwelve boats, see [[laun');
    await sam.locator('.ed-offers li', { hasText: 'launch' }).first().waitFor();
    await sam.keyboard.press('Enter');
    await sam.keyboard.type('and [[Rules for guests');
    await sam.locator('.ed-offers li', { hasText: 'New note' }).click();
    await has('/avatars/sam/notes/Winter storage.md', '# Winter storage\n\nTwelve boats, see [launch](node:');
    await has('/avatars/sam/notes/Winter storage.md', 'and [Rules for guests](node:');
    await has('/avatars/sam/notes/Rules for guests.md', '# Rules for guests');
  });
  await step('the other one knows about it', sam, async () => {
    await sam.locator(row('launch')).click();
    await note('launch');
    // It is found once the index has read the text.
    if (!(await sam.locator('.nb-panel').isVisible())) await sam.locator('.nb-bar').getByRole('button', { name: /Comments/ }).click();
    await sam.getByRole('list', { name: 'Linked from' }).getByRole('link', { name: /Winter storage/ }).click();
    await note('Winter storage');
  });
  await step('a thought goes on the page of today, twice', sam, async () => {
    const today = await sam.evaluate(() => { const now = new Date(); return [now.getFullYear(), now.getMonth() + 1, now.getDate()].map((one) => String(one).padStart(2, '0')).join('-'); });
    for (const thought of ['The lamp is out', 'Ice on the jetty']) {
      await sam.locator('.nb-split-list').click({ position: { x: 5, y: 5 } });
      await sam.keyboard.press('Shift+N');
      await sam.getByRole('dialog').getByRole('textbox').fill(thought);
      await sam.keyboard.press('Enter');
      await has(`/avatars/sam/journal/${today}.md`, thought);
    }
  });
  await step('a note that is written offline arrives, with its name', sam, async () => {
    await sam.context().setOffline(true);
    await sam.getByText('No connection.').first().waitFor();
    await sam.locator('.nb-split-list').click({ position: { x: 5, y: 5 } });
    await sam.keyboard.press('n');
    await sam.locator('.cm-content:focus').waitFor();
    await sam.keyboard.type('On the train\nNo signal here.');
    await sam.locator(row('On the train')).waitFor();
    await sam.context().setOffline(false);
    await has('/avatars/sam/notes/On the train.md', '# On the train\n\nNo signal here.');
    // It is asked for once more under the ID that the server gave it.
    await sam.waitForTimeout(1000);
  });
  await step('what is typed offline in a page that is closed again arrives by itself', sam, async () => {
    await sam.locator(row('Winter storage')).click();
    await sam.locator('.nb-canvas .cm-line', { hasText: 'Twelve boats' }).click();
    await sam.context().setOffline(true);
    await sam.getByText('No connection.').first().waitFor();
    await sam.keyboard.press('End');
    await sam.keyboard.type('. Nobody saw this yet');
    await sam.locator(row('On the train')).click();
    await sam.locator('.nb-canvas .cm-line', { hasText: 'No signal here.' }).waitFor();
    // It is still there for whoever looks again without a connection.
    await sam.locator(row('Winter storage')).click();
    await sam.locator('.nb-canvas .cm-line', { hasText: 'Nobody saw this yet' }).waitFor();
    await sam.locator(row('On the train')).click();
    await sam.locator('.nb-canvas .cm-line', { hasText: 'No signal here.' }).waitFor();
    await sam.context().setOffline(false);
    await has('/avatars/sam/notes/Winter storage.md', 'Nobody saw this yet');
  });
  await step('what is typed right before leaving arrives too', sam, async () => {
    await sam.locator(row('Winter storage')).click();
    await sam.locator('.nb-canvas .cm-line', { hasText: 'Twelve boats' }).click();
    await sam.keyboard.press('End');
    await sam.keyboard.type(', and gone.');
    await sam.locator(row('On the train')).click();
    await has('/avatars/sam/notes/Winter storage.md', 'Nobody saw this yet, and gone.');
  });
  await step('without the server it says so, and still shows what was open', sam, async () => {
    await sam.goto(`${origin}/at/projects`);
    await sam.locator(row('launch.md')).waitFor();
    nbk.kill('SIGKILL');
    await sam.getByText('No connection.').waitFor();
    await sam.locator(row('launch.md')).waitFor();
  });
} catch (e) {
  wrong.push(`${at}: ${e instanceof Error ? e.message.split('\n').slice(0, 5).join('\n     ') : String(e)}`);
} finally {
  await browser.close();
  if (nbk.exitCode === null && nbk.signalCode === null) {
    nbk.kill('SIGKILL');
    await once(nbk, 'exit');
  }
  rmSync(folder, { recursive: true, force: true, maxRetries: 5 });
}
if (wrong.length > 0) {
  console.error(`FAIL ${[...new Set(wrong)].join('\nFAIL ')}`);
  process.exitCode = 1;
}
