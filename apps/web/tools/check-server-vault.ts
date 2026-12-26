// An encrypted vault on a real server, with several people and devices, and with
// somebody who reads everything that the server has. It needs the program:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:server-vault
// NBK is another path to it, and SHOW keeps pictures of every step there.

import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { chromium, type Page } from 'playwright';
import { comeIn, shows } from './come-in.ts';

const NBK = process.env.NBK ?? fileURLToPath(new URL('../../../target/debug/nbk', import.meta.url));
const WEB = fileURLToPath(new URL('../dist', import.meta.url));
const { SHOW } = process.env;
const folder = mkdtempSync(join(tmpdir(), 'nbk-vault-'));
const serve = (listen: string, at: string) => {
  const it = spawn(NBK, ['serve', '--listen', listen, '--folder', at, '--person', 'Sam', '--web', WEB], { stdio: ['ignore', 'pipe', 'pipe'] });
  it.stderr.on('data', (some: Buffer) => { log += some.toString(); });
  return it;
};
let log = '';
let nbk = serve('127.0.0.1:0', folder);
let link = '';
for await (const line of createInterface(nbk.stdout)) {
  link = /http:\S+\/invite\/\S+/.exec(line)?.[0] ?? '';
  if (link) break;
}
if (!link) throw new Error('nbk ended before it gave a link');
// Passkeys belong to a name, and this computer has one.
const there = new URL(link);
there.hostname = 'localhost';

/** It writes until it is gone. */
const end = () => new Promise((gone) => { nbk.once('exit', gone); nbk.kill(); });
/** Where a backup goes, and what comes out of it. */
const [copies, again] = [`${folder}-copies`, `${folder}-again`];

const browser = await chromium.launch();
const wrong: string[] = [];
let at = 'starting';
let steps = 0;
/** Everything that any browser sent, to be read like somebody at the server would. */
const sent: string[] = [];
/** What the open line told any browser by itself. */
const told: string[] = [];

