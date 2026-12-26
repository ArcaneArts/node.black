// What stands still around the contents: the bar of a screen, and the top and bottom
// of the sidebar. And the address of a link, which no browser shows in the corner.

import { boxOf, type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const NOTE = '/at/projects/api/launch%20brief.md';
const LONG = '/at/photos/archive?as=rows';
/** Room enough to scroll in, whatever is on the page. */
const small = { ...desktop, viewport: { width: 1100, height: 420 } };

/** The bar and what scrolls below it, for the last one on the page. */
const frame = (page: Page) => page.evaluate(() => {
  const bar = [...document.querySelectorAll<HTMLElement>('.nb-bar')].filter((one) => one.offsetWidth > 0).at(-1)!;
  const outer = bar.nextElementSibling as HTMLElement;
  const at = bar.getBoundingClientRect();
  return { inside: bar.closest('[data-scroll]') !== null, scrolls: outer.matches('[data-scroll]'), top: at.top, bottom: at.bottom, right: at.right, room: outer.clientWidth, first: outer.firstElementChild?.getBoundingClientRect().top ?? 0, far: outer.scrollTop, starts: outer.getBoundingClientRect().top, bounces: getComputedStyle(outer).overscrollBehaviorY };
});
/** Everything that stays in sight inside of what scrolls, where that still bounces. */
const bouncing = (page: Page) => page.evaluate(() => [...document.querySelectorAll<HTMLElement>('#root *')].flatMap((one) => {
  const own = getComputedStyle(one);
  // The button that leads to the end is above it, and not at an end.
  if (own.position !== 'sticky' || one.matches('.nb-thread-down')) return [];
  let outer = one.parentElement;
  while (outer && !/auto|scroll/.test(`${getComputedStyle(outer).overflowY} ${getComputedStyle(outer).overflowX}`)) outer = outer.parentElement;
  if (!outer) return [];
  const its = getComputedStyle(outer);
  return (own.top !== 'auto' || own.bottom !== 'auto') && its.overscrollBehaviorY !== 'none' ? [`.${one.className} in .${outer.className}`] : [];
}));

export const FRAME: Check[] = [
  ...([['a folder', LONG, desktop], ['a note', NOTE, small], ['a folder on a phone', LONG, phone], ['a list with a bar of its own', '/apps/notes', small]] as const).map(([what, at, on]): Check => ({
    name: `frame: the bar over ${what} is not in what scrolls, so it cannot bounce`, at, on,
    async run(page) {
      await page.locator('.nb-bar h1').first().waitFor();
      await page.locator('.nb-loading').first().waitFor({ state: 'detached' });
      const before = await frame(page);
      must(!before.inside && before.scrolls, 'the bar is inside of what scrolls');
      must(before.first >= before.bottom - 1, `the contents begin at ${before.first}, and the bar ends at ${before.bottom}`);
      same(before.starts, before.top, 'where what scrolls begins, so that it shows under the bar');
      same(before.bounces, 'auto', 'what happens at the ends');
      await page.evaluate(() => { const all = [...document.querySelectorAll('.nb-bar')].filter((one) => (one as HTMLElement).offsetWidth > 0); all.at(-1)!.nextElementSibling!.scrollTop = 120; });
      await page.waitForTimeout(100);
      const after = await frame(page);
      must(after.far > 60, `it only scrolled ${after.far}`);
      same([after.top, after.bottom], [before.top, before.bottom], 'the place of the bar');
      must(after.first < before.first, 'the contents did not move');
      must(await page.locator('.nb-bar > .nb-feather').last().evaluate((el) => getComputedStyle(el).visibility === 'visible'), 'nothing blurs what is under the bar');
    },
  })),
  {
    name: 'frame: the wheel scrolls with the mouse over the bar too', at: LONG, on: desktop,
    async run(page) {
      await page.locator('[role=rowgroup] [role=row]').first().waitFor();
      const bar = await boxOf(page, '.nb-bar');
      await page.mouse.move(bar.x + bar.width / 2, bar.y + 30);
      await page.mouse.wheel(0, 300);
      await page.waitForFunction(() => document.querySelector('.nb-scroll')!.scrollTop >= 100);
    },
  },
  {
    name: 'frame: a scrollbar that takes room stands beside the bar', at: LONG, on: desktop,
    async run(page) {
      // This browser hides its scrollbars. A border takes room in the same place.
      await page.addStyleTag({ content: '.nb-scroll { border-right: 16px solid; }' });
      await page.waitForTimeout(100);
      const [bar, end] = await page.evaluate(() => [document.querySelector('.nb-bar')!.getBoundingClientRect().right, document.querySelector('.nb-scroll')!.getBoundingClientRect().right]);
      same(bar, (end ?? 0) - 16, 'where the bar ends');
    },
  },
  {
    name: 'frame: names of columns, hours and days do not bounce either', at: '/apps/calendar/week/2026-12-21', on: desktop,
    async run(page) {
      for (const at of ['/apps/calendar/week/2026-12-21', '/apps/calendar/month/2026-12-01', '/at/projects/boathouse/launch%20tasks', '/at/projects/boathouse/budget%202026.csv', '/apps/mail', NOTE]) {
        await page.goto(new URL(at, page.url()).href);
        await page.locator('.nb-bar h1').first().waitFor();
        await page.waitForTimeout(500);
        same(await bouncing(page), [], `what bounces at ${at}`);
      }
    },
  },
  {
    name: 'frame: writing upwards stays out from under the bar, and so does the search', at: NOTE, on: small,
    async run(page) {
      const words = page.locator('.cm-content').first();
      await words.waitFor();
      await words.press('ControlOrMeta+End');
      const under = () => page.evaluate(() => document.querySelector('.nb-bar')!.getBoundingClientRect().bottom);
      for (let i = 0; i < 9; i++) {
        await page.keyboard.press('ArrowUp');
        const top = await page.locator('.cm-cursor-primary').first().evaluate((el) => el.getBoundingClientRect().top);
        must(top >= (await under()) - 1, `the cursor is at ${top}, under the bar`);
      }
      await page.keyboard.press('ControlOrMeta+f');
      const search = page.locator('.cm-panels-top');
      await search.waitFor();
      await page.locator('.nb-scroll').evaluate((el) => { el.scrollTop = 200; });
      await page.waitForTimeout(100);
      const box = await search.boundingBox();
      must(box !== null && Math.abs(box.y - (await under())) <= 1, `the search is at ${box?.y}, and the bar ends at ${await under()}`);
    },
  },
];
