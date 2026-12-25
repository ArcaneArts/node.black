// A file with settings, as values and as code.

import { boxOf, type Check, desktop, menu, must, phone, same, scrollFrames } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const still = { reducedMotion: 'reduce' } as const;
type Wire = { run: (op: string, input: unknown) => Promise<never>; other: (...all: unknown[]) => Promise<never> };
const run = <T = { entry: { ref: string } }>(page: Page, op: string, input: unknown, as?: string) => page.evaluate(([what, sent, who]) => {
  const { wire } = window as unknown as { wire: Wire };
  return who ? wire.other(who, what, sent) : wire.run(String(what), sent);
}, [op, input, as] as const) as Promise<T>;
const until = async (page: Page, what: () => Promise<boolean>, why: string) => {
  for (let i = 0; i < 80; i++) {
    if (await what()) return;
    await page.waitForTimeout(100);
  }
  throw new Error(why);
};
const textOf = async (page: Page, ref: string) => (await run<{ text: string }>(page, 'read', { ref })).text;
/** Waits until the file on the server says this. */
const says = async (page: Page, ref: string, text: string) => {
  let is = '';
  await until(page, async () => (is = await textOf(page, ref)) === text, 'late').catch(() => same(is, text, 'the file'));
};

const HARBOR = '# The harbor\r\ntitle: Harbor lights   # on the wall\r\nport: 8080\r\nversion: 1.20\r\nopen: yes\r\ncolor: "#FFAA00"\r\nsince: 2019-05-01\r\nbase: &base\r\n  retries: 3\r\ncrew:\r\n  <<: *base\r\n  names: [dana, \'lee\']\r\n  hours:\r\n    - 6\r\n    - 18\r\nnote: |\r\n  one\r\n  two\r\nkey: !secret db';

const at = (page: Page, name: string) => page.evaluate((to) => { history.pushState(null, '', to); dispatchEvent(new PopStateEvent('popstate')); }, `/at/projects/api/${name}`);
const open = async (page: Page, name = 'harbor.yaml', text = HARBOR) => {
  await page.locator('[role=row]').first().waitFor();
  const { entry: { ref } } = await run(page, 'create', { in: 'node:api', name, text });
  await at(page, name);
  await page.getByRole('heading', { name, level: 1 }).waitFor();
  return ref;
};
const field = (page: Page, name: string) => page.getByRole('textbox', { name, exact: true });
const values = (page: Page) => page.locator('.nb-values');
const code = (page: Page) => page.locator('.ed-source .cm-content');
const press = (page: Page, name: string) => page.getByRole('button', { name, exact: true }).click();

