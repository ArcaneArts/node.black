// The page of a `.env` file.

import { type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const still = { reducedMotion: 'reduce' } as const;
type Wire = { run: (op: string, input: unknown) => Promise<{ entry: { ref: string }; text: string }>; other: (...all: unknown[]) => Promise<unknown> };
const run = (page: Page, op: string, input: unknown) => page.evaluate(([what, sent]) => (window as unknown as { wire: Wire }).wire.run(String(what), sent), [op, input] as const);

const FILE = '# Where the boats are\r\nexport HOST="harbor.example.org" # the one in the north\r\n\r\nPORT=4747\r\nTOKEN=\'a $b\'\r\nPORT=5000\r\nEMPTY=\r\n';

/** All checks share one clipboard, so each has its own here. */
const clipboard = (page: Page) => page.evaluate(() => {
  const taken: string[] = [];
  Object.assign(window, { taken });
  Object.defineProperty(navigator, 'clipboard', { value: { writeText: async (text: string) => { taken.push(text); } } });
});
const taken = (page: Page) => page.evaluate(() => (window as unknown as { taken: string[] }).taken);

const open = async (page: Page, name = '.env', text = FILE) => {
  const { entry: { ref } } = await run(page, 'create', { in: 'node:api', name, text });
  await page.locator(`[role=row]:has(b:text-is("${name}"))`).dblclick();
  await page.getByRole('heading', { name, level: 1, exact: true }).waitFor();
  return ref;
};
const shows = async (page: Page) => (await page.locator('.nb-main, main, body').first().innerText()).replace(/\s+/g, ' ');
const more = async (page: Page, name: string, act: string, nth = 0) => {
  await page.getByRole('listitem').filter({ has: page.getByRole('button', { name: `Copy ${name}`, exact: true }) }).nth(nth).getByRole('button', { name: 'More' }).click();
  await page.getByRole('menuitem', { name: act, exact: true }).click();
};

export const ENV: Check[] = [
  {
    name: 'env: shows names, and a value only to whoever asks for it', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      await page.getByText('HOST', { exact: true }).waitFor();
      const before = await shows(page);
      for (const secret of ['harbor.example.org', '4747', 'a $b', '5000', 'the one in the north']) must(!before.includes(secret), `${secret} is in sight`);
      await page.getByRole('button', { name: 'Show HOST' }).click();
      await page.getByText('harbor.example.org').waitFor();
      must(!(await shows(page)).includes('a $b'), 'another value is in sight');
      await page.getByRole('button', { name: 'Hide HOST' }).click();
      await page.getByText('harbor.example.org').waitFor({ state: 'detached' });
      // Another tab, and it is covered again.
      await page.getByRole('button', { name: 'Show HOST' }).click();
      await page.getByText('harbor.example.org').waitFor();
      await page.evaluate(() => { Object.defineProperty(document, 'visibilityState', { value: 'hidden', configurable: true }); document.dispatchEvent(new Event('visibilitychange')); });
      await page.getByText('harbor.example.org').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'env: copies one, some or all, and the clipboard forgets them', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      await page.clock.install();
      await open(page);
      await clipboard(page);
      await page.getByRole('button', { name: 'Copy TOKEN', exact: true }).click();
      await page.getByText('TOKEN copied. The clipboard forgets it in a minute.').waitFor();
      same(await taken(page), ['a $b'], 'copied');
      await page.clock.runFor(59_000);
      same(await taken(page), ['a $b'], 'after 59 seconds');
      await page.clock.runFor(2_000);
      await page.waitForFunction(() => (window as unknown as { taken: string[] }).taken.length === 2);
      same(await taken(page), ['a $b', ''], 'after a minute');
      await page.getByRole('checkbox', { name: 'Pick HOST' }).check();
      await page.getByRole('checkbox', { name: 'Pick TOKEN' }).check();
      await page.getByRole('button', { name: 'Copy 2' }).click();
      await page.getByText('2 variables copied').waitFor();
      same((await taken(page)).at(-1), "HOST=harbor.example.org\nTOKEN='a $b'\n", 'two of them');
    },
  },
  {
    name: 'env: a change leaves the rest of the file alone, and can be undone', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      const ref = await open(page);
      const text = async () => (await run(page, 'read', { ref })).text;
      await more(page, 'HOST', 'Change');
      await page.getByRole('dialog').getByRole('textbox', { name: 'Value' }).fill('sea.example.org');
      // Meanwhile somebody else writes in it.
      await page.evaluate(([at, said]) => (window as unknown as { wire: Wire }).wire.other('dana', 'write', { ref: at, text: said }), [ref, FILE.replace('4747', '1')] as const);
      await page.getByRole('dialog').getByRole('button', { name: 'Save' }).click();
      await page.getByText('HOST changed').waitFor();
      same(await text(), FILE.replace('harbor.example.org', 'sea.example.org').replace('4747', '1'), 'the file');
      await page.getByRole('button', { name: 'Undo' }).click();
      await page.waitForFunction(async ([at, want]) => (await (window as unknown as { wire: Wire }).wire.run('read', { ref: at })).text === want, [ref, FILE.replace('4747', '1')] as const);
      await page.getByRole('button', { name: 'Add a variable' }).click();
      const dialog = page.getByRole('dialog');
      await dialog.getByRole('textbox', { name: 'Name' }).fill('NEW ONE');
      await dialog.getByRole('button', { name: 'Add it' }).click();
      await dialog.getByText('Only letters, digits').waitFor();
      await dialog.getByRole('textbox', { name: 'Name' }).fill('NEW_ONE');
      await dialog.getByRole('textbox', { name: 'Value' }).fill('two words');
      await dialog.getByRole('button', { name: 'Add it' }).click();
      await page.getByText('NEW_ONE added').waitFor();
      same(await text(), `${FILE.replace('4747', '1')}NEW_ONE='two words'\r\n`, 'with a new one');
      await more(page, 'PORT', 'Remove');
      await page.getByText('PORT removed').waitFor();
      same(await text(), `${FILE.replace('PORT=4747\r\n', '')}NEW_ONE='two words'\r\n`, 'without the first PORT');
    },
  },
  {
    name: 'env: is one press away from its text, and somebody who reads changes nothing', at: '/at/projects/api', on: { ...phone, ...still },
    async run(page) {
      await run(page, 'create', { in: 'node:api', name: '.env.local', text: FILE });
      await page.locator('[role=row]:has(b:text-is(".env.local"))').tap();
      await page.getByRole('button', { name: 'Copy HOST', exact: true }).waitFor();
      await page.getByRole('button', { name: 'Show how it is written' }).tap();
      await page.locator('.cm-content').getByText('the one in the north').waitFor();
      await page.getByRole('button', { name: 'Show the variables' }).tap();
      await page.getByRole('button', { name: 'Copy HOST', exact: true }).waitFor();
    },
  },
];
