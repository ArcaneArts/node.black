// A quick look at things in a list, the way a person would use it. A part of
// `pnpm check quick`.

import { boxOf, type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

type Wire = { run: (op: string, input: unknown) => Promise<unknown>; other: (who: string, op: string, input: unknown) => Promise<unknown> };
const run = (page: Page, op: string, input: unknown) => page.evaluate(([what, sent]) => (window as unknown as { wire: Wire }).wire.run(what as string, sent), [op, input] as const);
const row = (page: Page, name: string) => page.locator(`[role=row]:has(b:text-is("${name}"))`);
const quick = (page: Page) => page.locator('.nb-quick');
const gone = (page: Page) => quick(page).waitFor({ state: 'detached' });
const called = async (page: Page, name: string) => { await quick(page).locator('.nb-quick-name h2', { hasText: name }).waitFor(); };
const chosen = (page: Page) => page.locator('[role=row][aria-selected=true] b').innerText();
/** What has the keys. */
const focus = (page: Page) => page.evaluate(() => document.activeElement?.getAttribute('role') ?? document.activeElement?.className ?? '');
const steps = (page: Page) => page.evaluate(() => (history.state as { step?: number } | null)?.step ?? 0);
const at = (page: Page) => new URL(page.url()).pathname;

async function look(page: Page, name: string) {
  await row(page, name).click();
  await page.keyboard.press('Space');
  await called(page, name);
}
const API = '/tidewater/projects/api';

export const QUICK: Check[] = [
  {
    name: 'quick: Space opens it and closes it, and so do Escape, a press beside it, the button and Back', at: API, on: desktop,
    async run(page) {
      const ways: [string, () => Promise<unknown>][] = [
        ['Space', () => page.keyboard.press('Space')], ['Escape', () => page.keyboard.press('Escape')], ['a press beside it', () => page.mouse.click(6, 6)],
        ['the button', () => quick(page).getByRole('button', { name: 'Close' }).click()], ['Back', () => page.evaluate(() => history.back())],
      ];
      await row(page, 'contracts').click();
      const before = await steps(page);
      for (const [way, does] of ways) {
        await page.keyboard.press('Space');
        await called(page, 'contracts');
        same(await focus(page), 'dialog', `what has the keys, before ${way}`);
        same(at(page), API, `the address, before ${way}`);
        await does();
        await gone(page);
        await page.waitForFunction((want) => ((history.state as { step?: number } | null)?.step ?? 0) === want, before);
        same(await focus(page), 'treegrid', `what has the keys after ${way}`);
        same(await chosen(page), 'contracts', `what is chosen after ${way}`);
        same(at(page), API, `the address after ${way}`);
      }
      same(await page.locator('[inert]:not(.nb-fold)').count(), 0, 'what cannot be reached');
    },
  },
  {
    name: 'quick: the arrow keys go through the list behind it, into folders and out', at: '/at', on: desktop,
    async run(page) {
      await look(page, 'photos');
      await page.keyboard.press('ArrowRight');
      await row(page, 'archive').waitFor();
      await page.keyboard.press('ArrowRight');
      await called(page, 'archive');
      same(await chosen(page), 'archive', 'chosen behind it');
      await page.keyboard.press('ArrowDown');
      await called(page, 'summer 2026');
      await page.keyboard.press('ArrowLeft');
      await called(page, 'photos');
      await page.keyboard.press('ArrowLeft');
      same(await row(page, 'photos').getAttribute('aria-expanded'), 'false', 'closed again');
      await quick(page).getByRole('button', { name: 'Previous' }).click();
      await called(page, 'avatars');
      must(await quick(page).getByRole('button', { name: 'Previous' }).isDisabled(), 'there is something before the first');
      // The button that had the keys cannot be pressed any more.
      await page.keyboard.press('ArrowDown');
      await called(page, 'photos');
    },
  },
  {
    name: 'quick: several that were chosen are gone through, and stay chosen', at: API, on: desktop,
    async run(page) {
      await row(page, 'contracts').click();
      await row(page, 'launch brief.md').click({ modifiers: ['ControlOrMeta'] });
      await row(page, 'README.md').click({ modifiers: ['ControlOrMeta'] });
      await page.keyboard.press('Space');
      await called(page, 'README.md');
      await quick(page).getByText('3 of 3').waitFor();
      await page.keyboard.press('ArrowUp');
      await called(page, 'launch brief.md');
      await page.keyboard.press('ArrowLeft');
      await called(page, 'contracts');
      await page.keyboard.press('ArrowUp');
      await called(page, 'contracts');
      same(await page.locator('[role=row][data-marked]').count(), 3, 'chosen');
    },
  },
  {
    name: 'quick: what somebody types in a note is saved, a space is a space, and the last letters are there', at: API, on: desktop,
    async run(page) {
      await look(page, 'README.md');
      await quick(page).locator('.cm-line', { hasText: 'The booking service' }).click();
      await page.keyboard.press('End');
      await page.keyboard.type(' It floats too.');
      await quick(page).getByRole('toolbar', { name: 'Formatting' }).waitFor();
      // Arrows stay in the text.
      await page.keyboard.press('ArrowUp');
      await called(page, 'README.md');
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('End');
      await page.keyboard.type('!');
      await page.keyboard.press('Escape');
      await gone(page);
      const text = async () => ((await run(page, 'read', { ref: 'node:readme' })) as { text: string }).text;
      const end = Date.now() + 3000;
      while (!(await text()).includes('nowhere else. It floats too.!') && Date.now() < end) await page.waitForTimeout(50);
      must((await text()).includes('nowhere else. It floats too.!'), `it says ${await text()}`);
      // And it is there again.
      await page.keyboard.press('Space');
      await quick(page).getByText('It floats too.!').waitFor();
    },
  },
  {
    name: 'quick: whoever may only read cannot write in it', at: `${API}?me=lee`, on: desktop,
    async run(page) {
      await page.goto(new URL('/at/projects/boathouse?me=lee', page.url()).href);
      await look(page, 'budget.md');
      await quick(page).locator('.cm-content').waitFor();
      same(await quick(page).locator('.cm-content').getAttribute('contenteditable'), 'false', 'to be written in');
      await quick(page).locator('.cm-content').click();
      await page.keyboard.press('Space');
      await gone(page);
    },
  },
  {
    name: 'quick: no Space is taken from a name that is typed, a field or a button', at: API, on: desktop,
    async run(page) {
      await row(page, 'contracts').click();
      await page.keyboard.type('launch b');
      same(await chosen(page), 'launch brief.md', 'the name that was typed');
      same(await quick(page).count(), 0, 'quick looks');
      await page.keyboard.press('F2');
      await page.getByRole('textbox', { name: 'Name' }).waitFor();
      await page.keyboard.type('harbor plan');
      same(await page.getByRole('textbox', { name: 'Name' }).inputValue(), 'harbor plan.md', 'the new name');
      await page.keyboard.press('Escape');
      await page.getByRole('button', { name: 'Add', exact: true }).focus();
      await page.keyboard.press('Space');
      await page.getByRole('menu').waitFor();
      await page.keyboard.press('Escape');
      await page.keyboard.press('/');
      await page.keyboard.type('a b');
      same(await page.locator('.nb-command input, .nb-path input').first().inputValue().then((one) => one.endsWith('a b')), true, 'a space in the command bar');
      same(await quick(page).count(), 0, 'quick looks after all of that');
    },
  },
  {
    name: 'quick: the menu has it with its key, and its own menu and dialogs stand above it', at: API, on: desktop,
    async run(page) {
      await row(page, 'README.md').click({ button: 'right' });
      const entry = page.getByRole('menuitem', { name: 'Quick look' });
      must((await entry.innerText()).includes('Space'), 'the key is not beside it');
      await entry.click();
      await called(page, 'README.md');
      await quick(page).getByRole('button', { name: 'More for README.md' }).click();
      await page.getByRole('menuitem', { name: 'Move', exact: true }).click();
      const dialog = page.locator('.nb-dialog');
      await dialog.waitFor();
      await page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'detached' });
      await called(page, 'README.md');
      await quick(page).getByRole('button', { name: 'Share' }).click();
      await dialog.waitFor();
      await page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'detached' });
      await called(page, 'README.md');
      await page.keyboard.press('Escape');
      await gone(page);
      await page.waitForTimeout(200);
      same([at(page), new URL(page.url()).search], [API, ''], 'the address');
      await page.getByRole('heading', { name: 'api', level: 1 }).first().waitFor();
    },
  },
  {
    name: 'quick: Open and a link in it go there, and Back leads to the list', at: API, on: desktop,
    async run(page) {
      await look(page, 'README.md');
      await quick(page).getByRole('button', { name: 'Open' }).click();
      await page.waitForURL(/README\.md$/);
      await gone(page);
      await page.evaluate(() => history.back());
      await page.waitForURL(/\/projects\/api$/);
      await look(page, 'contracts');
      await quick(page).getByRole('link', { name: /^insurance/ }).click();
      await page.waitForURL(/insurance\.pdf$/);
      await gone(page);
      await page.evaluate(() => history.back());
      await page.waitForURL(/\/projects\/api$/);
      await look(page, 'contracts');
      // Enter goes there too, right after it was closed as well.
      await page.keyboard.press('Escape');
      await page.keyboard.press('Enter');
      await page.waitForURL(/\/contracts$/);
      await page.evaluate(() => history.back());
      await page.waitForURL(/\/projects\/api$/);
    },
  },
  {
    name: 'quick: renaming from it happens in the list, and what is thrown away closes it', at: API, on: desktop,
    async run(page) {
      await look(page, 'README.md');
      await page.keyboard.press('F2');
      await gone(page);
      await page.getByRole('textbox', { name: 'Name' }).waitFor();
      await page.keyboard.type('rules');
      await page.keyboard.press('Enter');
      await look(page, 'rules.md');
      await page.keyboard.press('Backspace');
      await gone(page);
      await row(page, 'rules.md').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'quick: the keys stay inside of it', at: API, on: desktop,
    async run(page) {
      await look(page, 'contracts');
      for (let i = 0; i < 14; i += 1) {
        await page.keyboard.press('Tab');
        must(await page.evaluate(() => document.querySelector('.nb-quick')?.contains(document.activeElement) ?? false), `Tab ${i + 1} left it`);
      }
      for (let i = 0; i < 9; i += 1) await page.keyboard.press('Shift+Tab');
      must(await page.evaluate(() => document.querySelector('.nb-quick')?.contains(document.activeElement) ?? false), 'Shift+Tab left it');
    },
  },
  {
    name: 'quick: going through ten things quickly ends at the last one, and shows that one', at: '/at/photos/archive?as=rows', on: desktop,
    async run(page) {
      await page.locator('[role=rowgroup] [role=row]').first().click();
      await page.keyboard.press('Space');
      await quick(page).waitFor();
      for (let i = 0; i < 12; i += 1) await page.keyboard.press('ArrowDown');
      const name = await chosen(page);
      await called(page, name);
      await quick(page).getByRole('img', { name }).waitFor();
      same(await quick(page).locator('.nb-picture').count(), 1, 'pictures');
    },
  },
  {
    name: 'quick: on a phone it fills the screen, and a finger pulls it down', at: API, on: phone,
    async run(page) {
      await row(page, 'contracts').getByRole('button', { name: 'More for contracts' }).tap();
      await page.getByRole('menuitem', { name: 'Quick look' }).tap();
      await called(page, 'contracts');
      await page.waitForTimeout(500);
      const box = await boxOf(page, '.nb-quick');
      same([box.x, box.y, box.width, box.height], [0, 0, 390, 844], 'where it is');
      const client = await page.context().newCDPSession(page);
      const send = (type: 'touchStart' | 'touchMove' | 'touchEnd', y?: number) => client.send('Input.dispatchTouchEvent', { type, touchPoints: y === undefined ? [] : [{ x: 180, y }] });
      await send('touchStart', 200);
      for (let y = 220; y <= 480; y += 40) await send('touchMove', y);
      await send('touchEnd');
      await gone(page);
      same(at(page), API, 'the address');
      await row(page, 'README.md').waitFor();
    },
  },
];