async function open(address: string, { passkeys = false } = {}): Promise<Page> {
  const page = await (await browser.newContext({ viewport: { width: 1280, height: 800 } })).newPage();
  page.setDefaultTimeout(8_000);
  page.on('console', (m) => m.type() === 'error' && !/40[1349]|422|net::ERR_/.test(m.text()) && wrong.push(`${at}: ${m.text()}`));
  page.on('pageerror', (e) => wrong.push(`${at}: ${e.message}`));
  page.on('request', (r) => sent.push(`${r.url()} ${r.postData() ?? ''}`));
  page.on('websocket', (line) => line.on('framereceived', ({ payload }) => told.push(payload.toString())));
  if (passkeys) {
    const line = await page.context().newCDPSession(page);
    await line.send('WebAuthn.enable');
    await line.send('WebAuthn.addVirtualAuthenticator', { options: { protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal', hasResidentKey: true, hasUserVerification: true, hasPrf: true, isUserVerified: true, automaticPresenceSimulation: true } });
  }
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
const must = (ok: boolean, why: string) => { if (!ok) throw new Error(why); };
const dialog = (page: Page) => page.getByRole('dialog');
const row = (page: Page, name: string) => page.locator('[role=row]', { hasText: name }).first();
/** An operation as whoever is signed in there. */
const run = async <T>(page: Page, op: string, input: unknown): Promise<T> => {
  const got = await page.evaluate(async ([name, body]) => { const answer = await fetch(`/v1/${name}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: String(body) }); return { ok: answer.ok, text: await answer.text() }; }, [op, JSON.stringify(input)] as const);
  if (!got.ok) throw new Error(`${op}: ${got.text}`);
  return JSON.parse(got.text) as T;
};
/** Shows who they are, with an app, which is what somebody without a passkey does. */
const withApp = async (page: Page, secret: string) => {
  await dialog(page).getByRole('textbox', { name: 'Code from your authenticator app' }).fill(shows(secret));
  await dialog(page).getByRole('button', { name: 'It is me' }).click();
};
const openVault = (page: Page) => page.getByRole('button', { name: 'Open it' }).click();
const usePasskey = (page: Page) => dialog(page).getByRole('button', { name: 'Use a passkey' }).click();
/** Opens it if it is locked. Signing in is a proof as well, so right after that it
 * is open already. */
const see = async (page: Page, then: string, proof: () => Promise<void>) => {
  const locked = page.getByText('Crown is locked');
  await locked.or(page.getByText(then)).first().waitFor();
  if (!(await locked.isVisible())) return;
  await openVault(page);
  await proof();
  await page.getByText(then).first().waitFor();
};
const seeAsSam = () => see(sam!, WORDS[0]!, () => usePasskey(sam!));
const codeIn = async (page: Page, words: RegExp) => /[0-9A-Z]{4}(?:-[0-9A-Z]{4}){2}/.exec(await page.getByText(words).first().innerText())?.[0] ?? 'none';

/** What is in a vault that the server can read. */
const OPEN = ['Lantern store', 'wick-and-oil-3'];
/** What nobody but the people may ever read. */
const WORDS = ['Plover sanctuary', 'egg-basket-1', 'egg-basket-2', 'warden@plover.example', 'egg-basket-4', 'Plover section', 'PLOVER_TOKEN', 'egg-basket-5'];
function files(at: string): string[] {
  return readdirSync(at).flatMap((name) => { const path = join(at, name); return statSync(path).isDirectory() ? files(path) : [path]; });
}
/** Reads everything the server has, and everything it was ever sent. */
function nothingInTheOpen(): void {
  const all = sent.join('\n');
  for (const word of [...WORDS, 'AGE-SECRET-KEY', '"prf"']) {
    must(!all.includes(word), `a browser sent ${word}`);
    must(!log.includes(word), `the server said ${word}`);
    for (const path of files(folder)) must(!readFileSync(path).includes(word), `${path} has ${word}`);
  }
}

/** Reads everything a browser keeps for the next time, whatever it is in. */
async function nothingStays(page: Page, whose: string): Promise<void> {
  const kept = await page.evaluate(async () => {
    const asks = <T>(it: IDBRequest<T>) => new Promise<T>((done, no) => { it.onsuccess = () => done(it.result); it.onerror = () => no(it.error); });
    const text = (_: string, one: unknown): unknown => ArrayBuffer.isView(one) || one instanceof ArrayBuffer ? new TextDecoder('latin1').decode(one as ArrayBuffer) : one;
    const out = [JSON.stringify({ ...localStorage }), JSON.stringify({ ...sessionStorage }), document.cookie];
    let rows = 0;
    for (const { name } of await indexedDB.databases()) {
      const db = await asks(indexedDB.open(name!));
      for (const store of db.objectStoreNames) {
        const all = db.transaction(store).objectStore(store);
        const [keys, values] = await Promise.all([asks(all.getAllKeys()), asks(all.getAll() as IDBRequest<unknown[]>)]);
        rows += values.length;
        out.push(JSON.stringify([keys, values], text));
      }
      db.close();
    }
    for (const name of await caches.keys()) {
      const cache = await caches.open(name);
      for (const one of await cache.matchAll()) if (/json|text\/plain/.test(one.headers.get('content-type') ?? '')) out.push(await one.text());
    }
    return { rows, all: out.join('\n') };
  });
  // The name of the vault itself is no secret, and shows that this looks in the right place.
  must(kept.rows > 0 && kept.all.includes('Crown'), `not even the vault is in the browser of ${whose}, so this looked in the wrong place`);
  for (const word of [...WORDS, ...OPEN, 'AGE-SECRET-KEY']) must(!kept.all.includes(word), `the browser of ${whose} keeps ${word}`);
}

let sam: Page | undefined;
try {
  const me = await open(there.href, { passkeys: true });
  sam = me;
  const { origin } = there;
  await step('somebody comes in with a passkey', me, async () => {
    await me.getByRole('textbox', { name: 'What is it called?' }).fill('Tidewater');
    await me.getByRole('textbox', { name: 'What are you called?' }).fill('Sam');
    await me.getByRole('button', { name: 'Continue' }).click();
    await me.getByRole('button', { name: /passkey/i }).first().click();
    await me.getByRole('heading', { name: 'Keep these codes' }).waitFor();
  });
  const [kept = '', second = ''] = await me.locator('.nb-codes code').allInnerTexts();
  await me.getByRole('button', { name: 'I have them' }).click();
  let file = '';
  await step('an encrypted vault is made, and its file saved', me, async () => {
    await me.getByRole('button', { name: 'Add', exact: true }).first().click();
    await me.getByRole('menuitem', { name: 'Vault', exact: true }).click();
    await dialog(me).getByRole('textbox', { name: 'Name' }).fill('Crown');
    await dialog(me).getByText('Encrypted end to end').click();
    await dialog(me).getByRole('button', { name: 'Make the vault' }).click();
    await dialog(me).getByText('it is lost, and nobody can bring it back').or(me.getByText('Crown is locked')).first().waitFor();
    if (await me.getByText('Crown is locked').count()) { await openVault(me); await usePasskey(me); }
    const saved = me.waitForEvent('download');
    await dialog(me).getByRole('button', { name: 'Save the file' }).click();
    file = readFileSync((await (await saved).path())!, 'utf8');
    must(/^AGE-SECRET-KEY-1/m.test(file), 'there is no key in the file');
  });
  const vault = new URL(me.url()).pathname.split('/').at(-1) ?? '';
  const ref = decodeURIComponent(vault).startsWith('node:') ? decodeURIComponent(vault) : (await run<{ ref: string }>(me, 'get', { ref: '/Crown' })).ref;
  await step('something is put in, and the server has nothing to read', me, async () => {
    await me.getByRole('button', { name: 'Add a sign-in' }).click();
    await dialog(me).getByRole('textbox', { name: 'Title' }).fill(WORDS[0]!);
    await dialog(me).getByRole('textbox', { name: 'User name' }).fill(WORDS[3]!);
    await dialog(me).getByRole('textbox', { name: 'Password' }).fill(WORDS[1]!);
    await dialog(me).getByRole('button', { name: 'Add it' }).click();
    await me.getByText(`${WORDS[0]} added`).waitFor();
    nothingInTheOpen();
  });

  await step('what a section is called is in no address', me, async () => {
    await me.getByRole('main').getByRole('button', { name: 'Add', exact: true }).first().click();
    await me.getByRole('menuitem', { name: 'Variable' }).click();
    for (const [name, value] of [['Name', WORDS[6]!], ['Value', WORDS[7]!], ['Section', WORDS[5]!]] as const) await dialog(me).getByRole('textbox', { name, exact: true }).fill(value);
    await dialog(me).getByRole('button', { name: 'Add it' }).click();
    await me.getByText(`${WORDS[6]} added`).waitFor();
    await row(me, WORDS[5]!).click();
    await me.getByText(WORDS[6]!, { exact: true }).first().waitFor();
    must(new URL(me.url()).searchParams.has('entry'), 'the address says nothing, so this tries nothing');
    // The address goes to the server when somebody loads the page again.
    await me.reload();
    await me.getByText(WORDS[6]!, { exact: true }).first().or(me.getByText('Crown is locked')).first().waitFor();
    must(!/plover/i.test(decodeURIComponent(me.url())), `the address is ${me.url()}`);
    nothingInTheOpen();
    await me.goto(`${origin}${new URL(me.url()).pathname}`);
  });

  const invite = async (name: string, level: string) => {
    const { id } = await run<{ id: string }>(me, 'add_avatar', { name });
    await run(me, 'share', { ref, user: id, level });
    const { code } = await run<{ code: string }>(me, 'invite', { user: id });
    const page = await open(`${origin}/invite/${code}`);
    return { page, id, ...(await comeIn(page, name)) };
  };
  const dana = await invite('Dana', 'write');
  await step('access alone is not enough, and the codes are the same on both screens', dana.page, async () => {
    await dana.page.goto(`${origin}${new URL(me.url()).pathname}`);
    await see(dana.page, 'Somebody has to let you in', () => withApp(dana.page, dana.secret));
    must(!(await dana.page.locator('body').innerText()).includes(WORDS[0]!), 'Dana reads it already');
    const theirs = await codeIn(dana.page, /with the code/);
    await seeAsSam();
    await me.getByRole('button', { name: 'Let in', exact: true }).click();
    const seen = await codeIn(me, /It has to be/);
    must(theirs === seen, `Dana sees ${theirs}, and Sam ${seen}`);
    await dialog(me).getByRole('button', { name: 'Let them in' }).click();
    await me.getByText('Dana can open it now').waitFor();
  });
  await step('then it opens for them', dana.page, async () => {
    await see(dana.page, WORDS[0]!, () => withApp(dana.page, dana.secret));
    await row(dana.page, WORDS[0]!).click();
    await dana.page.getByRole('button', { name: 'Show Password' }).click();
    await dana.page.getByText(WORDS[1]!).waitFor();
  });
  type Opened = { reply: { keys: { gen: number; me: { key: string } | null; holders: { user: string; gen: number | null }[] }; entries: { show: string }[] } };
  const asSam = () => run<Opened>(me, 'call', { ref, action: 'open', input: {} });
  await step('somebody who loses access is shut out of what comes next', me, async () => {
    await run(me, 'unshare', { ref, user: dana.id });
    await seeAsSam();
    await row(me, WORDS[0]!).click();
    await me.getByRole('button', { name: 'Change', exact: true }).click();
    await dialog(me).getByRole('textbox', { name: 'Password' }).fill(WORDS[2]!);
    await dialog(me).getByRole('button', { name: 'Save' }).click();
    await me.getByText(`${WORDS[0]} changed`).waitFor();
    const { reply } = await asSam();
    must(reply.keys.gen === 2, `the key is still generation ${reply.keys.gen}`);
    must(reply.entries.filter((one) => one.show.startsWith('v1.2.')).length === 1, 'it was saved with the key that Dana has');
    must(!reply.keys.holders.some((one) => one.user === dana.id), 'Dana still has a box');
    const refused = await run(dana.page, 'call', { ref, action: 'open', input: {} }).catch((e: Error) => e.message);
    must(typeof refused === 'string' && refused.includes('no_access'), `Dana gets ${JSON.stringify(refused)}`);
    // What was there before the change is still readable for those who stayed.
    await me.getByRole('button', { name: /earlier version/ }).click();
    await dialog(me).getByRole('button', { name: 'Show Password' }).click();
    await dialog(me).getByText(WORDS[1]!).waitFor();
    await me.keyboard.press('Escape');
    nothingInTheOpen();
  });
  await step('a browser that forgot everything gets the key back from the passkey', me, async () => {
    await me.evaluate(async () => { for (const { name } of await indexedDB.databases()) if (name) await new Promise((done) => { const it = indexedDB.deleteDatabase(name); it.onsuccess = it.onerror = it.onblocked = done; }); });
    await me.waitForTimeout(100);
    // The proof from before is still good, and does not have the key.
    await me.reload();
    await me.getByText('Your key is not in this browser').or(me.getByText('Crown is locked')).first().waitFor();
    if (await me.getByText('Crown is locked').isVisible()) await openVault(me);
    // In a dialog if it asks, and otherwise on the page itself.
    await me.getByRole('button', { name: 'Use a passkey' }).click();
    await row(me, WORDS[0]!).waitFor();
  });

  const other = await open(`${origin}${new URL(me.url()).pathname}`);
  await step('another device gets the key from this one', other, async () => {
    await other.getByRole('button', { name: 'Use a code I kept' }).click();
    await other.locator('form').getByRole('textbox').last().fill(kept);
    await other.keyboard.press('Enter');
    await other.getByText('Your key is not in this browser').or(other.getByText('Crown is locked')).first().waitFor();
    if (await other.getByText('Crown is locked').isVisible()) {
      // One of the codes is no proof by itself, so it takes another one.
      await openVault(other);
      await dialog(other).getByRole('button', { name: 'Use a code I kept' }).click();
      await dialog(other).getByRole('textbox').fill(second);
      await other.keyboard.press('Enter');
      await other.getByText('Your key is not in this browser').waitFor();
    }
    await other.getByRole('button', { name: 'Get it from another device' }).click();
    const theirs = await codeIn(other, /^[0-9A-Z]{4}(?:-[0-9A-Z]{4}){2}$/);
    await seeAsSam();
    await me.getByRole('button', { name: 'Compare the codes' }).click();
    const seen = await codeIn(me, /^[0-9A-Z]{4}(?:-[0-9A-Z]{4}){2}$/);
    must(theirs === seen, `the new one shows ${theirs}, and the old one ${seen}`);
    await dialog(me).getByRole('button', { name: 'The codes are the same' }).click();
    await other.getByText('Your key is in this browser now').waitFor();
  });
  const lee = await invite('Lee', 'read');
  await step('the file opens it for somebody who was not let in', lee.page, async () => {
    await lee.page.goto(`${origin}${new URL(me.url()).pathname}`);
    await see(lee.page, 'Somebody has to let you in', () => withApp(lee.page, lee.secret));
    await lee.page.getByRole('button', { name: 'Open it with its file' }).click();
    await dialog(lee.page).locator('input[type=file]').setInputFiles({ name: 'key.txt', mimeType: 'text/plain', buffer: Buffer.from(file) });
    await dialog(lee.page).getByRole('button', { name: 'Open it' }).click();
    await row(lee.page, WORDS[0]!).click();
    await lee.page.getByRole('button', { name: 'Show Password' }).click();
    await lee.page.getByText(WORDS[2]!).waitFor();
  });
  await step('its Admin sees who looked, and at what', me, async () => {
    await seeAsSam();
    await me.getByRole('main').getByRole('button', { name: 'More' }).first().click();
    await me.getByRole('menuitem', { name: 'Who looked' }).click();
    await dialog(me).getByText(`looked at something hidden in it: ${WORDS[0]}`).first().waitFor();
    const says = await dialog(me).innerText();
    must(/Lee/.test(says) && /Dana/.test(says), `it does not name them: ${says}`);
    await me.keyboard.press('Escape');
  });
  const crown = new URL(me.url()).pathname;
  await step('nothing stays in a browser, of an ordinary vault either', me, async () => {
    await run(me, 'create', { in: '/', name: 'Pantry', kind: 'vault', input: { within: 60 } });
    await me.goto(`${origin}/at/Pantry`);
    await me.getByRole('button', { name: 'Add a sign-in' }).or(me.getByText('Pantry is locked')).first().waitFor();
    if (await me.getByText('Pantry is locked').isVisible()) { await openVault(me); await usePasskey(me); }
    await me.getByRole('button', { name: 'Add a sign-in' }).click();
    await dialog(me).getByRole('textbox', { name: 'Title' }).fill(OPEN[0]!);
    await dialog(me).getByRole('textbox', { name: 'Password' }).fill(OPEN[1]!);
    await dialog(me).getByRole('button', { name: 'Add it' }).click();
    await me.getByText(`${OPEN[0]} added`).waitFor();
    await row(me, OPEN[0]!).click();
    await me.getByRole('button', { name: 'Show Password' }).click();
    await me.getByText(OPEN[1]!).waitFor();
    // Answers are written down a moment after they come.
    await me.waitForTimeout(500);
    for (const [page, whose] of [[me, 'Sam'], [dana.page, 'Dana'], [lee.page, 'Lee'], [other, 'the other device']] as const) await nothingStays(page, whose);
    // Sam has another browser open, and everybody hears that something changed.
    must(told.some((one) => one.includes('records')), 'nobody heard of any change, so this tries nothing');
    for (const word of [...WORDS, ...OPEN]) must(!told.some((one) => one.includes(word)), `the open line says ${word}`);
  });
  const mika = await invite('Mika', 'read');
  await step('a box that somebody made up for themselves brings them no key', me, async () => {
    await mika.page.goto(`${origin}${crown}`);
    await see(mika.page, 'Somebody has to let you in', () => withApp(mika.page, mika.secret));
    const theirs = async () => (await run<Opened>(mika.page, 'call', { ref, action: 'open', input: {} })).reply.keys;
    const { key } = (await theirs()).me!;
    await run(mika.page, 'call', { ref, action: 'knock', input: { key, gen: 2, box: btoa('let me in') } });
    must((await theirs()).holders.some((one) => one.user === mika.id && one.gen === 2), 'the server did not take the box, so this tries nothing');
    // Somebody else goes, so there is a new key with the next change.
    await run(me, 'unshare', { ref, user: lee.id });
    await me.goto(`${origin}${crown}`);
    await seeAsSam();
    await row(me, WORDS[0]!).click();
    await me.getByRole('button', { name: 'Change', exact: true }).click();
    await dialog(me).getByRole('textbox', { name: 'Password' }).fill(WORDS[4]!);
    await dialog(me).getByRole('button', { name: 'Save' }).click();
    await me.getByText(`${WORDS[0]} changed`).waitFor();
    const { keys } = (await asSam()).reply;
    must(keys.gen === 3, `the key is still generation ${keys.gen}`);
    must(!keys.holders.some((one) => one.user === mika.id && one.gen === 3), 'Mika got the new key');
    nothingInTheOpen();
  });
  await step('somebody who begins again by mistake loses nothing', me, async () => {
    // Such as an AI on the avatar, which can change what the avatar says.
    const { key } = await run<{ key: string }>(me, 'connect', { name: 'An AI', kind: 'mcp' });
    const chose = await fetch(`http://127.0.0.1:${there.port}/v1/set_choices`, { method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${key}` }, body: JSON.stringify({ values: { 'vault/public': 'age1other' } }) });
    must(chose.ok, `the AI could not change it, so this tries nothing: ${await chose.text()}`);
    await me.goto(`${origin}${crown}`);
    await seeAsSam();
    const mine = (await asSam()).reply.keys.me!.key;
    // They believe it and make a new one. The browser has both then.
    await me.evaluate(async (its) => {
      const asks = <T>(it: IDBRequest<T>) => new Promise<T>((done, no) => { it.onsuccess = () => done(it.result); it.onerror = () => no(it.error); });
      for (const { name } of await indexedDB.databases()) {
        const db = await asks(indexedDB.open(name!));
        const all = db.transaction('kept', 'readwrite').objectStore('kept');
        const key = await asks(all.get('vault:key'));
        if (key) { await asks(all.put(key, `vault:key ${its}`)); await asks(all.delete('vault:key')); }
        db.close();
      }
    }, mine);
    await run(me, 'set_choices', { values: { 'vault/public': null } });
    await me.goto(`${origin}${crown}`);
    await seeAsSam();
    const now = (await run<Opened & { reply: { keys: { me: { key: string; box: string | null } } } }>(me, 'call', { ref, action: 'open', input: {} })).reply.keys.me;
    must(now.key !== mine && now.box !== null, 'the new key was not let in by the one before');
    await me.reload();
    await seeAsSam();
  });
  await step('one entry that nobody can open does not close the vault', me, async () => {
    // Whoever has Write can send anything, and the server cannot look into it.
    await run(me, 'call', { ref, action: 'write', input: { gen: 3, entries: [{ id: '0123456789abcdef', show: 'v1.3.AAAA', hide: 'v1.3.AAAA' }] } });
    await me.goto(`${origin}${crown}`);
    await seeAsSam();
    await row(me, 'An entry that does not open').waitFor();
    await row(me, WORDS[0]!).waitFor();
  });
  await step('a script and an AI get nothing', me, async () => {
    for (const kind of ['ai', 'key']) {
      const { key } = await run<{ key: string }>(me, 'connect', { name: kind, kind, level: 'admin' });
      for (const [action, input] of [['open', {}], ['export', {}], ['write', { gen: 3, entries: [] }]] as const) {
        const got = await fetch(`${there.protocol}//127.0.0.1:${there.port}/v1/call`, { method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${key}` }, body: JSON.stringify({ ref, action, input }) });
        const text = await got.text();
        must(!got.ok && text.includes('prove') && !text.includes('v1.'), `${kind} gets ${text} for ${action}`);
      }
    }
    nothingInTheOpen();
  });

  const noor = await invite('Noor', 'write');
  const theirs = await open(`${origin}/`);
  /** Sam lets them in, whatever key they have by now. */
  const letNoorIn = async (page: Page) => {
    const code = await codeIn(page, /with the code/);
    await me.goto(`${origin}${crown}`);
    await seeAsSam();
    await me.getByRole('button', { name: 'Let in', exact: true }).click();
    must((await dialog(me).innerText()).includes(code), `Noor sees ${code}, and Sam something else`);
    await dialog(me).getByRole('button', { name: 'Let them in' }).click();
    await me.getByText('Noor can open it now').waitFor();
  };
  /** What somebody without any key of theirs does. */
  const beginAgain = async () => {
    await theirs.goto(`${origin}${crown}`);
    await see(theirs, 'Your key is not in this browser', () => withApp(theirs, noor.secret));
    await theirs.getByRole('button', { name: 'I lost all of them' }).click();
    await dialog(theirs).getByRole('button', { name: 'Make a new key' }).click();
    await theirs.getByText('Somebody has to let you in').waitFor();
  };
  type Past = { items: { change: number; said: { text: string }[] }[] };
  const turned = async () => (await run<Past>(me, 'history', { ref, limit: 50 })).items.filter((one) => one.said.some(({ text }) => text === 'changed its key'));
  await step('whoever lost all of their keys is let in with a new one', theirs, async () => {
    // Mika waits too, and only one of them is on the page.
    await run(me, 'unshare', { ref, user: mika.id });
    await noor.page.goto(`${origin}${crown}`);
    await see(noor.page, 'Somebody has to let you in', () => withApp(noor.page, noor.secret));
    await letNoorIn(noor.page);
    await theirs.getByRole('button', { name: 'Use a code I kept' }).click();
    await theirs.locator('form').getByRole('textbox').last().fill(noor.codes[0] ?? '');
    await theirs.keyboard.press('Enter');
    await theirs.locator('.nb-shell').waitFor();
    await beginAgain();
    const [before, many] = [(await asSam()).reply.keys.gen, (await turned()).length];
    await letNoorIn(theirs);
    must((await asSam()).reply.keys.gen === before + 1, 'they got the key that whoever had the other one knows');
    must((await turned()).length === many + 1, 'its history does not say so');
  });
  /** Changes the password of the first entry. */
  const change = async (to: string) => {
    await me.goto(`${origin}${crown}`);
    await seeAsSam();
    await row(me, WORDS[0]!).click();
    await me.getByRole('button', { name: 'Change', exact: true }).click();
    await dialog(me).getByRole('textbox', { name: 'Password' }).fill(to);
    await dialog(me).getByRole('button', { name: 'Save' }).click();
    await me.getByText(`${WORDS[0]} changed`).waitFor();
  };
  const reads = async (word: string) => {
    await row(me, WORDS[0]!).click();
    await me.getByRole('button', { name: 'Show Password' }).click();
    await me.getByText(word).waitFor();
  };
  /** The server gives an older key than this browser has seen, and only a person knows why. */
  const trustsIt = async () => {
    await me.goto(`${origin}${crown}`);
    const [why, first] = [me.getByText('The server gives an older key of this vault than this device has seen'), me.getByText('It opens once you show that it is you')];
    await why.or(first).first().waitFor();
    if (await first.isVisible()) { await openVault(me); await usePasskey(me); }
    await why.waitFor();
    await me.getByRole('button', { name: 'That is right, open it' }).click();
    const [asks, opened] = [dialog(me).getByRole('button', { name: 'Use a passkey' }), row(me, WORDS[0]!)];
    await asks.or(opened).first().waitFor();
    if (await asks.isVisible()) await asks.click();
    await opened.waitFor();
  };
  type Undone = { changes: number[]; skipped: { why: string }[] };
  await step('a new key can be taken back until something is saved with it', me, async () => {
    const { gen } = (await asSam()).reply.keys;
    const [last] = await turned();
    const back = await run<Undone>(me, 'undo', { changes: [last!.change] });
    must(back.changes.length === 1 && (await asSam()).reply.keys.gen === gen - 1, `it was not taken back: ${JSON.stringify(back)}`);
    await trustsIt();
    await reads(WORDS[4]!);
    // Noor waits again, and comes in with another new key. That one is used.
    await theirs.reload();
    await see(theirs, 'Somebody has to let you in', () => withApp(theirs, noor.secret));
    await letNoorIn(theirs);
    await change(WORDS[7]!);
    const [used] = await turned();
    const not = await run<Undone>(me, 'undo', { changes: [used!.change] }).then((it) => JSON.stringify(it.skipped), (e: Error) => e.message);
    must((await asSam()).reply.keys.gen === gen && not.includes('cannot_be_undone'), `a key that is used was taken back: ${not}`);
  });
  await step('whoever loses access while they wait again is shut out too', me, async () => {
    // Another browser without their key.
    await theirs.evaluate(async () => { for (const { name } of await indexedDB.databases()) if (name) await new Promise((done) => { const it = indexedDB.deleteDatabase(name); it.onsuccess = it.onerror = it.onblocked = done; }); });
    await beginAgain();
    const [before, many] = [(await asSam()).reply.keys.gen, (await turned()).length];
    // Everything as it was before that, for the next step.
    mkdirSync(copies);
    execFileSync(NBK, ['backup', 'add', copies, '--folder', folder], { stdio: 'ignore' });
    await run(me, 'unshare', { ref, user: noor.id });
    await change(WORDS[1]!);
    must((await asSam()).reply.keys.gen === before + 1, 'what is new is saved with the key that Noor had');
    must((await turned()).length === many + 1, 'its history does not say so');
  });
  await step('after a backup it is locked, and says why', me, async () => {
    writeFileSync(`${copies}/key`, execFileSync(NBK, ['key', '--folder', folder]));
    await end();
    execFileSync(NBK, ['restore', copies, '--folder', again, '--key-file', `${copies}/key`], { stdio: 'ignore' });
    nbk = serve(`127.0.0.1:${there.port}`, again);
    for await (const line of createInterface(nbk.stdout!)) if (line.includes('http')) break;
    await trustsIt();
    await reads(WORDS[7]!);
  });
} finally {
  await browser.close();
  await end();
  for (const one of [folder, copies, again]) rmSync(one, { recursive: true, force: true });
}
if (wrong.length > 0) {
  console.error([...new Set(wrong)].join('\n'));
  process.exitCode = 1;
}
