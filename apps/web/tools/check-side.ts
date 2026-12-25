// What stands under the apps in the sidebar: Pinned, in an order of one's own, and
// Recent.

import { type Check, desktop, menu, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

type Wire = { run: (op: string, input: unknown) => Promise<never>; other: (user: string, op: string, input: unknown) => Promise<never>; plug: (on: boolean) => void };
const run = <T>(page: Page, op: string, input: unknown = {}) => page.evaluate(([what, sent]) => (window as unknown as { wire: Wire }).wire.run(String(what), sent), [op, input] as const) as Promise<T>;
const other = (page: Page, user: string, op: string, input: unknown) => page.evaluate(([who, what, sent]) => (window as unknown as { wire: Wire }).wire.other(String(who), String(what), sent), [user, op, input] as const);
const group = (page: Page, name: string) => page.locator(`.nb-side-group:has(h2:text-is("${name}"))`);
const names = (page: Page, name: string) => group(page, name).locator('a.nb-place > span:not(.nb-face)').allInnerTexts();
const until = async (page: Page, name: string, wanted: readonly string[], why: string) => {
  let now: string[] = [];
  for (let i = 0; i < 60; i++) {
    now = await names(page, name);
    if (now.join() === wanted.join()) return;
    await page.waitForTimeout(50);
  }
  same(now, [...wanted], why);
};
const row = (name: string) => `[role=row]:has(b:text-is("${name}"))`;
const pins = { 'pins/launch': 1, 'pins/budget': 2, 'pins/scans': 3 };

export const SIDE: Check[] = [
  {
    name: 'side: pinning from a menu, on every device, and nothing is downloaded', at: '/at/projects/api', on: desktop,
    async run(page) {
      const kept = () => page.getByRole('link', { name: 'contracts' }).count();
      const before = await kept();
      await page.locator(row('contracts')).click({ button: 'right' });
      await page.getByRole('menuitemcheckbox', { name: 'Pin to sidebar' }).click();
      await until(page, 'Pinned', ['contracts'], 'pinned');
      same(await kept(), before + 1, 'and nowhere else, such as in Always synced');
      same(await run(page, 'get_choices'), { values: { 'pins/contracts': 1 }, defaults: {} }, 'what is kept');
      // Somewhere else on the same account.
      await run(page, 'set_choices', { values: { 'pins/readme': 0 } });
      await until(page, 'Pinned', ['README.md', 'contracts'], 'from another device');
      await group(page, 'Pinned').getByRole('link', { name: 'contracts' }).hover();
      await group(page, 'Pinned').getByRole('button', { name: 'More for contracts' }).click();
      same(await menu(page), ['Move up', 'Unpin'], 'the menu');
      await group(page, 'Pinned').getByRole('link', { name: 'contracts' }).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Unpin' }).click();
      await until(page, 'Pinned', ['README.md'], 'unpinned');
      await page.getByRole('button', { name: 'Undo' }).last().click();
      await until(page, 'Pinned', ['README.md', 'contracts'], 'back where it was');
    },
  },
  {
    name: 'side: an order by dragging, and by key', at: '/at/projects', on: desktop,
    async run(page) {
      await run(page, 'set_choices', { values: pins });
      await until(page, 'Pinned', ['launch', 'budget.md', 'scans'], 'at first');
      const at = page.url();
      const [first, last] = [group(page, 'Pinned').getByRole('link', { name: 'launch' }), group(page, 'Pinned').getByRole('link', { name: 'scans' })];
      const [from, to] = [await first.boundingBox(), await last.boundingBox()];
      must(from !== null && to !== null, 'nothing to drag');
      await page.mouse.move(from.x + 60, from.y + 16);
      await page.mouse.down();
      await page.mouse.move(from.x + 62, from.y + 40, { steps: 4 });
      await page.mouse.move(to.x + 62, to.y + 18, { steps: 6 });
      await page.mouse.up();
      await until(page, 'Pinned', ['budget.md', 'scans', 'launch'], 'after dragging');
      same(page.url(), at, 'dragging is not going there');
      same(Object.keys((await run<{ values: Record<string, number> }>(page, 'get_choices')).values).length, 3, 'choices');
      // The next press is a press again.
      const budget = group(page, 'Pinned').getByRole('link', { name: 'budget.md' });
      await budget.focus();
      await page.keyboard.press('Alt+ArrowDown');
      await until(page, 'Pinned', ['scans', 'budget.md', 'launch'], 'after Alt and an arrow');
      same(await page.evaluate(() => document.activeElement?.textContent), 'budget.md', 'the keyboard stays on it');
      await page.getByRole('status').getByText('budget.md is 2 of 3').waitFor({ state: 'attached' });
      await page.keyboard.press('Alt+ArrowDown');
      await page.keyboard.press('Alt+ArrowDown');
      await until(page, 'Pinned', ['scans', 'launch', 'budget.md'], 'no further than the end');
      same(page.url(), at, 'the same keys do nothing to the page');
      await page.keyboard.press('Enter');
      await page.getByRole('heading', { name: 'budget.md', level: 1, exact: true }).waitFor();
      same(await budget.getAttribute('aria-current'), 'page', 'marked');
    },
  },
  {
    name: 'side: recent has five, the latest first, and none twice', at: '/at/projects/api', on: desktop,
    async run(page) {
      for (const [to, name] of [['/node/scans', 'scans'], ['/node/budget', 'budget.md'], ['/node/readme', 'README.md']] as const) {
        await page.evaluate((address) => { history.pushState({}, '', address); dispatchEvent(new PopStateEvent('popstate')); }, to);
        await page.getByRole('heading', { name, level: 1, exact: true }).waitFor();
        await page.waitForTimeout(900);
      }
      // `api` only led to README.md.
      const now = await names(page, 'Recent');
      same(now.slice(0, 3), ['README.md', 'budget.md', 'scans'], 'the latest');
      same(now.length, 5, 'how many');
      await group(page, 'Recent').getByRole('button', { name: 'Show more' }).click();
      const more = await names(page, 'Recent');
      must(more.length > 5 && more.length <= 20 && new Set(more).size === more.length, `after Show more: ${more.join()}`);
      await group(page, 'Recent').getByRole('button', { name: 'Show fewer' }).click();
      same((await names(page, 'Recent')).length, 5, 'after Show fewer');
      // What is pinned from here is not in both.
      await group(page, 'Recent').getByRole('link', { name: 'scans' }).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Pin', exact: true }).click();
      await until(page, 'Pinned', ['scans'], 'pinned');
      must(!(await names(page, 'Recent')).includes('scans'), 'it is still in Recent');
    },
  },
  {
    name: 'side: a channel and a calendar count when they are opened in their app, and a message does not', at: '/apps/chat/harbor', on: desktop,
    async run(page) {
      await page.getByRole('heading', { name: 'harbor' }).first().waitFor();
      await group(page, 'Recent').getByRole('link', { name: 'harbor', exact: true }).waitFor();
      const before = await names(page, 'Recent');
      same(before[0], 'harbor', 'the channel');
      await page.evaluate(() => { history.pushState({}, '', '/apps/calendar'); dispatchEvent(new PopStateEvent('popstate')); });
      await page.getByRole('button', { name: /^Launch call/ }).first().click();
      await page.waitForTimeout(900);
      same((await names(page, 'Recent')).slice(0, 2), ['launch', 'harbor'], 'the calendar of an event');
      must(!(await names(page, 'Recent')).some((one) => one.startsWith('Launch call')), 'the event is in there');
    },
  },
  {
    name: 'side: a conversation has the names of the others, and two with the same name say where they are', at: '/apps/chat', on: desktop,
    async run(page) {
      // Dana began it, and called it "Sam, Lee". Sam is the one who looks.
      await page.getByRole('treegrid', { name: 'Conversations' }).locator(row('Dana, Lee')).click();
      await group(page, 'Recent').getByRole('link', { name: 'Dana, Lee', exact: true }).waitFor();
      same((await names(page, 'Recent'))[0], 'Dana, Lee', 'the latest');
      must(!(await page.locator('.nb-side').innerText()).includes('Sam, Lee'), 'it has the name of its node');
      await run(page, 'set_choices', { values: { 'pins/harbor': 1, 'pins/crew': 2, 'pins/d-dana': 3 } });
      await until(page, 'Pinned', ['harbor', 'crew', 'Dana'], 'pinned');
      await other(page, 'dana', 'move', { ref: 'node:crew', name: 'harbor' });
      await until(page, 'Pinned', ['harbor / harbor', 'projects / harbor', 'Dana'], 'with the same name');
    },
  },
  {
    name: 'side: names follow, and what is closed is gone without a trace', at: '/at/projects', on: desktop,
    async run(page) {
      await run(page, 'set_choices', { values: { 'pins/launch': 1, 'pins/summer': 2, 'pins/scans': 3 } });
      await until(page, 'Pinned', ['launch', 'summer 2026', 'scans'], 'at first');
      await other(page, 'dana', 'move', { ref: 'node:summer', name: 'regatta' });
      await until(page, 'Pinned', ['launch', 'regatta', 'scans'], 'another name');
      await other(page, 'dana', 'limit', { ref: 'node:photos', on: true });
      await until(page, 'Pinned', ['launch', 'scans'], 'closed');
      must(!(await page.locator('.nb-side').innerText()).includes('regatta'), 'its name is still there');
      // It moves among those that are there, and the closed one keeps its place.
      await group(page, 'Pinned').getByRole('link', { name: 'scans' }).focus();
      await page.keyboard.press('Alt+ArrowUp');
      await until(page, 'Pinned', ['scans', 'launch'], 'moved');
      await other(page, 'dana', 'limit', { ref: 'node:photos', on: false });
      await until(page, 'Pinned', ['scans', 'launch', 'regatta'], 'opened again');
    },
  },
  {
    name: 'side: pinned without a connection, and there after it', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.evaluate(() => (window as unknown as { wire: Wire }).wire.plug(false));
      await page.getByText('No connection.').first().waitFor();
      await page.locator(row('contracts')).click({ button: 'right' });
      await page.getByRole('menuitemcheckbox', { name: 'Pin to sidebar' }).click();
      await until(page, 'Pinned', ['contracts'], 'at once');
      await page.evaluate(() => (window as unknown as { wire: Wire }).wire.plug(true));
      for (let i = 0; i < 40 && Object.keys((await run<{ values: object }>(page, 'get_choices')).values).length === 0; i++) await page.waitForTimeout(50);
      same((await run<{ values: object }>(page, 'get_choices')).values, { 'pins/contracts': 1 }, 'on the server');
      same(await names(page, 'Pinned'), ['contracts'], 'still there');
    },
  },
  {
    name: 'side: a phone has neither, and an app for one job neither', at: '/at/projects/api', on: phone,
    async run(page) {
      await page.locator(row('contracts')).getByRole('button', { name: 'More' }).tap();
      must(!(await menu(page)).some((one) => /pin/i.test(one)), 'it can be pinned to a sidebar that is not there');
      await page.setViewportSize(desktop.viewport ?? { width: 1440, height: 900 });
      await page.goto(new URL('/?only=chat', page.url()).href);
      await page.locator('.nb-side').getByRole('link', { name: 'Chat' }).waitFor();
      same(await group(page, 'Recent').count() + await group(page, 'Pinned').count(), 0, 'in the app for chat');
    },
  },
];
