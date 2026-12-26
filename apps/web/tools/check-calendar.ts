// Uses the calendar the way a person would.

import { type Check, desktop, must, phone, rest, same, scrollFrames, touch } from '@node-black/ui/testing';
import type { Locator, Page } from 'playwright';

const WEEK = '/apps/calendar/week/2026-12-21';
const event = (page: Page, name: string): Locator => page.locator(`.cal-event[data-uid][aria-label^="${name},"]`);
/** What somebody who cannot see hears about each of them. */
const heard = async (page: Page, name: string): Promise<string[]> => (await event(page, name).evaluateAll((all) => all.map((one) => one.getAttribute('aria-label') ?? ''))).sort();
const middle = async (it: Locator) => {
  await it.waitFor({ state: 'attached' });
  await rest(it.page());
  // One that just got its real ID is drawn anew, and has no place for a moment.
  let box = await it.boundingBox();
  for (let i = 0; !box && i < 100; i += 1) {
    await it.page().waitForTimeout(50);
    box = await it.boundingBox();
  }
  if (!box) throw new Error('It is not there');
  return { x: box.x + box.width / 2, y: box.y + box.height / 2, box };
};
/** A place in the grid: a day of December and an hour. */
const at = async (page: Page, day: number, hour: number) => {
  const column = await page.locator(`.cal-column[aria-label="2026-12-${String(day).padStart(2, '0')}"]`).boundingBox();
  if (!column) throw new Error(`The ${day}th is not in sight`);
  return { x: column.x + column.width / 2, y: column.y + (column.height / 24) * hour };
};
const drag = async (page: Page, from: { x: number; y: number }, to: { x: number; y: number }) => {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2, { steps: 4 });
  await page.mouse.move(to.x, to.y, { steps: 4 });
  await page.mouse.up();
};
const pick = (page: Page, name: string) => page.getByRole('menuitem', { name }).click();
/** Waits until what is on screen is what it should be. A busy computer needs its
 * time. */
const until = async (page: Page, what: string, holds: () => Promise<boolean>) => {
  for (let i = 0; i < 200; i += 1) {
    if (await holds()) return;
    await page.waitForTimeout(50);
  }
  throw new Error(what);
};

/** The days on show, as the small month has them once all is drawn. */
const shows = (page: Page, days: string) => until(page, `${days} is not on show`, async () => (await page.locator('.nb-month [data-band]').evaluateAll((all) => all.map((one) => (one.firstChild?.textContent ?? '')).join(' '))) === days);