export const SETTINGS: Check[] = [
  {
    name: 'settings: each value is changed where it stands, and nothing else in the file', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      const ref = await open(page);
      let now = HARBOR;
      const becomes = async (from: string, to: string) => {
        must(now.includes(from), `no ${from}`);
        now = now.replace(from, to);
        await says(page, ref, now);
      };
      await field(page, 'title').fill('no');
      await page.keyboard.press('Enter');
      await becomes('Harbor lights ', '"no" ');
      await field(page, 'port').fill('0x1F90');
      await field(page, 'version').fill('1.30');
      await page.keyboard.press('Tab');
      await becomes('8080', '0x1F90').catch(() => {});
      await becomes('1.20', '1.30');
      await page.getByRole('switch', { name: 'open', exact: true }).click();
      await becomes('open: yes', 'open: no');
      await page.getByRole('textbox', { name: 'color', exact: true }).fill('#FFAA11');
      await page.keyboard.press('Enter');
      await becomes('#FFAA00', '#FFAA11');
      await field(page, 'note').fill('one\nand two');
      await field(page, 'title').click();
      await becomes('  two\r\n', '  and two\r\n');
      await page.getByRole('button', { name: 'since', exact: true }).click();
      await page.getByRole('button', { name: /^(?:Thu |Thursday,? )?2\b/ }).first().click();
      await becomes('2019-05-01', '2019-05-02');
    },
  },
  {
    name: 'settings: a list grows and shrinks, and each step can be undone', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      const ref = await open(page);
      const add = page.getByRole('textbox', { name: 'Add to crew › names' });
      await add.fill('noor');
      await page.keyboard.press('Enter');
      await page.keyboard.type('on');
      await page.keyboard.press('Enter');
      const names = HARBOR.replace("'lee']", "'lee', 'noor', 'on']");
      await says(page, ref, names);
      await page.getByRole('textbox', { name: 'crew › hours › 1' }).hover();
      await press(page, 'Take out crew › hours › 1');
      await says(page, ref, names.replace('    - 6\r\n', ''));
      await field(page, 'port').click();
      await page.keyboard.press('ControlOrMeta+z');
      await says(page, ref, names);
      await press(page, 'Undo');
      await press(page, 'Undo');
      await says(page, ref, HARBOR);
      must(await page.getByRole('button', { name: 'Undo', exact: true }).isDisabled(), 'there is still something to undo');
      await page.keyboard.press('ControlOrMeta+Shift+z');
      await page.keyboard.press('ControlOrMeta+Shift+z');
      await says(page, ref, names);
    },
  },
  {
    name: 'settings: what is wrong is said, and nothing is written', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      const ref = await open(page);
      await field(page, 'port').fill('many');
      await page.waitForTimeout(900);
      same(await page.getByRole('alert').count(), 0, 'said while typing');
      await page.keyboard.press('Tab');
      await page.getByRole('alert').getByText('This has to be a number.').waitFor();
      same(await field(page, 'port').inputValue(), 'many', 'what was typed');
      await field(page, 'port').click();
      await page.keyboard.press('Escape');
      same(await field(page, 'port').inputValue(), '8080', 'after Escape');
      same(await page.getByRole('alert').count(), 0, 'alerts');
      same(await textOf(page, ref), HARBOR, 'the file');
    },
  },
  {
    name: 'settings: code and values are one text, and the last one is kept for the format', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      const ref = await open(page);
      await field(page, 'port').fill('9090');
      await press(page, 'Show the code');
      await code(page).getByText('port: 9090').waitFor();
      same(await values(page).count(), 0, 'the values');
      // The same undo, from the other side.
      await code(page).click();
      await page.keyboard.press('ControlOrMeta+z');
      await code(page).getByText('port: 8080').waitFor();
      await says(page, ref, HARBOR);
      same((await run<{ values: Record<string, unknown> }>(page, 'get_choices', {})).values['open/yaml'], 'code', 'the choice');
      await at(page, '');
      await open(page, 'other.yml', 'a: 1\n');
      await code(page).getByText('a: 1').waitFor();
      await at(page, '');
      await open(page, 'other.json', '{"a": 1}');
      await field(page, 'a').waitFor();
      await at(page, 'other.yml');
      await code(page).getByText('a: 1').waitFor();
      await press(page, 'Show the values');
      await field(page, 'a').waitFor();
      await at(page, 'harbor.yaml');
      await field(page, 'port').waitFor();
    },
  },
  {
    name: 'settings: looking, folding and turning to the code write nothing', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      const ref = await open(page);
      const before = await run<{ rev: number }>(page, 'get', { ref });
      await field(page, 'title').click();
      await page.keyboard.press('Tab');
      await press(page, 'Fold everything');
      same(await field(page, 'crew › names › 1').count(), 0, 'folded');
      await press(page, 'crew');
      await press(page, 'crew › names');
      await field(page, 'crew › names › 1').waitFor();
      await press(page, 'Show the code');
      await press(page, 'Show the values');
      await field(page, 'title').waitFor();
      await page.waitForTimeout(1600);
      same((await run<{ rev: number }>(page, 'get', { ref })).rev, before.rev, 'the revision');
      same(await textOf(page, ref), HARBOR, 'the text');
    },
  },
  {
    name: 'settings: what only the code can change leads there, and is no choice', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      await page.getByText('A tag says how to read it.').waitFor();
      await press(page, 'crew › <<, in the code');
      await page.locator('.cm-activeLine', { hasText: '<<: *base' }).waitFor();
      same((await run<{ values: Record<string, unknown> }>(page, 'get_choices', {})).values['open/yaml'], undefined, 'the choice');
      await press(page, 'Show the values');
      await values(page).getByText('port', { exact: true }).click({ button: 'right' });
      same(await menu(page), ['Show in the code', 'Copy the name'], 'the menu');
      await values(page).getByText('port', { exact: true }).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Show in the code' }).click();
      await page.locator('.cm-activeLine', { hasText: 'port: 8080' }).waitFor();
    },
  },
  {
    name: 'settings: a broken file opens in the code and says where', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      const ref = await open(page, 'broken.json', '{\n  "port": 8080\n  "host": "hunter2"\n}\n');
      const strip = page.locator('.nb-strip');
      await strip.getByText('Line 2 cannot be read: a comma is missing after this.').waitFor();
      must(!(await strip.innerText()).includes('hunter2'), 'a value is in the notice');
      must(await page.getByRole('button', { name: 'Show the values', exact: true }).isDisabled(), 'it can show the values');
      await press(page, 'Go there');
      await page.locator('.cm-activeLine', { hasText: '"port"' }).waitFor();
      await page.keyboard.press('End');
      await page.keyboard.type(',');
      await strip.getByText('It can be read again.').waitFor();
      await strip.getByRole('button', { name: 'Show the values' }).click();
      same(await field(page, 'port').inputValue(), '8080', 'the port');
      await says(page, ref, '{\n  "port": 8080,\n  "host": "hunter2"\n}\n');
    },
  },
  {
    name: 'settings: what others change comes in, and stays out of what is being typed', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      const ref = await open(page);
      await field(page, 'title').click();
      await page.keyboard.press('End');
      await page.keyboard.type(' at n', { delay: 20 });
      const theirs = HARBOR.replace('# The harbor', '# The harbor\r\nfirst: 1').replace('8080', '9999');
      await run(page, 'write', { ref, text: theirs }, 'dana');
      await until(page, async () => (await field(page, 'port').inputValue()) === '9999', 'the port did not come in');
      await page.keyboard.type('ight', { delay: 20 });
      await page.keyboard.press('Enter');
      await says(page, ref, theirs.replace('Harbor lights', 'Harbor lights at night'));
      await field(page, 'first').waitFor();
    },
  },
  {
    name: 'settings: somebody who only reads, and an older version, have no controls', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      const ref = await open(page);
      await run(page, 'write', { ref, text: HARBOR.replace('8080', '9999') }, 'dana');
      await until(page, async () => (await field(page, 'port').inputValue()) === '9999', 'the newer one');
      const slider = page.getByRole('slider', { name: 'Version' });
      await slider.focus();
      await page.keyboard.press('ArrowLeft');
      await page.locator('.nb-value-said', { hasText: '8080' }).waitFor();
      const controls = () => values(page).locator('input:not([type=search]), textarea, [role=switch], .nb-pick').count();
      same(await controls(), 0, 'controls in an older version');
      await page.keyboard.press('ArrowRight');
      await field(page, 'port').waitFor();
      must((await controls()) > 8, 'no controls in the newest');
    },
  },
  {
    name: 'settings: 20,000 values open, are found and scroll', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      const many = `${Array.from({ length: 1000 }, (_, i) => `section ${i}:\n${Array.from({ length: 19 }, (__, k) => `  key ${k}: value ${i}.${k}\n`).join('')}`).join('')}`;
      const start = Date.now();
      const ref = await open(page, 'many.yaml', many);
      await page.getByRole('button', { name: 'section 0', exact: true }).waitFor();
      must(Date.now() - start < 6000, `it took ${Date.now() - start} ms to open`);
      await press(page, 'Open everything');
      await field(page, 'section 0 › key 3').waitFor();
      must((await page.locator('.nb-value').count()) < 80, 'everything is drawn');
      await page.locator('.nb-values-scroll').hover();
      const frames = await scrollFrames(page, 2);
      must(frames.typical < 40, `scrolling: ${JSON.stringify(frames)}`);
      await page.getByRole('searchbox', { name: 'Find a setting' }).fill('value 987.18');
      await page.getByText('1 found').waitFor();
      await field(page, 'section 987 › key 18').fill('found');
      await page.keyboard.press('Enter');
      await says(page, ref, many.replace('value 987.18', 'found'));
    },
  },
  {
    name: 'settings: deep ones on a phone fit, and say where they are', at: '/at/projects/api', on: { ...phone, ...still },
    async run(page) {
      const deep = `${Array.from({ length: 9 }, (_, i) => `${'  '.repeat(i)}level ${i}:\n${'  '.repeat(i + 1)}beside ${i}: a rather long value that goes on\n`).join('')}${'  '.repeat(9)}list: [a, b]\n${Array.from({ length: 30 }, (_, i) => `${'  '.repeat(9)}k${i}: ${i}\n`).join('')}`;
      await open(page, 'deep.yaml', deep);
      await page.getByRole('button', { name: 'Open everything', exact: true }).or(page.getByRole('button', { name: 'Fold everything', exact: true })).waitFor();
      const inner = page.locator('.nb-values-scroll');
      await inner.evaluate((el) => { el.scrollTop = el.scrollHeight; });
      const last = page.getByRole('textbox', { name: /› k29$/ });
      await last.waitFor();
      const box = await boxOf(page, '.nb-value:last-of-type .nb-value-field');
      must(box.width > 200, `only ${box.width} px for a value`);
      must((await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)) <= 0, 'it scrolls sideways');
      const around = page.getByRole('navigation', { name: 'Sections around this' });
      must((await around.innerText()).includes('level 8'), `it does not say where this is: ${await around.innerText()}`);
      // The keyboard comes up, and what somebody types into stays.
      await last.tap();
      await page.setViewportSize({ width: 390, height: 480 });
      await page.keyboard.type('5');
      must(await last.evaluate((el) => el === document.activeElement), 'the field lost the keyboard');
    },
  },
];
