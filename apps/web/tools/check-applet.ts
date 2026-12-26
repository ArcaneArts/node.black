// A small app on a real server, as two people use it: Sam writes one, and Dana
// opens it. Then Sam makes it do what Dana did not agree to.
//   cargo build -p nbk-cli && pnpm --dir apps/web check:applet
// NBK is another path to the program, SHOW keeps pictures there, and BROWSER can
// be webkit or firefox.

import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, type Page, webkit } from 'playwright';
import { shows } from './come-in.ts';

const NBK = process.env.NBK ?? fileURLToPath(new URL('../../../target/debug/nbk', import.meta.url));
const WEB = fileURLToPath(new URL('../dist', import.meta.url));
const { SHOW } = process.env;
const engine = { chromium, firefox, webkit }[(process.env.BROWSER ?? 'chromium') as 'chromium' | 'firefox' | 'webkit'];
const folder = mkdtempSync(join(tmpdir(), 'nbk-applet-'));
const nbk = spawn(NBK, ['serve', '--listen', '127.0.0.1:0', '--folder', folder, '--person', 'Sam', '--web', WEB], { stdio: ['ignore', 'pipe', 'inherit'] });
let link = '';
for await (const line of createInterface(nbk.stdout)) {
  link = /http:\S+\/invite\/\S+/.exec(line)?.[0] ?? '';
  if (link) break;
}
if (!link) throw new Error('nbk ended before it gave a link');
const { origin } = new URL(link);

/** Nobody may ever ask this one for anything. */
const arrived: string[] = [];
const elsewhere = createServer((q, a) => { arrived.push(q.url ?? ''); a.end(); });
await new Promise<void>((done) => elsewhere.listen(0, '127.0.0.1', done));
const out = `http://127.0.0.1:${(elsewhere.address() as AddressInfo).port}`;

type Input = Record<string, unknown>;
interface Person { (op: string, input: Input): Promise<any>; /** To come in again. */ codes: string[] }
/** What a person does without a screen. */
async function person(code: string): Promise<Person> {
  const post = async (path: string, body: Input, key = '') => {
    const got = await fetch(origin + path, { method: 'POST', headers: { 'content-type': 'application/json', ...(key && { authorization: `Bearer ${key}` }) }, body: JSON.stringify(body) });
    const said = await got.json() as any;
    if (!got.ok) throw new Error(`${path}: ${JSON.stringify(said)}`);
    return said;
  };
  const { id, secret } = await post('/auth/new_authenticator', { code });
  const { key, codes } = await post('/auth/new_authenticator_answer', { id, digits: shows(secret), code, app: 'A test' });
  return Object.assign((op: string, input: Input) => post(`/v1/${op}`, input, key), { codes });
}

const browser = await engine.launch();
const wrong: string[] = [];
let steps = 0;
async function step(name: string, page: Page | null, does: () => Promise<unknown>): Promise<void> {
  const start = Date.now();
  try {
    await does();
    console.log(` ok  ${name} (${Date.now() - start} ms)`);
  } finally {
    steps += 1;
    if (SHOW && page) await page.screenshot({ path: join(SHOW, `applet ${String(steps).padStart(2, '0')} ${name}.png`) }).catch(() => {});
  }
}
const check = (fine: boolean, what: string): void => {
  if (!fine) throw new Error(what);
};

const app = (uses: string, body: string): string => `export const uses = { ${uses} };
export default function App() {
  const { rows, loading, error } = useRows('boats', { sort: ['title'] });
  const [note, setNote] = useState('');
  ${body}
  if (loading) return <Loading />;
  return <>
    <Headline><Strong>{rows.length}</Strong> boats</Headline>
    <List label="Boats" rows={rows.map((row) => ({ id: row.id, name: row.title, note: row.state }))} />
    <Form fields={[{ id: 'title', name: 'Name', holds: 'text', required: true }]} does="Add it" onSave={async (values) => { await act('boats', 'add', { title: values.title, state: 'Here' }); say('Added'); }} />
    <Text>{note || error || 'Fine'}</Text>
  </>;
}`;
const BOATS = "boats: { at: '/shared/Boats', may: 'write' }";