export const CALENDAR: Check[] = [
  {
    name: 'calendar: dragging moves an event, across days too, and undo puts it back', at: WEEK, on: desktop,
    async run(page) {
      const from = await middle(event(page, 'Launch call'));
      const to = await at(page, 25, 11.25);
      await drag(page, from, to);
      await until(page, 'it did not move', async () => (await heard(page, 'Launch call'))[0]?.includes('Friday 25 December, 11:00 to 11:30') ?? false);
      await page.getByRole('button', { name: 'Undo' }).last().click();
      await until(page, 'undo did not put it back', async () => (await heard(page, 'Launch call'))[0]?.includes('Thursday 24 December, 15:00 to 15:30') ?? false);
    },
  },
  {
    name: 'calendar: a new event takes its title right away', at: WEEK, on: desktop,
    async run(page) {
      await event(page, 'Launch call').waitFor();
      await drag(page, await at(page, 24, 17), await at(page, 24, 18));
      await page.getByRole('textbox', { name: 'Title' }).waitFor();
      // Typed without clicking anywhere. Its letters are also keys of this screen.
      await page.keyboard.type('Paint the oars');
      await page.keyboard.press('Enter');
      await until(page, 'it is not there', async () => (await heard(page, 'Paint the oars')).join().includes('Thursday 24 December, 17:00 to 18:00'));
    },
  },
  {
    name: 'calendar: stretching an event, and Escape while holding it', at: WEEK, on: desktop,
    async run(page) {
      const { box } = await middle(event(page, 'Lunch with Dana'));
      const edge = { x: box.x + box.width / 2, y: box.y + box.height - 3 };
      await drag(page, edge, { x: edge.x, y: (await at(page, 24, 14.5)).y });
      await until(page, 'it did not stretch', async () => (await heard(page, 'Lunch with Dana'))[0]?.includes('12:30 to 14:30') ?? false);
      const held = await middle(event(page, 'Lunch with Dana'));
      await page.mouse.move(held.x, held.y);
      await page.mouse.down();
      await page.mouse.move(held.x - 200, held.y + 60, { steps: 5 });
      await page.keyboard.press('Escape');
      await page.mouse.up();
      must((await heard(page, 'Lunch with Dana'))[0]?.includes('Thursday 24 December, 12:30 to 14:30') ?? false, 'Escape let it go somewhere else');
    },
  },
  {
    name: 'calendar: what was just made can be moved before the server knows it', at: WEEK, on: desktop,
    async run(page) {
      await event(page, 'Launch call').waitFor();
      // A server far away.
      await page.evaluate(() => {
        const { wire } = window as unknown as { wire: { run: (op: string, ...more: unknown[]) => Promise<unknown> } };
        const run = wire.run.bind(wire);
        wire.run = async (op, ...more) => { if (op === 'call') await new Promise((done) => setTimeout(done, 900)); return run(op, ...more); };
      });
      await drag(page, await at(page, 24, 17), await at(page, 24, 18));
      await page.getByRole('textbox', { name: 'Title' }).fill('Write the speech');
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await event(page, 'Write the speech').waitFor();
      const from = await middle(event(page, 'Write the speech'));
      await drag(page, from, { x: (await at(page, 25, 17)).x, y: from.y });
      await until(page, 'it did not move', async () => (await heard(page, 'Write the speech')).join().includes('Friday 25 December, 17:00 to 18:00'));
      same((await heard(page, 'Write the speech')).length, 1, 'how many there are');
    },
  },
  {
    name: 'calendar: a series asks how much of it moves', at: WEEK, on: desktop,
    async run(page) {
      const one = await middle(event(page, 'Standup').nth(3));
      const to = { x: one.x, y: one.y + (await at(page, 24, 10)).y - (await at(page, 24, 9)).y };
      await drag(page, one, to);
      await pick(page, 'This and later');
      await until(page, 'not the right ones moved', async () => {
        const at = (await heard(page, 'Standup')).map((text) => text.split(', ').slice(1, 3).join(' '));
        const early = ['Monday 21', 'Tuesday 22', 'Wednesday 23'].every((day) => at.includes(`${day} December 9:15 to 9:30`));
        return early && ['Thursday 24', 'Friday 25'].every((day) => at.includes(`${day} December 10:15 to 10:30`));
      });
      await drag(page, await middle(event(page, 'Standup').first()), await at(page, 21, 16));
      await page.keyboard.press('Escape');
      same((await heard(page, 'Standup')).filter((text) => text.includes('Monday'))[0]?.includes('9:15'), true, 'choosing nothing');
    },
  },
  {
    name: 'calendar: an event has its own menu, and a key removes it', at: WEEK, on: desktop,
    async run(page) {
      const own = 'Open, Copy link, Show in tree, Remove';
      const open = async () => (await page.getByRole('menuitem').allInnerTexts()).map((one) => one.split('\n')[0]).join(', ');
      await event(page, 'Launch call').click({ button: 'right' });
      await page.getByRole('menuitem').first().waitFor();
      same(await open(), own, 'right-click');
      await page.keyboard.press('Escape');
      await page.getByRole('menuitem').first().waitFor({ state: 'detached' });
      await event(page, 'Launch call').focus();
      await page.keyboard.press('Shift+F10');
      await page.getByRole('menuitem').first().waitFor();
      same(await open(), own, 'keyboard');
      await page.keyboard.press('Escape');
      await page.getByRole('menuitem').first().waitFor({ state: 'detached' });
      await event(page, 'Launch call').focus();
      await page.keyboard.press('Backspace');
      await until(page, 'it is still there', async () => (await heard(page, 'Launch call')).length === 0);
      await page.getByRole('button', { name: 'Undo' }).last().click();
      await event(page, 'Launch call').waitFor();
    },
  },
  {
    name: 'calendar: a drag over nothing makes an event right there', at: WEEK, on: desktop,
    async run(page) {
      await drag(page, await at(page, 25, 11.05), await at(page, 25, 12.95));
      await page.getByRole('textbox', { name: 'Title' }).fill('Write the speech');
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await until(page, 'it is not there', async () => (await heard(page, 'Write the speech')).join().includes('Friday 25 December, 11:00 to 13:00'));
      // Ours is there until the one of the server is, which can be the same moment.
      await until(page, 'it is there twice', async () => (await heard(page, 'Write the speech')).length === 1);
    },
  },
  {
    name: 'calendar: the keyboard moves, opens and removes', at: WEEK, on: desktop,
    async run(page) {
      await event(page, 'Launch call').focus();
      await page.keyboard.press('Alt+ArrowDown');
      await until(page, 'Alt and down did nothing', async () => (await heard(page, 'Launch call'))[0]?.includes('15:15 to 15:45') ?? false);
      await event(page, 'Launch call').focus();
      await page.keyboard.press('Alt+Shift+ArrowDown');
      await until(page, 'it did not get longer', async () => (await heard(page, 'Launch call'))[0]?.includes('15:15 to 16:00') ?? false);
      await event(page, 'Launch call').focus();
      await page.keyboard.press('Enter');
      await page.getByRole('heading', { name: 'Launch call' }).waitFor();
      await page.getByRole('button', { name: 'Remove' }).click();
      await until(page, 'it is still there', async () => (await heard(page, 'Launch call')).length === 0);
    },
  },
  {
    name: 'calendar: a sentence says what was understood', at: WEEK, on: desktop,
    async run(page) {
      // Without a calendar on screen there is nothing to add to yet.
      await event(page, 'Launch call').waitFor();
      await page.keyboard.press('q');
      await page.getByRole('textbox', { name: 'What, when and where' }).fill('Lunch with Lee friday 12:30 at the pier');
      await page.getByText('Fri 25 Dec 2026, 12:30 to 13:30 · The pier').waitFor();
      same(await page.locator('.cal-quick mark').allInnerTexts(), ['friday', '12:30', 'at the pier'], 'marked words');
      await page.keyboard.press('Enter');
      await until(page, 'it was not added', async () => (await heard(page, 'Lunch with Lee')).length === 1);
    },
  },
  {
    name: 'calendar: the week goes on without an end, and the address follows', at: WEEK, on: desktop,
    async run(page) {
      const grid = page.locator('.cal-hours');
      const day = (await grid.evaluate((el) => (el.clientWidth - 52) / 7));
      await grid.evaluate((el, by) => el.scrollBy({ left: by }), day * 3 + 9);
      await shows(page, '24 25 26 27 28 29 30');
      same(page.url().slice(-10), '2026-12-24', 'the address');
      await page.keyboard.press('ArrowRight');
      await page.waitForURL('**/week/2026-12-31');
      await event(page, 'We open').waitFor({ state: 'detached' });
      await page.keyboard.press('t');
      await page.waitForURL('**/week/2026-12-21');
    },
  },
  ...([['week', '2026-12-21', '2026-12-28'], ['month', '2026-12-01', '2027-01-01']] as const).map(([view, from, to]): Check => ({
    name: `calendar: going on while a ${view} still settles does not lead back`, at: `/apps/calendar/${view}/${from}`, on: desktop,
    async run(page) {
      await page.locator('.cal-event').first().waitFor();
      await page.waitForTimeout(300);
      const went = await page.evaluate(async (name) => {
        const all: string[] = [];
        for (const how of ['pushState', 'replaceState'] as const) {
          const was = history[how].bind(history);
          history[how] = (state: unknown, unused: string, to?: string | URL | null) => { all.push(String(to).slice(-10)); was(state, unused, to); };
        }
        const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
        const by = document.querySelector(name === 'week' ? '.cal-column' : '.cal-week')!.getBoundingClientRect();
        // Far enough that it settles on the next one, a moment after this.
        document.querySelector(name === 'week' ? '.cal-hours' : '.cal-month')!.scrollBy(name === 'week' ? { left: by.width * 0.7 } : { top: by.height * 0.7 });
        await wait(110);
        document.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
        await wait(0);
        const until = performance.now() + 120;
        while (performance.now() < until);
        await wait(1200);
        return all;
      }, view);
      // On a slow computer it may have settled first, which is fine.
      same(went.slice(went.indexOf(to)), [to], `where it ended, after ${went.join(', ')}`);
    },
  })),
  ...([['week', '2026-12-21', '2026-12-28'], ['month', '2026-12-01', '2027-01-01']] as const).map(([view, from, to]): Check => ({
    name: `calendar: a glide that goes on after a ${view} has arrived leads nowhere`, at: `/apps/calendar/${view}/${from}`, on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      await page.locator('.cal-event').first().waitFor();
      await page.waitForTimeout(300);
      await page.keyboard.press('ArrowRight');
      await page.waitForURL(new RegExp(`${to}$`));
      // It is there, and has seen that it is.
      await page.waitForTimeout(250);
      await page.evaluate((name) => {
        const by = document.querySelector(name === 'week' ? '.cal-column' : '.cal-week')!.getBoundingClientRect();
        document.querySelector(name === 'week' ? '.cal-hours' : '.cal-month')!.scrollBy(name === 'week' ? { left: by.width * 2 } : { top: by.height * 2 });
      }, view);
      await page.waitForTimeout(600);
      same(page.url().slice(-10), to, 'where it is');
    },
  })),
  ...([['week', '2026-12-21', '2026-12-28'], ['month', '2026-12-01', '2027-01-01']] as const).map(([view, from, to]): Check => ({
    name: `calendar: a browser that goes too far does not take the ${view} along`, at: `/apps/calendar/${view}/${from}`, on: desktop,
    async run(page) {
      await page.locator('.cal-event').first().waitFor();
      await page.waitForTimeout(300);
      await page.evaluate((name) => {
        const el = document.querySelector<HTMLElement>(name === 'week' ? '.cal-hours' : '.cal-month')!;
        const by = document.querySelector(name === 'week' ? '.cal-column' : '.cal-week')!.getBoundingClientRect();
        const scroll = el.scrollTo.bind(el);
        let left = 1;
        // It is so busy that it stops right after it began, and after the jump
        // that follows it glides on from there. One did on a slow computer.
        el.scrollTo = ((to: ScrollToOptions) => {
          if (to.behavior === 'smooth') return el.scrollBy(name === 'week' ? { left: by.width * 0.3 } : { top: by.height * 0.3 });
          scroll(to);
          if (left > 0) setTimeout(() => el.scrollBy(name === 'week' ? { left: by.width } : { top: by.height }), 40);
          left -= 1;
        }) as typeof el.scrollTo;
        document.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
      }, view);
      await page.waitForTimeout(1500);
      must(page.url().endsWith(`/${view}/${to}`), `it is at ${page.url()}`);
    },
  })),
  {
    name: 'calendar: every view leads to every other', at: WEEK, on: desktop,
    async run(page) {
      const views = ['day', 'three', 'week', 'month', 'agenda', 'year'];
      await event(page, 'Launch call').waitFor();
      for (const from of views) {
        for (const to of views) {
          for (const view of [from, to]) {
            await page.keyboard.press(String(views.indexOf(view) + 1));
            await page.waitForURL(new RegExp(`/apps/calendar/${view}/`));
          }
          must(await page.getByRole('button', { name: 'Today', exact: true }).count() === 1, `from ${from} to ${to} nothing is left`);
          must(page.url().includes('/2026-'), `from ${from} to ${to} it is ${page.url()}`);
        }
      }
      // Nobody loses their place by looking at the whole month or year.
      const address = (path: string) => page.waitForURL(`**/apps/calendar/${path}`);
      await page.goto(new URL('/apps/calendar/week/2026-12-07', page.url()).href);
      await page.locator('.cal-column').first().waitFor();
      for (const wide of ['4', '6']) {
        await page.keyboard.press(wide);
        await page.waitForURL(/(month|year)/);
        await page.keyboard.press('3');
        await address('week/2026-12-07');
      }
      // And a week with today in it leads to today.
      await page.keyboard.press('t');
      await address('week/2026-12-21');
      await page.keyboard.press('1');
      await address('day/2026-12-24');
    },
  },
  {
    name: 'calendar: two quick steps are two weeks', at: WEEK, on: desktop,
    async run(page) {
      await event(page, 'Launch call').waitFor();
      await page.evaluate(() => { for (let i = 0; i < 2; i += 1) document.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true })); });
      await shows(page, '4 5 6 7 8 9 10');
      await page.waitForTimeout(400);
      must(page.url().endsWith('/week/2027-01-04'), page.url());
    },
  },
  {
    name: 'calendar: the small month shows the week on show, and follows it', at: WEEK, on: desktop,
    async run(page) {
      const small = page.locator('.nb-month');
      await shows(page, '21 22 23 24 25 26 27');
      same(await small.locator('[aria-current=date]').textContent(), '24', 'today');
      same(await small.locator('[aria-pressed=true]').count(), 0, 'days that look picked');
      await page.keyboard.press('ArrowRight');
      await shows(page, '28 29 30 31 1 2 3');
      await page.keyboard.press('ArrowRight');
      await shows(page, '4 5 6 7 8 9 10');
      same(await small.locator('header b').textContent(), 'Jan 2027', 'the small month');
    },
  },
  {
    name: 'calendar: a month moves things by days and keeps their time', at: '/apps/calendar/month/2026-12-01', on: desktop,
    async run(page) {
      const from = await middle(event(page, 'Try it on the water'));
      const { box } = await middle(page.locator('.cal-cell').first());
      await drag(page, { x: from.box.x + 30, y: from.y }, { x: from.box.x + 30 + box.width * 2, y: from.y });
      await until(page, 'it did not move', async () => (await heard(page, 'Try it on the water'))[0]?.includes('Wednesday 30 December, 9:00 to 12:00') ?? false);
    },
  },
  {
    name: 'calendar: a link to one event opens it on its day, and a series at its next time', at: `/apps/calendar?open=${encodeURIComponent('node:launch#event/open')}`, on: desktop,
    async run(page) {
      await page.getByRole('heading', { name: 'We open' }).waitFor();
      await page.waitForURL(/week\/2027-01-11/);
      // What a notice about a series points at.
      await page.goto(new URL(`/apps/calendar?open=${encodeURIComponent('node:home#event/swim')}`, page.url()).href);
      await page.getByRole('heading', { name: 'Swim' }).waitFor();
      await page.getByText('Tue 29 Dec 2026, 7:00 to 7:45').waitFor();
      await page.goto(new URL(`/apps/calendar?open=${encodeURIComponent('node:launch#event/nothing')}`, page.url()).href);
      await page.getByText('That event is not there any more').waitFor();
    },
  },
  {
    name: 'calendar: the first one is made right here', at: '/apps/calendar?events=none', on: desktop,
    async run(page) {
      await page.getByText('No calendars yet').waitFor();
      await page.getByRole('button', { name: 'New calendar' }).click();
      await page.getByRole('dialog').getByRole('textbox', { name: 'Name' }).fill('training');
      await page.getByRole('button', { name: 'Make it' }).click();
      await page.getByRole('group', { name: 'Calendars' }).getByRole('button', { name: 'training', exact: true }).waitFor();
      await page.locator('.cal-column').first().waitFor();
    },
  },
  {
    name: 'calendar: inviting somebody, and taking them off again', at: WEEK, on: desktop,
    async run(page) {
      await event(page, 'Launch call').click();
      await page.getByRole('button', { name: 'Invite' }).click();
      const dialog = page.getByRole('dialog');
      await dialog.getByRole('combobox', { name: 'Others, by mail' }).fill('mika@example.org');
      await page.keyboard.press('Enter');
      await dialog.getByRole('button', { name: 'Invite', exact: true }).click();
      const line = page.getByRole('list', { name: 'Guests' }).getByRole('listitem');
      await line.getByText('mika@example.org').waitFor();
      // They have no account, so it goes out from an inbox.
      await page.getByText('1 invitation has not gone out yet.').waitFor();
      await page.locator('.nb-strip').getByRole('button', { name: 'Send' }).click();
      await dialog.getByText('Invitation: Launch call').waitFor();
      await dialog.getByRole('button', { name: 'Send', exact: true }).click();
      await page.getByText('The invitation is on its way').waitFor();
      await page.getByText('has not gone out yet').waitFor({ state: 'detached' });
      await line.first().click({ button: 'right' });
      await pick(page, 'Take off the list');
      await line.getByText('mika@example.org').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'calendar: an invitation in a calendar one can open is answered there, without a copy', at: '/notices?invited', on: desktop,
    async run(page) {
      await page.getByText('invited you to Check the engines').click();
      const dialog = page.getByRole('dialog');
      await dialog.getByRole('button', { name: 'Yes' }).waitFor();
      same(await dialog.getByText('Put it in').count(), 0, 'asks for a calendar');
      await dialog.getByRole('button', { name: 'Yes' }).click();
      await page.getByText('You said yes', { exact: true }).waitFor();
      await page.waitForURL(/week\/2026-12-21/);
      await event(page, 'Check the engines').waitFor();
      same(await event(page, 'Check the engines').count(), 1, 'how often it is there');
    },
  },
  {
    name: 'calendar: an invitation from a calendar one cannot open is answered from its notice', at: '/notices?invited', on: desktop,
    async run(page) {
      await page.getByText('invited you to Harbor party').click();
      const dialog = page.getByRole('dialog');
      await dialog.getByText('Thu 31 Dec 2026, 20:00 to 23:00').waitFor();
      await dialog.getByRole('button', { name: 'Yes' }).click();
      await page.getByText('You said yes. It is in home').waitFor();
      await page.getByRole('heading', { name: 'Harbor party' }).waitFor();
      await page.waitForURL(/week\/2026-12-28/);
    },
  },
  {
    name: 'calendar: an answer that came as a file stands with the event', at: `${WEEK}?invited`, on: desktop,
    async run(page) {
      await event(page, 'Launch call').click();
      const guest = page.getByRole('list', { name: 'Guests' }).getByRole('listitem').filter({ hasText: 'Lee' });
      await guest.getByText('Yes').waitFor();
    },
  },
  ...([desktop, phone] as const).map((on): Check => ({
    name: `calendar: ?new opens the form for a new event, once, on a ${on === phone ? 'phone' : 'desktop'}`, at: '/apps/calendar?new', on,
    async run(page) {
      await page.getByRole('textbox', { name: on === phone ? 'What, when and where' : 'Title' }).waitFor();
      same(new URL(page.url()).search, '', 'what is left in the address');
    },
  })),
  {
    name: 'calendar: two calendars with one name can be told apart, also when finding a time', at: WEEK, on: desktop,
    async run(page) {
      await event(page, 'Check the engines').waitFor();
      await page.evaluate(() => (window as unknown as { wire: { run: (op: string, input: unknown) => Promise<unknown> } }).wire.run('move', { ref: 'node:boats', name: 'home' }));
      const list = page.getByRole('group', { name: 'Calendars' });
      await list.getByRole('button', { name: 'yours / home' }).waitFor();
      await list.getByRole('button', { name: 'boathouse / home' }).waitFor();
      await until(page, 'the event does not say which', async () => (await heard(page, 'Check the engines')).join().includes('boathouse / home'));
      await page.keyboard.press('f');
      await page.getByRole('dialog').getByRole('region', { name: 'boathouse / home' }).waitFor();
      await page.getByRole('dialog').getByRole('region', { name: 'yours / home' }).waitFor();
    },
  },
  {
    name: 'calendar: another app gets a key for the calendars it may see', at: WEEK, on: desktop,
    async run(page) {
      await event(page, 'Launch call').waitFor();
      await page.getByRole('button', { name: /^More for December/ }).click();
      await pick(page, 'Use in another app');
      const box = page.getByRole('dialog');
      await box.getByRole('textbox', { name: 'Which app is it for?' }).fill('Calendar on my phone');
      await box.getByRole('button', { name: 'boats', exact: true }).click();
      await page.evaluate(() => {
        const kept = window as unknown as { wire: { run: (op: string, ...more: unknown[]) => Promise<unknown> }; sent?: unknown };
        const run = kept.wire.run.bind(kept.wire);
        kept.wire.run = (op, ...more) => { if (op === 'connect') kept.sent = more[0]; return run(op, ...more); };
      });
      await box.getByRole('button', { name: 'Go on' }).click();
      await box.getByText('nbk_').waitFor();
      await box.getByText('sam', { exact: true }).waitFor();
      // The made-up server has no encryption, and Apple insists on it.
      await box.getByText('begins with https').waitFor();
      const sent = await page.evaluate(() => (window as unknown as { sent: { kind: string; level: string; only: string[] } }).sent);
      same([sent.kind, sent.level], ['key', 'write'], 'what it asked for');
      must(sent.only.length > 1 && !sent.only.includes('node:boats'), `it can use ${sent.only.join(', ')}`);
    },
  },
  {
    name: 'calendar: tasks with a date stand among the events, and can be hidden', at: `${WEEK}?tasks`, on: desktop,
    async run(page) {
      await event(page, 'Launch call').waitFor();
      await page.evaluate(async (at) => {
        const { wire } = window as unknown as { wire: { run: (op: string, input: unknown) => Promise<unknown> } };
        const put = (id: string, fields: object) => ({ put: { kind: 'row', id, fields: { done: false, ...fields } } });
        // One list keeps a day, under a name of its own, and the other a moment.
        await wire.run('merge', { ref: 'node:by-day', base: 0, changes: [put('jetty', { title: 'Paint the jetty', deadline: '2026-12-23' }), put('later', { title: 'Next year', deadline: '2027-06-01' })] });
        await wire.run('merge', { ref: 'node:by-time', base: 0, changes: [put('ropes', { title: 'Order ropes', due: at })] });
      }, Date.UTC(2026, 11, 24, 9));
      await event(page, 'Paint the jetty').waitFor();
      must((await heard(page, 'Paint the jetty'))[0]?.includes('Wednesday 23 December') ?? false, 'it is on another day');
      await event(page, 'Order ropes').waitFor();
      await page.getByRole('group', { name: 'Calendars' }).getByRole('button', { name: 'Harbor work' }).click();
      await event(page, 'Paint the jetty').waitFor({ state: 'detached' });
      await event(page, 'Order ropes').click();
      // The one that is chosen, with the pointer still on it, can be read.
      const [letters, ground] = await event(page, 'Order ropes').evaluate((one) => [getComputedStyle(one).color, getComputedStyle(one).backgroundColor]);
      must(letters === 'rgb(255, 255, 255)' && !/rgba\(.*, 0(\.\d+)?\)|transparent/.test(ground ?? ''), `it is ${letters} on ${ground}`);
      await page.getByRole('button', { name: 'Open', exact: true }).click();
      await page.waitForURL(/ropes/);
    },
  },
  {
    name: 'calendar: hiding a calendar hides what is in it', at: WEEK, on: desktop,
    async run(page) {
      await event(page, 'Check the engines').waitFor();
      await page.getByRole('group', { name: 'Calendars' }).getByRole('button', { name: 'boats', exact: true }).click();
      await event(page, 'Check the engines').waitFor({ state: 'detached' });
      await event(page, 'Launch call').waitFor();
    },
  },
  {
    name: 'calendar: a finger scrolls, and holds to move', at: '/apps/calendar/three/2026-12-23', on: phone,
    async run(page) {
      await event(page, 'Launch call').scrollIntoViewIfNeeded();
      const from = await middle(event(page, 'Launch call'));
      const far = (await at(page, 24, 1)).y - (await at(page, 24, 0)).y;
      const before = await page.locator('.cal-hours').evaluate((el) => el.scrollTop);
      await touch(page, from.x, from.y, { first: 420, dy: far, hold: 60 });
      await until(page, 'it did not move', async () => (await heard(page, 'Launch call'))[0]?.includes('16:00 to 16:30') ?? false);
      same(await page.locator('.cal-hours').evaluate((el) => el.scrollTop), before, 'the page moved with it');
    },
  },
  {
    name: 'calendar: a finger that holds long gets no menu of the page', at: '/apps/calendar/three/2026-12-23', on: phone,
    async run(page) {
      await event(page, 'Launch call').scrollIntoViewIfNeeded();
      const hour = (await at(page, 24, 1)).y - (await at(page, 24, 0)).y;
      const free = await at(page, 25, 15);
      // While the finger is still down, since letting go could close it again.
      const menu = page.getByRole('menuitem').first().waitFor({ timeout: 1200 }).then(() => true, () => false);
      await touch(page, free.x, free.y, { first: 1000, dy: hour, hold: 60 });
      must(!await menu, 'the menu of the page opened');
      await page.getByRole('textbox', { name: 'Title' }).waitFor();
    },
  },
  {
    name: 'calendar: on a phone, a day with its list, and the week above it', at: '/apps/calendar/day/2026-12-24', on: phone,
    async run(page) {
      await page.getByText('Lunch with Dana').waitFor();
      await page.getByRole('button', { name: 'Saturday 26 December' }).tap();
      await page.getByText('Night train').waitFor();
      await page.getByRole('button', { name: 'Show the month' }).tap();
      await page.getByRole('button', { name: 'Show one week' }).waitFor();
    },
  },
  {
    name: 'calendar: a year with 20,000 events draws only what is in sight', at: `${WEEK}?events=20000`, on: desktop, alone: true,
    async run(page) {
      await page.locator('.cal-event[aria-label^="Meeting"]').first().waitFor({ timeout: 30_000 });
      const drawn = await page.locator('.cal-event').count();
      must(drawn < 900, `${drawn} events are drawn, and only a week is in sight`);
      const grid = await page.locator('.cal-hours').boundingBox();
      if (grid) await page.mouse.move(grid.x + 300, grid.y + 300);
      const { typical, slow } = await scrollFrames(page);
      return `${drawn} drawn, ${typical} ms between frames, ${slow} ms for the slowest 1%`;
    },
  },
];
