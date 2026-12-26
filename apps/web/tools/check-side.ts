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

/** An app in the sidebar, and what has opened up below it. */
const app = (page: Page, name: string) => page.locator('.nb-side').getByRole('link', { name: new RegExp(`^${name}( \\d+)?$`) }).first();
const below = (page: Page, name: string) => page.locator(`.nb-fold[data-open][aria-label="${name}"]`);
const insideOf = (page: Page, name: string) => below(page, name).locator('a.nb-place > span:not(.nb-face, .nb-count)').allInnerTexts();
const opens = async (page: Page, name: string, wanted: readonly string[], why: string) => {
  let now: string[] = [];
  for (let i = 0; i < 100; i++) {
    now = await insideOf(page, name);
    if (now.join() === wanted.join()) return;
    await page.waitForTimeout(50);
  }
  same(now, [...wanted], why);
};
const marked = (page: Page) => page.locator('.nb-side a[aria-current]').evaluateAll((all) => all.map((one) => `${one.querySelector('span:not(.nb-face)')?.textContent}: ${one.getAttribute('aria-current')}`));
const where = (page: Page) => page.evaluate(() => decodeURIComponent(location.pathname + location.search));
const events = (page: Page) => page.locator('.cal-event[data-uid]').evaluateAll((all) => [...new Set(all.map((one) => (one.getAttribute('aria-label') ?? '').split(',')[0] ?? ''))]);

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
    name: 'side: Calendar opens up, goes to one, and back to all of them in the same week', at: '/apps/notes', on: desktop,
    async run(page) {
      await app(page, 'Calendar').waitFor();
      same(await page.locator('.nb-fold[data-open]').count(), 0, 'open before anybody was there');
      same(await app(page, 'Calendar').getAttribute('aria-expanded'), 'false', 'and it says so');
      same(await app(page, 'Notes').getAttribute('aria-expanded'), null, 'Notes does not open up');
      await app(page, 'Calendar').click();
      await opens(page, 'Calendar', ['boats', 'home', 'launch'], 'every calendar');
      same(await marked(page), ['Calendar: page'], 'all of them together');
      same(await app(page, 'Calendar').getAttribute('aria-expanded'), 'true', 'open');
      await page.locator('.cal-event[aria-label^="Check the engines,"]').first().waitFor();
      const drawn = (await page.locator('.cal-event[aria-label^="Check the engines,"], .cal-event[aria-label^="Lunch with Dana,"]').evaluateAll((all) => all.map((one) => one.getAttribute('data-tint') ?? one.outerHTML.match(/--tint-(\w+)/)?.[1] ?? '')));
      const shown = await page.locator('.nb-fold[data-open] .nb-swatch').evaluateAll((all) => all.map((one) => one.getAttribute('style') ?? ''));
      must(shown.length === 3 && shown.slice(0, 2).every((one, i) => drawn[i] !== '' && one.includes(`--tint-${drawn[i]}`)), `the colors of the events: ${shown.join()} for ${drawn.join()}`);
      await page.getByRole('button', { name: 'After', exact: true }).click();
      await page.waitForURL(/2026-12-28/);
      await below(page, 'Calendar').getByRole('link', { name: 'home' }).click();
      await page.waitForURL(/open=/);
      same(await where(page), '/apps/calendar/week/2026-12-28?open=node:home', 'the same week');
      same((await marked(page)).slice(0, 2), ['Calendar: true', 'home: page'], 'both say where somebody is');
      await page.getByRole('button', { name: 'Before', exact: true }).click();
      await page.waitForURL(/2026-12-21/);
      for (let i = 0; i < 60 && (await events(page)).includes('Standup'); i++) await page.waitForTimeout(50);
      const alone = await events(page);
      must(alone.includes('Lunch with Dana') && !alone.includes('Standup') && !alone.includes('Check the engines'), `only what is in it: ${alone.join()}`);
      must((await where(page)).endsWith('?open=node:home'), 'the next week left it');
      await app(page, 'Calendar').click();
      await page.locator('.cal-event[aria-label^="Check the engines,"]').first().waitFor();
      same(await where(page), '/apps/calendar/week/2026-12-21', 'all of them, where they were');
      same(await marked(page), ['Calendar: page'], 'the app alone again');
      // One that somebody hid among the others is there when they ask for it.
      await page.getByRole('group', { name: 'Calendars' }).getByRole('button', { name: 'home' }).click();
      for (let i = 0; i < 60 && (await events(page)).includes('Lunch with Dana'); i++) await page.waitForTimeout(50);
      must(!(await events(page)).includes('Lunch with Dana'), 'it was not hidden');
      await below(page, 'Calendar').getByRole('link', { name: 'home' }).click();
      await page.locator('.cal-event[aria-label^="Lunch with Dana,"]').first().waitFor();
    },
  },
  {
    name: 'side: one app is open at a time, and what closed is gone', at: '/apps/calendar', on: desktop,
    async run(page) {
      await opens(page, 'Calendar', ['boats', 'home', 'launch'], 'at first');
      await app(page, 'Mail').click();
      await opens(page, 'Mail', ['mail', 'support'], 'the inboxes');
      same(await below(page, 'Mail').locator('.nb-count').allInnerTexts(), ['1', '3'], 'with what is unread');
      const calendars = page.locator('.nb-fold[aria-label="Calendar"]');
      must(await calendars.evaluate((one) => (one as HTMLElement).inert), 'the keyboard still gets into what has closed');
      for (let i = 0; i < 60 && (await calendars.locator('.nb-place').count()) > 0; i++) await page.waitForTimeout(50);
      same(await calendars.locator('.nb-place').count(), 0, 'its names are still on the page');
      same(await calendars.evaluate((one) => one.getBoundingClientRect().height), 0, 'its room');
      await below(page, 'Mail').getByRole('link', { name: 'support' }).click();
      await page.waitForURL(/open=node%3Asupport/);
      await page.getByRole('tab', { name: 'More' }).click();
      await page.getByRole('menuitem', { name: 'Sent' }).click();
      await page.waitForURL(/\/sent\?/);
      await below(page, 'Mail').getByRole('link', { name: 'mail' }).click();
      await page.waitForURL(/sams-mail/);
      same(await where(page), '/apps/mail/sent?open=node:sams-mail', 'sent mail of the other one');
      await page.goBack();
      await page.waitForURL(/open=node%3Asupport/);
      same((await marked(page)).slice(0, 2), ['Mail: true', 'support: page'], 'Back leads to the one before');
      await app(page, 'Chat').click();
      for (let i = 0; i < 60 && (await page.locator('.nb-fold .nb-place').count()) > 0; i++) await page.waitForTimeout(50);
      same(await page.locator('.nb-fold .nb-place').count(), 0, 'Chat has a list of its own');
    },
  },
  {
    name: 'side: more than five calendars wait behind Show more, and one alone does not open up', at: '/apps/calendar', on: desktop,
    async run(page) {
      await opens(page, 'Calendar', ['boats', 'home', 'launch'], 'at first');
      for (const name of ['tide 1', 'tide 2', 'tide 3', 'tide 10']) await run(page, 'create', { in: 'node:sam', name, kind: 'calendar' });
      const first = ['boats', 'home', 'launch', 'tide 1', 'tide 2'];
      await opens(page, 'Calendar', first, 'five of them, without looking again');
      const more = below(page, 'Calendar').getByRole('button', { name: 'Show more' });
      await more.click();
      const visible = async (many: number, when: string) => { for (let i = 0; i < 60; i++) { if (await below(page, 'Calendar').locator('a.nb-place').evaluateAll((all) => all.filter((one) => !one.closest('[inert]')).length) === many) return; await page.waitForTimeout(50); } must(false, `${many} are not there ${when}`); };
      await visible(7, 'after Show more');
      await below(page, 'Calendar').getByRole('link', { name: 'tide 10' }).click();
      await page.waitForURL(/open=/);
      await below(page, 'Calendar').getByRole('button', { name: 'Show fewer' }).click();
      await visible(5, 'after Show fewer');
      // A link to the seventh shows where that is.
      const at = page.url();
      await app(page, 'Mail').click();
      await opens(page, 'Mail', ['mail', 'support'], 'somewhere else');
      await page.evaluate((to) => { history.pushState({}, '', to); dispatchEvent(new PopStateEvent('popstate')); }, at);
      await visible(7, 'where the link leads');
      const gone = (await run<{ items: { ref: string; name: string; kind: string }[] }>(page, 'find', { shape: 'events' })).items.filter((one) => one.kind === 'calendar' && one.name !== 'home');
      for (const { ref } of gone) await run(page, 'trash', { ref });
      for (let i = 0; i < 60 && (await page.locator('.nb-fold .nb-place').count()) > 0; i++) await page.waitForTimeout(50);
      same(await page.locator('.nb-fold .nb-place').count(), 0, 'there is nothing to choose');
      same(await app(page, 'Calendar').getAttribute('aria-expanded'), null, 'and it does not say that it opens');
    },
  },
  {
    name: 'side: arrows go through the places, into an app and out again', at: '/apps/notes', on: desktop,
    async run(page) {
      const focus = () => page.evaluate(() => document.activeElement?.querySelector('span:not(.nb-face)')?.textContent ?? '');
      await app(page, 'Notes').focus();
      await page.keyboard.press('ArrowDown');
      same(await focus(), 'Mail', 'down');
      await page.keyboard.press('ArrowRight');
      await opens(page, 'Mail', ['mail', 'support'], 'right opens it');
      same(await focus(), 'Mail', 'and stays there');
      await page.keyboard.press('ArrowRight');
      same(await focus(), 'mail', 'right again goes in');
      await page.keyboard.press('ArrowDown');
      same(await focus(), 'support', 'the next inbox');
      await page.keyboard.press('ArrowDown');
      same(await focus(), 'Calendar', 'and out at the end');
      await page.keyboard.press('ArrowUp');
      await page.keyboard.press('Enter');
      await page.waitForURL(/open=node%3Asupport/);
      same(await focus(), 'support', 'the keyboard stays where it was');
      await page.keyboard.press('ArrowLeft');
      same(await focus(), 'Mail', 'left goes to the app');
      await page.keyboard.press('Enter');
      await page.waitForURL((to) => !to.search.includes('open'));
      // The page has the same keys.
      await app(page, 'Calendar').focus();
      await page.keyboard.press('Enter');
      await opens(page, 'Calendar', ['boats', 'home', 'launch'], 'Calendar');
      const at = page.url();
      await app(page, 'Calendar').focus();
      await page.keyboard.press('ArrowRight');
      same(page.url(), at, 'the week stays');
    },
  },
  {
    name: 'side: one below an app has the menu of a node, gets its name there, and leaves when it is removed', at: '/apps/calendar?open=node:home', on: desktop,
    async run(page) {
      await opens(page, 'Calendar', ['boats', 'home', 'launch'], 'at first');
      await below(page, 'Calendar').getByRole('link', { name: 'home' }).click({ button: 'right' });
      const all = await menu(page);
      for (const one of ['Share', 'Pin to sidebar', 'Rename', 'Move to trash']) must(all.includes(one), `no ${one}: ${all.join()}`);
      await below(page, 'Calendar').getByRole('link', { name: 'home' }).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Rename' }).click();
      await page.keyboard.type('at home');
      await page.keyboard.press('Enter');
      await opens(page, 'Calendar', ['at home', 'boats', 'launch'], 'renamed');
      await below(page, 'Calendar').getByRole('link', { name: 'at home' }).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Move to trash' }).click();
      await opens(page, 'Calendar', ['boats', 'launch'], 'without it');
      await page.waitForURL((to) => to.pathname.startsWith('/apps/calendar') && !to.search.includes('open'));
      await page.getByRole('button', { name: 'Undo' }).last().click();
      await opens(page, 'Calendar', ['at home', 'boats', 'launch'], 'back again');
    },
  },
  {
    name: 'side: Tables shows those of lately, in the app, and they keep their places', at: '/apps/tables', on: desktop,
    async run(page) {
      const table = (name: string) => page.locator('.nb-main').getByRole('link', { name: new RegExp(`^${name}`) });
      await table('new table').first().waitFor();
      same(await page.locator('.nb-fold[data-open]').count(), 0, 'nobody was at one lately');
      const names: string[] = [];
      for (const name of ['new table', 'launch tasks']) {
        await app(page, 'Tables').click();
        await table(name).first().click();
        await page.waitForURL(/\/apps\/tables\?open=/);
        names.unshift(name);
        await opens(page, 'Tables', names, 'the latest first');
      }
      same((await marked(page)).slice(0, 2), ['Tables: true', 'launch tasks: page'], 'where somebody is');
      await below(page, 'Tables').getByRole('link', { name: 'new table' }).click();
      await page.getByRole('heading', { name: 'new table', level: 1, exact: true }).waitFor();
      await page.waitForTimeout(1000);
      same(await insideOf(page, 'Tables'), names, 'nothing jumps under the mouse');
    },
  },
  {
    name: 'side: an app for one job has its own things below its name', at: '/apps/calendar?only=calendar', on: desktop,
    async run(page) {
      const places = page.locator('.nb-side-list .nb-side-group').first().locator('a.nb-place');
      for (let i = 0; i < 100 && (await places.count()) < 3; i++) await page.waitForTimeout(50);
      same(await places.allInnerTexts(), ['boats', 'home', 'launch'], 'the calendars');
      same(await page.locator('.nb-fold').count(), 0, 'nothing to open or close');
      await places.nth(1).click();
      await page.waitForURL(/open=node%3Ahome/);
      same(await marked(page), ['home: page'], 'the one somebody is at');
      await page.locator('.nb-side-top').getByRole('link', { name: 'Calendar' }).click();
      await page.waitForURL((to) => !to.search.includes('open'));
      same(await marked(page), ['Calendar: page'], 'all of them');
      await page.locator('.nb-panel').getByRole('button', { name: 'launch' }).waitFor();
      const chips = await page.locator('.nb-panel').getByRole('group', { name: 'Calendars' }).getByRole('button').allInnerTexts();
      same(chips.slice(0, 3), ['boats', 'home', 'launch'], 'in the same order beside the calendar');
    },
  },
  {
    name: 'side: nothing is asked for apps that nobody opened, and one asks no question of its own', at: '/apps/notes', on: desktop,
    async run(page) {
      await app(page, 'Calendar').waitFor();
      await page.waitForTimeout(600);
      const asked = () => page.evaluate(() => (window as unknown as { asked: string[] }).asked);
      await page.evaluate(() => {
        const { wire } = window as unknown as { wire: { run: (op: string, input: unknown, options?: unknown) => Promise<unknown> } };
        const all: string[] = [];
        const was = wire.run.bind(wire);
        Object.assign(window, { asked: all });
        wire.run = (op, input, options) => { all.push(`${op} ${JSON.stringify(input)}`); return was(op, input, options); };
      });
      await app(page, 'Calendar').click();
      await opens(page, 'Calendar', ['boats', 'home', 'launch'], 'open');
      await page.waitForTimeout(600);
      const finds = (await asked()).filter((one) => one.startsWith('find '));
      same(finds.filter((one) => one === 'find {"shape":"events"}').length, 1, `once, for the app and the sidebar: ${finds.join(' ')}`);
      must(!(await asked()).some((one) => one.startsWith('get_status') || one.startsWith('suggest {"text":"","what":"nodes","kinds"')), 'more than the app asks');
    },
  },
  {
    name: 'side: nothing moves for somebody who does not want that', at: '/apps/notes', on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      await app(page, 'Calendar').click();
      await opens(page, 'Calendar', ['boats', 'home', 'launch'], 'open');
      same(await page.evaluate(() => document.getAnimations().filter((one) => ((one.effect as KeyframeEffect).target as Element | null)?.closest('.nb-left')).length), 0, 'moving');
      await app(page, 'Mail').click();
      await opens(page, 'Mail', ['mail', 'support'], 'the next one');
      same(await page.locator('.nb-fold[aria-label="Calendar"] .nb-place').count(), 0, 'closed at once');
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
