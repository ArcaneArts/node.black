// Goes through docs/qa/automations.md in the app, on the demo and a real server.
// Each step here has the number it has there. It needs the program:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:automation
// NBK is another path to it, SHOW keeps a picture of every step there, and ONLY
// does some of them: ONLY=AUTO-8,AUTO-9

import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { chromium, type Page } from 'playwright';

const NBK = process.env.NBK ?? fileURLToPath(new URL('../../../target/debug/nbk', import.meta.url));
const WEB = fileURLToPath(new URL('../dist', import.meta.url));
const { SHOW, ONLY } = process.env;
let origin = '';
let password = '';
const folder = mkdtempSync(join(tmpdir(), 'nbk-automation-'));
const nbk = spawn(NBK, ['demo', '--listen', '127.0.0.1:0', '--folder', folder, '--web', WEB], { stdio: ['ignore', 'pipe', 'inherit'] });
for await (const line of createInterface(nbk.stdout)) {
  origin ||= /is at (http:\S+)/.exec(line)?.[1] ?? '';
  password = /same password: (.+)$/.exec(line)?.[1] ?? password;
  if (origin && password) break;
}
if (!origin || !password) throw new Error('the demo did not start');
if (SHOW) mkdirSync(SHOW, { recursive: true });

const browser = await chromium.launch();
const wrong: string[] = [];
const failed: string[] = [];
const LETTERS = '/at/booking/letters%20to%20bugs';
const LATE = '/at/launch/what%20is%20late';

/** Somebody's own browser, signed in. */
async function as(who: string): Promise<Page> {
  const page = await (await browser.newContext({ viewport: { width: 1300, height: 950 } })).newPage();
  page.setDefaultTimeout(20_000);
  await page.goto(origin);
  await page.getByRole('textbox', { name: 'Name' }).fill(who);
  await page.locator('input[type=password]').fill(password);
  await page.keyboard.press('Enter');
  await page.locator('.nb-shell').waitFor();
  page.on('console', (m) => m.type() === 'error' && !/40[1349]|422|net::ERR_/.test(m.text()) && wrong.push(`${who}: ${m.text()}`));
  page.on('pageerror', (e) => wrong.push(`${who}: ${e.message}`));
  return page;
}
/** One step. The next ones are tried as well, so that one run finds all there is
 * to find. */
