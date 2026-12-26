// The apps for one job. On a phone they have no bar of tabs, and what that led to
// is still there. Their bell, their search and their trash are about them alone.

import { boxOf, type Check, desktop, menu, must, phone, same, touch } from '@node-black/ui/testing';
import type { Page } from 'playwright';

type Hooks = { wire: { run: (op: string, input: unknown) => Promise<unknown>; other: (...all: unknown[]) => Promise<unknown> }; go: (to: string) => void; isBehind: () => boolean; left?: string; badge?: number };
interface Told { id: string; kind: string | null; what: string; seen: boolean }
const run = <T>(page: Page, op: string, input: unknown) => page.evaluate(([what, sent]) => (window as unknown as Hooks).wire.run(what, sent), [op, input] as const) as Promise<T>;
const unseen = async (page: Page, kinds?: string[]) => (await run<{ items: Told[] }>(page, 'notices', { unseen: true, ...(kinds && { kinds }) })).items;
const to = (page: Page, address: string) => page.evaluate((at) => (window as unknown as Hooks).go(at), address);
const path = (page: Page) => new URL(page.url()).pathname;
const title = (page: Page, name: string) => page.getByRole('heading', { name, level: 1, exact: true }).waitFor();
const corner = (page: Page) => page.locator('.nb-corner');
const bell = (page: Page) => corner(page).getByRole('link', { name: /^Notices/ });
const arrow = (page: Page) => page.locator('.nb-back:visible');
const isFirst = async (page: Page) => must(!(await page.evaluate(() => (window as unknown as Hooks).isBehind())), 'there is something behind the first page');
const until = async (page: Page, test: () => Promise<boolean>, why: string) => {
  for (let i = 0; i < 60; i += 1) {
    if (await test()) return;
    await page.waitForTimeout(100);
  }
  must(false, why);
};
const shows = (page: Page, those: { with: readonly string[]; without?: readonly string[] }) => page.waitForFunction(([yes, no]) => {
  const names = [...document.querySelectorAll('[aria-label=Results] b')].map((one) => one.textContent);
  return yes.every((one) => names.includes(one)) && !no.some((one) => names.includes(one));
}, [those.with, those.without ?? []] as const);

const APPS = [
  { only: 'chat', title: 'Chat', own: ['channel', 'direct'], adds: 'New' },
  { only: 'calendar', title: 'December', own: ['calendar'], adds: 'New event' },
  { only: 'mail', title: 'Inbox', own: ['inbox'], adds: 'Write' },
  { only: 'notes', title: 'Notes', own: ['note'], adds: 'New note' },
  { only: 'code', title: 'Code', own: ['repository'], adds: undefined },
  { only: 'tables', title: 'Tables', own: ['table'], adds: 'New' },
] as const;