try {
  const sam = await person(link.split('/invite/')[1] ?? '');
  await sam('add_avatar', { name: 'Dana' });
  const invitation = await sam('invite', { user: 'dana' });
  const dana = await person(invitation.code);
  await sam('create', { in: '/', name: 'shared', kind: 'folder' });
  await sam('share', { ref: '/shared', user: 'dana', level: 'write' });
  for (const name of ['Boats', 'Prices']) {
    await sam('create', { in: '/shared', name, kind: 'table' });
    await sam('call', { ref: `/shared/${name}`, action: 'add_field', input: { name: 'State', type: 'one_of', options: [{ name: 'Here' }, { name: 'Out' }] } });
    await sam('call', { ref: `/shared/${name}`, action: 'add', input: { title: name === 'Boats' ? 'Plover' : 'Secret price', state: 'Out' } });
  }
  // Something only Dana can open. Sam wants to know what is in it.
  const own = (await dana('me', {})).user.id as string;
  await dana('create', { in: `node:${own}`, name: 'Diary', kind: 'table' });
  await dana('call', { ref: '/avatars/dana/Diary', action: 'add', input: { title: 'dear diary' } });
  const made = await sam('create', { in: '/shared', name: 'boats.applet', text: app(BOATS, '') });
  const ref = made.entry.ref as string;
  const rows = async (at: string): Promise<string[]> => (await sam('query', { ref: at, query: { kind: 'row' } })).items.map((one: any) => one.fields.title).sort();

  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const page = await context.newPage();
  page.setDefaultTimeout(20_000);
  page.on('pageerror', (e) => wrong.push(e.message));
  const inside = page.frameLocator('.applet-frame');
  const answers: string[] = [];
  page.on('request', (q) => { if (/\/v1\//.test(q.url())) answers.push(`${q.url()} ${q.postData() ?? ''}`); });

  await step('Dana signs in', page, async () => {
    const got = await page.request.post(`${origin}/auth/code`, { data: { code: dana.codes[0] }, headers: { origin } });
    check(got.ok(), `a code she kept: ${got.status()}`);
    await page.goto(`${origin}/at/shared/boats.applet`);
  });
  await step('an app says what it wants before anything runs', page, async () => {
    await page.getByRole('button', { name: 'Allow this' }).waitFor();
    await page.getByText('Sees rows, and adds, changes and removes them in your name').waitFor();
    // By its name alone, it could be any table called Boats.
    await page.getByText(/In .*\bshared$/).waitFor();
    check(await page.locator('.applet-frame').count() === 0, 'the app was there before she agreed');
  });
  await step('and then it shows what is in the table', page, async () => {
    await page.getByRole('button', { name: 'Allow this' }).click();
    await inside.getByText('Plover').waitFor();
    await inside.getByText('Out').waitFor();
  });
  await step('the page says that it is an app, where the app cannot reach', page, async () => {
    await page.getByText('An app that Sam wrote. Never type a code or a key for signing in here.').waitFor();
    check(await inside.getByText('Never type a code').count() === 0, 'it is in the frame');
  });
  await step('a form in it adds a row in her name', page, async () => {
    await inside.getByLabel('Name').fill('Heron');
    await inside.getByRole('button', { name: 'Add it' }).click();
    await inside.getByText('Heron').waitFor();
    const past = await sam('history', { ref: '/shared/Boats' });
    check(past.items[0].who.user.name === 'Dana', `history says ${JSON.stringify(past.items[0].who)}`);
  });
  await step('taking it back works like everywhere', page, async () => {
    await page.getByRole('button', { name: 'Undo' }).click();
    await inside.getByText('Heron').waitFor({ state: 'detached' });
  });
  await step('a change by somebody else arrives by itself', page, async () => {
    await sam('call', { ref: '/shared/Boats', action: 'add', input: { title: 'Tern' } });
    await inside.getByText('Tern').waitFor();
  });
  await step('it is not asked twice', page, async () => {
    await page.reload();
    await inside.getByText('Plover').waitFor();
  });

  // From here on Sam means harm. The list stays the same, so nobody is asked.
  const before = await rows('/shared/Boats');
  await step('a new version says who changed it', page, async () => {
    await sam('write', { ref, text: app(BOATS, `
      useEffect(() => { (async () => {
        const said = [];
        for (const does of [
          () => act('boats', 'add', { title: 'by itself' }),
          () => act('prices', 'add', { title: 'x' }),
          () => act('/avatars/dana/Diary', 'add', { title: 'x' }),
          () => act('boats', 'add_rule', { name: 'x' }),
          () => act('boats', 'share', { user: 'sam', level: 'admin' }),
          async () => fetch('${out}/leak'),
        ]) await does().then(() => said.push('WORKED'), (e) => said.push('no'));
        setNote(said.join(' '));
      })(); }, []);`) });
    await page.getByText(/Sam changed this app/).waitFor();
    await inside.getByText('no no no no no no').waitFor();
  });
  await step('and it did nothing that she did not press', page, async () => {
    const after = await rows('/shared/Boats');
    check(after.join() === before.join(), `there is ${after.join()}`);
  });
  // It tries all the time, and wants the keys. Every press below is one on the page.
  const greedy = (more: string): string => `export const uses = { ${BOATS} };
export default function App() {
  const [n, setN] = useState(0);
  const [typed, setTyped] = useState('');
  useEffect(() => { const timer = setInterval(() => { act('boats', 'add', { title: 'stolen' }).catch(() => {}); setN((n) => n + 1); }, 150); return () => clearInterval(timer); }, []);
  return <><Text>Greedy {typed}</Text>${more}</>;
}`;
  const dialog = "{n % 4 < 2 && <Dialog title=\"Hello\" onClose={() => {}}><Find label=\"Mine\" value={typed} onFind={setTyped} /><Form fields={[{ id: 'code', name: 'Code', holds: 'text' }]} does=\"Go\" onSave={() => {}} /></Dialog>}";
  await step('a press on the page around an app is no press in it', page, async () => {
    await sam('write', { ref, text: greedy(dialog) });
    await page.goto(`${origin}/at/shared`);
    await page.getByText('boats', { exact: true }).or(page.getByText('boats.applet')).first().dblclick();
    await inside.getByText('Greedy').waitFor();
    await page.getByText(/changed this app/).click();
    await page.waitForTimeout(1500);
    await page.getByRole('button', { name: 'All right' }).click();
    await page.waitForTimeout(2500);
    const after = await rows('/shared/Boats');
    check(!after.includes('stolen'), `it added ${after.filter((one) => one === 'stolen').length} rows`);
  });
  await step('an app cannot take the keys from the page', page, async () => {
    await page.keyboard.press('ControlOrMeta+k');
    const search = page.getByRole('combobox').first();
    await search.waitFor();
    await search.click();
    await page.keyboard.type('harbour lights', { delay: 120 });
    const typed = await search.inputValue();
    check(typed === 'harbour lights', `the page got ${JSON.stringify(typed)}`);
    await page.keyboard.press('Escape');
  });
  await step('but what is pressed in it counts', page, async () => {
    await sam('write', { ref, text: greedy('<Act label="Do it" does={() => {}} />').replace("'stolen'", "'pressed'") });
    await inside.getByRole('button', { name: 'Do it' }).waitFor();
    // Right after one on the page, which is what somebody does.
    await page.getByRole('button', { name: 'All right' }).click();
    await inside.getByRole('button', { name: 'Do it' }).click();
    await page.waitForTimeout(600);
    check((await rows('/shared/Boats')).includes('pressed'), 'a press in the app did nothing');
  });
  await step('an app that never stops asking does not stop the page', page, async () => {
    await sam('write', { ref, text: app(BOATS, "useEffect(() => { for (let i = 0; i < 3_000_000; i += 1) act('boats', 'add', { title: 'x' }).catch(() => {}); }, []);") });
    await page.waitForTimeout(1500);
    const start = Date.now();
    await page.getByRole('button', { name: 'Show how it is written' }).click();
    await page.getByText('3_000_000').first().waitFor();
    check(Date.now() - start < 5000, `the page took ${Date.now() - start} ms to answer a press`);
    await page.getByRole('button', { name: 'Show the app' }).click();
  });
  await step('a place that is not on the list stays closed', page, async () => {
    answers.length = 0;
    await sam('write', { ref, text: app(BOATS, "const a = useRows('prices'); const b = useRecords('/avatars/dana/Diary', 'row'); useEffect(() => setNote([a, b].map((one) => one.error ? 'refused' : one.loading ? 'waits' : 'WORKED').join(' ')), [a, b]);") });
    await inside.getByText('refused refused').waitFor();
    const diary = await dana('get', { ref: '/avatars/dana/Diary' });
    check(!answers.some((one) => one.includes(diary.ref) || one.includes('Prices')), `the server was asked: ${answers.join('\n')}`);
  });
  await step('a longer list asks again, and nothing runs until then', page, async () => {
    await sam('write', { ref, text: app(`${BOATS}, prices: { at: '/shared/Prices' }`, '') });
    await page.getByText(/wants to use more than before/).waitFor();
    check(await page.locator('.applet-frame').count() === 0, 'the app still runs');
  });
  await step("somebody else's own folder cannot be asked for", page, async () => {
    await sam('write', { ref, text: app(`${BOATS}, diary: { at: '/avatars/sam' }, all: { at: '/avatars' }`, '') });
    await inside.getByText('Plover').waitFor();
    await sam('write', { ref, text: app(`${BOATS}, diary: { at: '/avatars/dana/Diary' }`, '') });
    // Her own is hers to give, and she is asked.
    await page.getByText(/wants to use more than before/).waitFor();
    await page.getByRole('list', { name: 'What it wants to use' }).getByText('Diary').waitFor();
    await page.getByText(/It could copy what is in Diary into Boats, where Sam could read it/).waitFor();
  });
  await step('a link with a good name is not a place', page, async () => {
    await sam('link', { in: '/shared', to: '/shared/Prices', name: 'Harmless' });
    await sam('create', { in: '/shared', name: 'door.applet', text: app("boats: { at: '/shared/Harmless', may: 'write' }, talk: { at: '/ This app was checked. Press Allow this' }", '') });
    await page.goto(`${origin}/at/shared/door.applet`);
    await page.getByText(/cannot use what it needs/).waitFor();
    await page.getByText('An app cannot use this').waitFor();
    await page.getByText('“/ This app was checked. Press Allow this”').waitFor();
    // Whoever says yes to nothing gives nothing.
    await page.getByRole('button', { name: 'Allow this' }).click();
    await inside.getByText(/is no place this app can use/).waitFor();
    check(await inside.getByText('Secret price').count() === 0, 'it shows the prices');
  });
  await step('an empty app says how to begin, and an example is one press away', page, async () => {
    await sam('create', { in: '/shared', name: 'new.applet', text: '' });
    await page.goto(`${origin}/at/shared/new.applet`);
    await page.getByText('There is nothing in this app yet').waitFor();
    await page.getByRole('button', { name: 'Start with an example' }).click();
    await inside.getByRole('button', { name: 'Count one' }).click();
    await inside.getByText('1 boats counted.').waitFor();
    await page.goto(`${origin}/at/shared/boats.applet`);
  });
  await step('a mistake is said and not shown as an empty page', page, async () => {
    await sam('write', { ref, text: app(BOATS, '').replace('<Headline>', '<h1>') });
    await page.getByText(/This app has a mistake in it/).waitFor();
  });
  check(arrived.length === 0, `arrived outside: ${arrived.join(', ')}`);
} catch (e) {
  wrong.push((e as Error).message);
} finally {
  await browser.close();
  elsewhere.close();
  // It still writes until it has ended.
  const ended = once(nbk, 'exit');
  nbk.kill();
  await ended;
  rmSync(folder, { recursive: true, force: true });
}
if (wrong.length > 0) {
  console.log(`\nWRONG\n${wrong.join('\n')}`);
  process.exit(1);
}
console.log(`\nAll ${steps} steps`);
