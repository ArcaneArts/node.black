// How a screen comes in: what is in sight once, one after the other, and nothing that
// comes later. `pnpm check enter:`

import { type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { BrowserContextOptions, Page } from 'playwright';

interface Came { text: string; in: string; wait: number; long: number; top: number }
type Wire = { run: (op: string, input: unknown) => Promise<unknown>; other: (...all: unknown[]) => Promise<unknown>; slow: (by: number) => void };
const other = (page: Page, op: string, input: unknown) => page.evaluate(([what, sent]) => (window as unknown as { wire: Wire }).wire.other('lee', what, sent), [op, input] as const);
const slow = (page: Page, by: number) => page.evaluate((ms) => (window as unknown as { wire: Wire }).wire.slow(ms), by);

/** Writes down whatever comes in from now on. */
const watch = (page: Page) => page.evaluate(() => {
  const came: Came[] = [];
  const animate = Element.prototype.animate;
  Element.prototype.animate = function wrapped(frames, how) {
    const { delay = 0, duration = 0 } = how as KeyframeAnimationOptions;
    // Held back until what is above it has come, and then it comes in too.
    if ((frames as Keyframe[]).length === 2 && !('translate' in (frames as Keyframe[])[0]!) && !('composite' in (frames as Keyframe[])[1]!)) return animate.call(this, frames, how);
    came.push({ text: this.textContent ?? '', in: this.closest('.nb-side, .nb-tabbar, .nb-bar, .nb-foot, .nb-panel, .nb-split-side, .nb-screen, .nb-dialog')?.className ?? '', wait: Math.round(Number(delay)), long: Number(duration), top: this.getBoundingClientRect().top });
    return animate.call(this, frames, how);
  };
  Object.assign(window, { came });
});
/** To another page of the app, for what has no link in sight. */
const goTo = (page: Page, to: string) => page.evaluate((path) => {
  history.pushState({ step: 1 }, '', path);
  dispatchEvent(new PopStateEvent('popstate', { state: { step: 1 } }));
}, to);
/** What came in since the last time somebody asked. */
const taken = (page: Page): Promise<Came[]> => page.evaluate(() => (window as unknown as { came: Came[] }).came.splice(0));
const quiet = async (page: Page, after: string) => {
  await page.waitForTimeout(500);
  same((await taken(page)).map((one) => one.text.slice(0, 40)), [], `what came in after ${after}`);
};
const rested = (page: Page) => page.waitForFunction(() => document.getAnimations().length === 0);
const side = (page: Page, name: string) => page.locator('.nb-side a').filter({ hasText: name }).first();
const has = (all: readonly Came[], ...words: string[]) => {
  for (const one of words) same(all.filter(({ text }) => text.includes(one)).length, 1, `how often "${one}" came in`);
};
/** In the order it is read, with the times that stand in base.css. */
const inOrder = (all: readonly Came[], many: number, atOnce = true) => {
  must(all.length >= many, `only ${all.length} came in: ${all.map((one) => one.text.slice(0, 20)).join(' | ')}`);
  must(all.length <= 41, `${all.length} came in`);
  same([...new Set(all.map((one) => one.long))], [300], 'how long each takes');
  const waits = all.map((one) => one.wait);
  same(waits, waits.toSorted((a, b) => a - b), 'one after the other');
const said = all.map((one) => `${one.wait}:${one.text.slice(0, 12)}`).join('|');
  if (atOnce) same(waits.slice(0, 3), [0, 17, 34], `the first three of ${said}`);
  // What comes a moment later goes on where the rest is by then.
  must(waits.every((one, i) => one - (waits[i - 1] ?? 0) <= 17), `a gap in ${said}`);
  must(Math.max(...waits) <= 190, `the last one waits ${Math.max(...waits)} ms`);
  const tops = all.map((one) => Math.round(one.top / 10));
  same(tops, tops.toSorted((a, b) => a - b), 'from the top');
  must(all.every((one) => !/nb-(side|tabbar|bar|foot)\b/.test(one.in)), `it moved what stands still: ${all.map((one) => one.in).join()}`);
};
const both = (name: string, at: string, run: (page: Page, isPhone: boolean) => Promise<void>): Check[] =>
  ([['desktop', desktop], ['phone', phone]] as [string, BrowserContextOptions][]).map(([size, on]) => ({ name: `enter: ${name}, ${size}`, at, on, run: (page) => run(page, size === 'phone') }));

export const ENTER: Check[] = [
  {
    name: 'enter: your own page comes in once, and draws no placeholder on the way', at: '/at/projects?me=dana', on: desktop,
    async run(page) {
      await page.locator('[role=row]').first().waitFor();
      await rested(page);
      await slow(page, 15);
      await watch(page);
      await page.evaluate(() => {
        const drawn: number[] = [];
        const look = () => {
          for (const one of document.querySelectorAll('.nb-main .nb-loading')) drawn.push(Number(getComputedStyle(one).opacity));
          requestAnimationFrame(look);
        };
        look();
        Object.assign(window, { drawn });
      });
      await side(page, 'Dana').click();
      await page.getByRole('list', { name: 'What you can open' }).waitFor();
      await page.waitForTimeout(700);
      const all = (await taken(page)).filter((one) => !one.in.includes('nb-panel'));
      inOrder(all, 6, false);
      has(all, 'Your own folder', 'Shared with you here', 'No AI works as you', 'Read opens things');
      same(Math.max(0, ...await page.evaluate(() => (window as unknown as { drawn: number[] }).drawn)), 0, 'how much of a placeholder was drawn');
    },
  },
  {
    name: 'enter: a slow line sees a quiet sign after half a second, and hears it at once', at: '/at/projects?me=dana', on: desktop,
    async run(page) {
      await page.locator('[role=row]').first().waitFor();
      await slow(page, 60_000);
      await side(page, 'Trash').click();
      const sign = page.locator('.nb-main').getByRole('status', { name: 'Loading' });
      await sign.waitFor({ state: 'attached' });
      const drawn = () => sign.evaluate((el) => ({ drawn: Number(getComputedStyle(el).opacity), for: el.getAnimations().map((one) => Number(one.effect?.getComputedTiming().delay)) }));
      const first = await drawn();
      must((first.for[0] ?? 0) > 200 && (first.for[0] ?? 0) <= 500, `it waits ${first.for[0]} ms`);
      await page.waitForTimeout(1100);
      same((await drawn()).drawn, 1, 'how much of it is drawn in the end');
    },
  },
  ...both('a note, and typing right away', '/apps/notes', async (page) => {
    await page.locator('[role=row]').first().waitFor();
    await rested(page);
    await watch(page);
    await page.locator('[role=row]:has(b:text-is("Winter storage"))').click();
    const text = page.locator('.nb-canvas .cm-content').first();
    await text.waitFor();
    // Before it is all there.
    await text.evaluate((el) => (el as HTMLElement).focus());
    same(await text.evaluate((el) => [...el.children].flatMap((one) => one.getAnimations()).filter((one) => one.playState === 'running').length), 0, 'lines that move under the cursor');
    await page.keyboard.type('Hello. ');
    must((await text.innerText()).includes('Hello. '), 'what was typed is not there');
    const all = (await taken(page)).filter((one) => one.in.includes('nb-screen'));
    inOrder(all, 3);
    await page.keyboard.press('Enter');
    await page.keyboard.type('Another line');
    await quiet(page, 'typing');
  }),
  {
    name: 'enter: a chat, and nothing for a new message, older ones or a filter', at: '/apps/chat/general?large', on: desktop,
    async run(page) {
      await page.locator('[data-message]').first().waitFor();
      await rested(page);
      await watch(page);
      await page.getByRole('treegrid', { name: 'Conversations' }).locator('[role=row]:has(b:text-is("harbor"))').click();
      await page.locator('[data-message]').filter({ hasText: 'He still talks about it.' }).waitFor();
      await rested(page);
      const all = await taken(page);
      inOrder(all, 4);
      has(all, 'He still talks about it.');
      must(all.every((one) => !one.in.includes('nb-split-side')), 'the list beside it came in again');
      // It opened at its end, and stands there.
      must(await page.locator('.nb-screen-main > .nb-scroll').last().evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight < 2), 'it is not at its end');
      await other(page, 'call', { ref: 'node:harbor', action: 'send', on: null, input: { text: 'One more thing' } });
      await page.locator('[data-message]').filter({ hasText: 'One more thing' }).waitFor();
      await quiet(page, 'a new message');
      await page.mouse.move(800, 400);
      for (let i = 0; i < 6; i++) { await page.mouse.wheel(0, -500); await page.waitForTimeout(40); }
      await quiet(page, 'scrolling up');
    },
  },
  ...both('a week, the next one, and nothing for what comes later', '/apps/calendar/week/2026-12-14', async (page, isPhone) => {
    await page.locator('.cal-event').first().waitFor();
    await rested(page);
    await watch(page);
    if (isPhone) await goTo(page, '/apps/calendar/week/2026-12-21');
    else await page.getByRole('button', { name: 'After', exact: true }).click();
    await page.locator('.cal-event[aria-label^="Launch call"]').waitFor();
    await page.waitForTimeout(600);
    const all = await taken(page);
    inOrder(all, 8);
    has(all, 'Launch call');
    // The grid draws two days more than there are to see, and those are new here too.
    same(all.filter((one) => one.text.includes('Standup')).length, 5, 'one for each day of the week');
    await other(page, 'call', { ref: 'node:launch', action: 'add', on: null, input: { title: 'Paint', start: Date.UTC(2026, 11, 22, 17), end: Date.UTC(2026, 11, 22, 18) } }).catch(() => undefined);
    await quiet(page, 'a new event');
    const grid = page.locator('.cal-hours');
    await grid.hover();
    for (let i = 0; i < 5; i++) await page.mouse.wheel(300, 0);
    await quiet(page, 'scrolling to another week');
  }),
  {
    name: 'enter: 50,000 files, and nothing while scrolling, nor for another order', at: '/at/photos', on: desktop,
    async run(page) {
      await page.locator('.nb-main').getByText('archive').first().waitFor();
      await rested(page);
      await watch(page);
      await goTo(page, '/at/photos/archive?as=rows');
      await page.getByRole('heading', { name: 'archive', level: 1 }).waitFor();
      await page.locator('[role=rowgroup] [role=row]').nth(12).waitFor();
      await page.waitForTimeout(600);
      const all = (await taken(page)).filter((one) => !one.in.includes('nb-panel'));
      inOrder(all, 10);
      must(all.every((one) => one.top < 900), 'something came in where nobody looks');
      await page.mouse.move(600, 500);
      for (let i = 0; i < 10; i++) { await page.mouse.wheel(0, 900); await page.waitForTimeout(30); }
      await quiet(page, 'scrolling');
      await goTo(page, '/at/projects');
      await page.getByRole('heading', { name: 'projects', level: 1 }).waitFor();
      await page.waitForTimeout(600);
      await taken(page);
      await page.getByRole('columnheader', { name: 'Changed' }).getByRole('button').click();
      await quiet(page, 'sorting');
    },
  },
  {
    name: 'enter: nothing after a gesture that moved the page already', at: '/at/projects', on: desktop,
    async run(page) {
      await page.locator('[role=row]:has(b:text-is("api"))').dblclick();
      await page.getByRole('heading', { name: 'api', level: 1 }).waitFor();
      await rested(page);
      await watch(page);
      await page.evaluate(() => {
        Object.defineProperty(PopStateEvent.prototype, 'hasUAVisualTransition', { get: () => true });
        history.back();
      });
      await page.getByRole('heading', { name: 'projects', level: 1 }).waitFor();
      await quiet(page, 'going back with a finger');
    },
  },
  {
    name: 'enter: nothing with reduced motion', at: '/at/projects?me=dana', on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      await page.locator('[role=row]').first().waitFor();
      await watch(page);
      await side(page, 'Dana').click();
      await page.getByRole('list', { name: 'What you can open' }).waitFor();
      await side(page, 'Calendar').click();
      await page.locator('.cal-event').first().waitFor();
      await quiet(page, 'going somewhere');
    },
  },
];