export const ALONE: Check[] = [
  ...APPS.map(({ only, title: name, own, adds }): Check => ({
    name: `alone: ${only} has no tabs, and everything they led to`, at: `/?only=${only}&told`, on: phone,
    async run(page) {
      await title(page, name);
      same(await page.locator('.nb-tabbar').count(), 0, 'bars of tabs');
      await corner(page).waitFor();
      // Searching stands there too, or the list has a field for it.
      must(await corner(page).getByRole('link', { name: /^Search/ }).count() + await page.getByRole('searchbox').count() === 1, 'there is not one way to search');
      same(await page.locator('.nb-float').count(), adds ? 1 : 0, 'the button for a new one');
      if (adds) await page.locator('.nb-float').getByRole('button', { name: adds }).waitFor();

      const count = (await unseen(page, [...own])).length;
      await until(page, async () => (await bell(page).getAttribute('aria-label')) === (count > 0 ? `Notices, ${count} new` : 'Notices'), `the bell does not say ${count}`);
      await bell(page).tap();
      await title(page, 'Notices');
      await arrow(page).tap();
      await title(page, name);
      for (const [entry, page1] of [['Your avatar', /^\/tidewater\/avatars\/sam/], ['Trash', /^\/trash$/]] as const) {
        await corner(page).getByRole('button', { name: 'Sam' }).tap();
        await page.getByRole('menuitem', { name: entry }).click();
        await until(page, async () => page1.test(path(page)), `${entry} does not open`);
        await arrow(page).tap();
        await title(page, name);
        await corner(page).waitFor();
      }
    },
  })),
  {
    name: 'alone: what Calendar shows and marks leaves the mention in Chat unread', at: '/?only=calendar&told&app', on: phone,
    async run(page) {
      const before = await unseen(page);
      const chat = await unseen(page, ['channel', 'direct']);
      const others = before.filter((one) => one.kind !== 'calendar');
      must(chat.length === 1 && others.length > 1 && before.length > others.length, `not enough is waiting: ${JSON.stringify(before)}`);
      await bell(page).waitFor();
      await until(page, () => page.evaluate(() => (window as unknown as Hooks).badge === 1), 'the number on the icon');
      // Searching here finds events, and nothing that was said about the harbor.
      await corner(page).getByRole('link', { name: 'Search Calendar' }).tap();
      await page.getByRole('searchbox', { name: 'Search in Calendar' }).fill('launch');
      await shows(page, { with: ['Launch call'], without: ['launch brief.md', 'launch tasks'] });
      await arrow(page).tap();
      await bell(page).tap();
      const rows = page.getByRole('treegrid', { name: 'Notices' }).locator('[role=row]');
      await rows.first().waitFor();
      same((await rows.locator('b').allInnerTexts()), ['Dana commented on Launch call'], 'the notices of Calendar');
      await page.getByRole('button', { name: 'Mark all as seen' }).tap();
      await until(page, async () => (await unseen(page, ['calendar'])).length === 0, 'its own are not seen');
      same((await unseen(page)).map((one) => one.id), others.map((one) => one.id), 'what is left for the others');
      same((await unseen(page, ['channel', 'direct'])).length, 1, 'the mention in Chat');
      same((await run<{ unseen: number }>(page, 'me', {})).unseen, others.length, 'what the main app counts');
      await until(page, () => page.evaluate(() => (window as unknown as Hooks).badge === 0), 'the number stays on the icon');
    },
  },
  {
    name: 'alone: a comment on an event is told by Calendar, and opens at the event', at: '/?only=calendar&told', on: phone,
    async run(page) {
      await page.evaluate(() => (window as unknown as Hooks).wire.other('dana', 'comment', { ref: 'node:launch#event/call', text: 'Do we need the projector?' }));
      await bell(page).tap();
      await page.getByText('Dana commented on Launch call').tap();
      const panel = page.getByRole('dialog', { name: 'Event' });
      await panel.getByText('Do we need the projector?').waitFor();
    },
  },
  {
    name: 'alone: looking everywhere is a choice, and opens in the app for it', at: '/?only=chat&app&beside-us=calendar+main', on: phone,
    async run(page) {
      await corner(page).getByRole('link', { name: 'Search Chat' }).tap();
      const field = page.getByRole('searchbox');
      await field.fill('harbor');
      await shows(page, { with: ['harbor'], without: ['Demo for the harbor', 'harbor at dusk.png'] });
      await page.getByRole('button', { name: 'Look everywhere' }).tap();
      await title(page, 'Search everywhere');
      await shows(page, { with: ['harbor', 'Demo for the harbor', 'harbor at dusk.png'] });
      const left = () => page.evaluate(() => (window as unknown as Hooks).left);
      const line = (ref: string) => page.locator(`[data-id="${ref}"] .nb-found-main`);
      await line('node:launch#event/demo').tap();
      await until(page, async () => (await left())?.startsWith('calendar /node/launch%23event/demo') === true, 'it is not in Calendar');
      // There is no app for files, so that is for the one with everything.
      await line('node:hero').tap();
      await until(page, async () => (await left())?.startsWith('main /node/hero') === true, 'it is not in the main app');
      same(path(page), '/search', 'this app went along');
      // Nobody copies an address that only we understand.
      must(!(await line('node:launch#event/demo').getAttribute('href'))?.startsWith('/in/'), 'the link is one of ours');
      // What is its own opens here, and the arrow leads back to the results.
      await line('node:harbor').tap();
      await until(page, async () => path(page) === '/apps/chat/harbor', 'the channel is not open');
      await arrow(page).tap();
      await title(page, 'Search everywhere');
      await arrow(page).tap();
      await title(page, 'Search Chat');
      await arrow(page).tap();
      await title(page, 'Chat');
      await isFirst(page);
    },
  },
  {
    name: 'alone: without another app, what is found everywhere opens right here', at: '/?only=chat&app&beside-us=none', on: phone,
    async run(page) {
      await to(page, '/search?q=dusk&everywhere');
      await page.getByRole('link', { name: /harbor at dusk\.png/ }).first().tap();
      await until(page, async () => path(page).endsWith('/harbor%20at%20dusk.png'), 'it did not open');
      await arrow(page).tap();
      await title(page, 'Search everywhere');
    },
  },
  {
    name: 'alone: a list with its own field looks everywhere too', at: '/?only=notes', on: phone,
    async run(page) {
      await page.getByRole('searchbox', { name: 'Search notes' }).fill('launch');
      await page.getByRole('button', { name: 'Look everywhere' }).tap();
      await title(page, 'Search everywhere');
      same(await page.getByRole('searchbox').inputValue(), 'launch', 'what was typed');
      await shows(page, { with: ['Launch call'] });
      await arrow(page).tap();
      await title(page, 'Notes');
      await page.getByRole('searchbox', { name: 'Search notes' }).fill('qqqq');
      await page.getByText('Nothing found').waitFor();
      await page.getByRole('button', { name: 'Look everywhere' }).waitFor();
    },
  },
  {
    name: 'alone: the arrow goes to the list, however much was opened since', at: '/?only=chat', on: phone,
    async run(page) {
      await page.locator('[role=row]:has(b:text-is("harbor"))').tap();
      await until(page, async () => path(page) === '/apps/chat/harbor', 'harbor is not open');
      await to(page, '/apps/chat/general');
      await to(page, '/apps/chat/weather');
      await page.getByRole('link', { name: 'Back to Chat' }).tap();
      await title(page, 'Chat');
      await corner(page).waitFor();
      await isFirst(page);
    },
  },
  {
    name: 'alone: a notice that opens the app leaves the list behind it', at: '/?only=chat', on: phone,
    async run(page) {
      // What the shell does before there is a page: the start, and then the link.
      await to(page, '/node/harbor%23message/m5');
      await until(page, async () => path(page) === '/apps/chat/harbor/m5', 'the message is not open');
      await page.getByRole('link', { name: 'Back to Chat' }).tap();
      await title(page, 'Chat');
      await isFirst(page);
      // One about something that is gone says so, and there is a way on.
      await to(page, '/node/no-such-thing');
      await page.getByRole('button', { name: 'Go to Chat' }).tap();
      await title(page, 'Chat');
    },
  },
  ...([['chat', '/apps/chat?new', 'dialog'], ['calendar', '/apps/calendar?new', 'dialog'], ['mail', '/apps/mail?new', 'textbox'], ['notes', '/apps/notes?new', 'textbox']] as const).map(([only, address, role]): Check => ({
    name: `alone: adding from the icon of ${only} works from the start`, at: `/?only=${only}`, on: phone,
    async run(page) {
      await to(page, address);
      await page.getByRole(role).first().waitFor();
      must(!page.url().includes('new=') && !/[?&]new(&|$)/.test(page.url()) || only === 'notes', 'it would begin again');
    },
  })),
  {
    name: 'alone: pulling the list looks again, and scrolling does not', at: '/?only=chat', on: phone,
    async run(page) {
      await page.locator('[role=row]').first().waitFor();
      await page.waitForTimeout(400);
      await page.evaluate(() => {
        const all = window as unknown as Hooks & { asks: number };
        all.asks = 0;
        const { run: before } = all.wire;
        all.wire.run = (op, input) => { all.asks += op === 'find' ? 1 : 0; return before.call(all.wire, op, input); };
      });
      const asks = () => page.evaluate(() => (window as unknown as { asks: number }).asks);
      const list = await boxOf(page, '[role=treegrid]');
      await touch(page, 160, list.y + 60, { dy: 40 });
      await page.waitForTimeout(300);
      same(await asks(), 0, 'after a short pull');
      await touch(page, 160, list.y + 60, { dy: 260 });
      await until(page, async () => (await asks()) >= 2, 'it did not look again');
      await page.locator('.nb-pull[data-state=still]').waitFor({ state: 'attached' });
      const after = await asks();
      await touch(page, 160, 600, { dy: -300 });
      await page.waitForTimeout(300);
      same(await asks(), after, 'after scrolling');
      must(path(page) === '/' || path(page) === '/apps/chat', 'pulling opened something');
    },
  },
  {
    name: 'alone: a finger to the side reads a channel, and goes to the next day', at: '/?only=chat', on: { ...phone, reducedMotion: 'reduce' },
    async run(page) {
      const general = page.locator('[role=row]:has(b:text-is("general"))');
      const box = await boxOf(page, '[role=row]:has(b:text-is("general"))');
      must(await general.locator('b').evaluate((el) => Number(getComputedStyle(el).fontWeight) >= 600), 'general has nothing new');
      await touch(page, box.x + 60, box.y + 20, { dx: 160 });
      await until(page, async () => general.locator('b').evaluate((el) => Number(getComputedStyle(el).fontWeight) < 600), 'it is still new');
      const weather = await boxOf(page, '[role=row]:has(b:text-is("weather"))');
      await touch(page, weather.x + 260, weather.y + 20, { dx: -160 });
      await page.getByText('You hear nothing of weather').waitFor();
      await page.goto(new URL('/?only=calendar', page.url()).href);
      await title(page, 'December');
      const days = await boxOf(page, '[role=treegrid]');
      await touch(page, 300, days.y + 80, { dx: -180 });
      await until(page, async () => path(page).endsWith('/day/2026-12-25'), 'it is not the next day');
      await touch(page, 100, days.y + 20, { dx: 180 });
      await until(page, async () => path(page).endsWith('/day/2026-12-24'), 'it is not the day before');
    },
  },
  {
    name: 'alone: the trash has what belongs to the app, and the rest is one press away', at: '/?only=notes', on: phone,
    async run(page) {
      await run(page, 'trash', { ref: 'node:brief' });
      await run(page, 'trash', { ref: 'node:hero' });
      await to(page, '/trash');
      await page.getByRole('treegrid', { name: 'Trash' }).getByText('launch brief.md').waitFor();
      same(await page.getByText('harbor at dusk.png').count(), 0, 'pictures in the trash of Notes');
      await page.getByRole('button', { name: 'Everything in the trash' }).tap();
      await page.getByText('harbor at dusk.png').waitFor();
    },
  },
  {
    name: 'alone: on a computer it keeps its sidebar, and the bell and the search are its own', at: '/?only=calendar&told', on: desktop,
    async run(page) {
      const side = page.locator('.nb-left');
      same(await side.locator('a > span:not(.nb-count, .nb-face)').allInnerTexts(), ['Calendar', 'boats', 'home', 'launch', 'Trash', 'Sam'], 'the sidebar');
      // What is in the app can be a lot, so it scrolls with the rest.
      same(await page.locator('.nb-side-top').getByRole('link').count(), 0, 'places that stand still');
      same(await side.getByRole('link', { name: /^Notices/ }).locator('.nb-count').innerText(), '1', 'its count');
      same(await page.locator('.nb-corner').count(), 0, 'the corner of a phone');
      await page.keyboard.press('ControlOrMeta+k');
      await page.getByRole('combobox').fill('launch');
      await page.getByRole('option', { name: /^Launch call/ }).first().waitFor();
      const lines = await page.getByRole('option').allInnerTexts();
      must(!lines.some((one) => one.includes('launch brief')), `it found something else: ${lines.join(', ')}`);
      await page.getByRole('option', { name: 'Look everywhere for "launch"' }).click();
      await title(page, 'Search everywhere');
      await shows(page, { with: ['launch brief.md'] });
    },
  },
  {
    name: 'alone: the main app has its tabs, and a bell about everything', at: '/?told', on: phone,
    async run(page) {
      await page.locator('.nb-tabbar').waitFor();
      same(await page.locator('.nb-tabbar a').count(), 5, 'tabs');
      same(await page.locator('.nb-corner, .nb-float').count(), 0, 'what belongs to the others');
      const all = await unseen(page);
      await page.locator('.nb-tabbar').getByRole('link', { name: 'Notices' }).tap();
      await page.getByRole('button', { name: 'Mark all as seen' }).tap();
      await until(page, async () => (await unseen(page)).length === 0, `${all.length} are still there`);
    },
  },
  {
    name: 'alone: holding a table offers what the tree would', at: '/?only=tables', on: phone,
    async run(page) {
      await page.getByRole('list', { name: 'Tables' }).getByRole('button', { name: 'More for launch tasks' }).tap();
      const all = await menu(page);
      must(all.includes('Rename') && all.includes('Move to trash'), `the menu has ${all.join(', ')}`);
    },
  },
];