async function step(id: string, page: Page, does: () => Promise<unknown>): Promise<void> {
  if (ONLY && !ONLY.split(',').includes(id)) return;
  const start = Date.now();
  try {
    await does();
    console.log(` ok  ${id} (${Date.now() - start} ms)`);
  } catch (e) {
    failed.push(id);
    console.log(`FAIL ${id}: ${(e instanceof Error ? e.message : String(e)).split('\n').slice(0, 12).join('\n     ')}`);
    // What was there, for whoever cannot see the screen.
    console.log(`     ${(await page.locator('main').innerText().catch(() => '')).replaceAll('\n', ' | ').slice(0, 1500)}`);
    await page.keyboard.press('Escape').catch(() => {});
    await page.keyboard.press('Escape').catch(() => {});
  } finally {
    if (SHOW) await page.screenshot({ path: join(SHOW, `${id}.png`) }).catch(() => {});
  }
}
const says = (page: Page, text: string | RegExp, wait = 20_000) => page.getByText(text).first().waitFor({ timeout: wait });
const ask = (page: Page, op: string, input: unknown) => page.evaluate(async ([what, sent]) => {
  const got = await fetch(`/v1/${what}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(sent) });
  return { status: got.status, answer: (await got.json()) as Record<string, unknown> };
}, [op, input] as const);
const records = async (page: Page, ref: string, kind: string) => ((await ask(page, 'query', { ref, query: { kind, limit: 500 } })).answer.items ?? []) as { id: string; fields: Record<string, unknown> }[];
const until = async (what: string, test: () => Promise<boolean>, seconds = 60) => {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await new Promise((go) => { setTimeout(go, 400); })) if (await test()) return;
  throw new Error(`${what} did not happen in ${seconds} seconds`);
};
const isOn = (page: Page) => page.getByRole('switch', { name: /^On (It|Whoever)/ }).isChecked();
const menu = async (page: Page, of: string, entry: string) => {
  await page.getByRole('button', { name: `More for ${of}` }).click();
  await page.getByRole('menuitem', { name: entry }).click();
};
const must = (is: boolean, why: string) => { if (!is) throw new Error(why); };

try {
  const dana = await as('dana');
  await step('AUTO-1', dana, async () => {
    await dana.goto(origin + LETTERS);
    await says(dana, /a message arrives in support/);
    await says(dana, 'It acts for Dana');
    must(await isOn(dana), 'it is not on');
  });
  await step('AUTO-2', dana, async () => {
    // One letter came after it was turned on, and those before did nothing.
    await until('the first run', async () => (await records(dana, '/booking/letters to bugs', 'run')).some((one) => one.fields.state === 'done'), 90);
    const all = await records(dana, '/booking/letters to bugs', 'run');
    must(all.length === 1, `there are ${all.length} runs: ${JSON.stringify(all)}`);
    await dana.getByRole('button', { name: /^Done/ }).click();
    await says(dana, /Started by/);
    await says(dana, 'one in bugs');
  });
  await step('AUTO-3', dana, async () => {
    const bugs = await records(dana, '/booking/bugs', 'row');
    must(bugs.some((one) => one.fields.title === 'Two letters for the same boat?'), 'the bug is not there');
    await dana.goto(`${origin}/at/booking/bugs`);
    await says(dana, 'Two letters for the same boat?');
  });
  await step('AUTO-4', dana, async () => {
    await dana.goto(`${origin}/at/booking/chat`);
    await says(dana, /wrote to support:/);
  });
  await step('AUTO-5', dana, async () => {
    const letter = { to: ['support@tidewater.example'], subject: 'I cannot book for Sunday', text: 'The page says that Sunday is over.' };
    await ask(dana, 'call', { ref: '/users/dana/mail', action: 'send', input: letter });
    await dana.goto(origin + LETTERS);
    await until('the second run', async () => (await records(dana, '/booking/bugs', 'row')).some((one) => one.fields.title === letter.subject), 150);
    await until('two runs on the page', async () => (await dana.getByRole('button', { name: /^Done/ }).count()) === 2, 20);
  });
  await step('AUTO-6', dana, async () => {
    await dana.getByRole('list', { name: 'Runs' }).getByRole('button', { name: /^More for/ }).first().click();
    await dana.getByRole('menuitem', { name: 'Take it all back' }).click();
    await says(dana, 'All of it is taken back');
    must(!(await records(dana, '/booking/bugs', 'row')).some((one) => one.fields.title === 'I cannot book for Sunday'), 'the row is still there');
  });
  await step('AUTO-7', dana, async () => {
    const before = (await records(dana, '/booking/bugs', 'row')).length;
    await dana.getByRole('button', { name: 'Try it' }).click();
    await dana.getByRole('dialog').getByText('Two letters for the same boat?', { exact: true }).click();
    await says(dana, 'This is what would happen. Nothing was done.');
    await says(dana, /title: Two letters for the same boat\?/);
    must((await records(dana, '/booking/bugs', 'row')).length === before, 'it did something');
    await dana.keyboard.press('Escape');
  });

  await step('AUTO-19', dana, async () => {
    await says(dana, /Title: subject/);
  });
  await step('AUTO-20', dana, async () => {
    const before = (await records(dana, '/booking/letters to bugs', 'run')).length;
    await ask(dana, 'call', { ref: '/booking/bugs', action: 'add', input: { title: 'Seen by hand' } });
    await new Promise((go) => { setTimeout(go, 8000); });
    must((await records(dana, '/booking/letters to bugs', 'run')).length === before, 'a row by hand started it');
  });

  const sam = await as('sam');
  await step('AUTO-8', sam, async () => {
    await dana.goto(origin + LETTERS);
    await dana.getByRole('button', { name: 'Add a step' }).click();
    await dana.getByRole('menuitem', { name: 'Keep the files that came with it' }).click();
    await dana.getByRole('dialog').getByRole('button', { name: 'Choose a folder' }).click();
    const picker = dana.getByRole('dialog', { name: 'Which folder?' });
    await picker.getByRole('button', { name: 'legal', exact: true }).click();
    await picker.getByRole('button', { name: 'Here' }).click();
    await dana.getByRole('dialog').getByRole('button', { name: 'Add', exact: true }).click();
    await says(dana, 'The step is added');
    must(await isOn(dana), 'Dana changed it, and it stopped acting for Dana');
    await sam.goto(origin + LETTERS);
    await says(sam, /in a place you cannot open/);
    must(!/legal/.test(await sam.locator('main').innerText()), 'Sam reads the name of a folder that is closed to Sam');
  });
  await step('AUTO-9', sam, async () => {
    await menu(sam, 'Tell the booking chat', 'Change');
    await sam.getByRole('textbox', { name: 'What to call this step' }).fill('Say so in the chat');
    await sam.getByRole('dialog').getByRole('button', { name: 'Save' }).click();
    await says(sam, 'Say so in the chat');
    must(await isOn(sam), 'better words stopped it');
  });
  await step('AUTO-10', sam, async () => {
    await menu(sam, 'Say so in the chat', 'Change');
    await sam.getByRole('dialog').getByRole('textbox', { name: 'Message', exact: true }).fill('A letter: {bug|link}');
    await sam.getByRole('dialog').getByRole('button', { name: 'Save' }).click();
    await says(sam, 'It was changed, and does nothing until somebody turns it on again.');
    must(!(await isOn(sam)), 'it is still on');
  });
  await step('AUTO-11', sam, async () => {
    await sam.getByRole('button', { name: 'Turn on' }).click();
    await says(sam, /It cannot act for you/);
    must(!(await isOn(sam)), 'Sam turned it on, for a folder that is closed to Sam');
  });
  await step('AUTO-12', dana, async () => {
    await until('the notice', async () => JSON.stringify((await ask(dana, 'notices', { unseen: true })).answer).includes('since it was changed'), 330);
    await dana.goto(origin + LETTERS);
    await dana.getByRole('button', { name: 'Turn on' }).click();
    await says(dana, 'It is on, and acts for you');
  });

  const mika = await as('mika');
  await step('AUTO-13', mika, async () => {
    await mika.goto(origin + LATE);
    await says(mika, /every week on Monday, Tuesday, Wednesday, Thursday and Friday/);
    must(await isOn(mika), 'it is not on');
  });
  await step('AUTO-14', mika, async () => {
    const before = (await records(mika, '/launch/chat', 'message')).length;
    await mika.getByRole('button', { name: 'More for what is late' }).first().click();
    await mika.getByRole('menuitem', { name: 'Run now' }).click();
    await says(mika, 'It runs');
    await until('the message', async () => (await records(mika, '/launch/chat', 'message')).length > before);
    await mika.goto(`${origin}/at/launch/chat`);
    await says(mika, /^Late, \d+ in all:/);
  });
  await step('AUTO-15', mika, async () => {
    await mika.goto(`${origin}/at/launch`);
    await mika.getByRole('button', { name: 'Add', exact: true }).click();
    await mika.getByRole('menuitem', { name: 'Automation' }).click();
    await mika.getByRole('textbox', { name: 'Name' }).fill('done is good');
    await mika.keyboard.press('Enter');
    await until('the new node', async () => (await ask(mika, 'get', { ref: '/launch/done is good' })).status === 200);
    await mika.goto(`${origin}/at/launch/done%20is%20good`);
    await mika.getByRole('button', { name: 'Say what starts it' }).click();
    await mika.getByRole('button', { name: 'Choose where' }).click();
    const picker = mika.getByRole('dialog', { name: 'Where does it happen?' });
    for (const name of ['launch', 'tasks']) await picker.getByRole('button', { name, exact: true }).click();
    await picker.getByRole('button', { name: 'Here' }).click();
    await mika.getByRole('button', { name: 'What happens' }).click();
    await mika.getByRole('option', { name: 'A row changes' }).click();
    await mika.getByRole('button', { name: 'Only if this changes' }).click();
    await mika.getByRole('option', { name: 'Done', exact: true }).click();
    await mika.getByRole('dialog').getByRole('button', { name: 'Save' }).click();
    await says(mika, /done of a row changes in tasks/);
  });
  await step('AUTO-16', mika, async () => {
    await mika.getByRole('button', { name: 'Add a step' }).click();
    await mika.getByRole('menuitem', { name: 'Do something somewhere' }).click();
    await mika.getByRole('button', { name: 'Choose where' }).click();
    const picker = mika.getByRole('dialog', { name: 'Where?' });
    for (const name of ['launch', 'chat']) await picker.getByRole('button', { name, exact: true }).click();
    await picker.getByRole('button', { name: 'Here' }).click();
    const dialog = mika.getByRole('dialog', { name: 'Do something' });
    await dialog.getByRole('button', { name: 'What to do' }).click();
    await mika.getByRole('option', { name: 'Send', exact: true }).click();
    await dialog.getByRole('textbox', { name: 'Message', exact: true }).fill('Good work: ');
    await dialog.locator('[data-field="text"]').getByRole('button', { name: 'Put in' }).click();
    await mika.getByRole('menuitem', { name: 'A link to it' }).click();
    await until('the value', async () => (await dialog.getByRole('textbox', { name: 'Message', exact: true }).inputValue()) === 'Good work: {start|link}', 5);
    await dialog.getByRole('button', { name: 'Add', exact: true }).click();
    await says(mika, 'The step is added');
    await mika.getByRole('switch', { name: /^On / }).click();
    await says(mika, 'It is on, and acts for you');
  });
  await step('AUTO-17', mika, async () => {
    const open = (await records(mika, '/launch/tasks', 'row')).find((one) => one.fields.done !== true);
    must(open !== undefined, 'every task is done');
    await ask(mika, 'call', { ref: '/launch/tasks', action: 'done', on: open?.id, input: { done: true } });
    await until('the message', async () => (await records(mika, '/launch/chat', 'message')).some((one) => String(one.fields.text).startsWith('Good work: [')));
    const said = (await records(mika, '/launch/chat', 'message')).find((one) => String(one.fields.text).startsWith('Good work: ['));
    must(said?.fields.through === 'done is good', `it is signed ${String(said?.fields.through)}`);
  });

  const noor = await as('noor');
  await step('AUTO-18', noor, async () => {
    // Somebody from outside finds nothing of all this.
    for (const ref of ['/booking/letters to bugs', '/launch/what is late']) must((await ask(noor, 'get', { ref })).status === 403, `${ref} is open to Noor`);
    const found = JSON.stringify((await ask(noor, 'activity', { limit: 200 })).answer);
    must(!/letters to bugs|what is late|done is good/.test(found), 'Noor hears of them');
  });
  if (wrong.length > 0) throw new Error(`errors in the browser:\n${wrong.join('\n')}`);
  if (failed.length > 0) throw new Error(`${failed.length} steps did not work: ${failed.join(', ')}`);
  console.log('all of it works');
} finally {
  await browser.close();
  nbk.kill();
  await once(nbk, 'exit').catch(() => {});
  rmSync(folder, { recursive: true, force: true });
}
