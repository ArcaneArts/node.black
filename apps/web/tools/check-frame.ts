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
const PLACE = '.nb-side a.nb-place:has-text("Shared with me")';
/** What a browser, a screen reader and a style sheet know of a link right now. */
const known = (page: Page, link: string) => page.locator(link).first().evaluate((el) => ({ href: el.getAttribute('href'), role: el.getAttribute('role'), tab: el.getAttribute('tabindex'), focus: el === document.activeElement, cursor: getComputedStyle(el).cursor }));
const PLAIN = { href: '/shared', role: null, tab: null, focus: false, cursor: 'pointer' };
const AWAY = { href: null, role: 'link', tab: '0', focus: false, cursor: 'pointer' };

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
  {
    name: 'corner: a link has no address while the mouse is on it, and is still a link', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(PLACE).waitFor();
      same(await known(page, PLACE), PLAIN, 'before');
      await page.locator(PLACE).hover();
      same(await known(page, PLACE), AWAY, 'with the mouse on it');
      same(await page.locator('.nb-side').getByRole('link', { name: 'Shared with me' }).count(), 1, 'links for a screen reader');
      // From its icon to its words is not away from it.
      await page.locator(`${PLACE} svg`).hover();
      same(await known(page, PLACE), AWAY, 'on its icon');
      await page.mouse.move(700, 880);
      same(await known(page, PLACE), PLAIN, 'after');
      // A click goes there, and leaves the mouse on it, and mostly the focus too. It has
      // no address again at the next movement, or before that.
      await page.locator(PLACE).click();
      await page.waitForURL(/\/shared$/);
      await page.waitForTimeout(500);
      const box = await boxOf(page, PLACE);
      await page.mouse.move(box.x + 50, box.y + 14);
      const { focus, ...clicked } = await known(page, PLACE);
      const { focus: _, ...away } = AWAY;
      same(clicked, away, 'after a click');
      must(focus || process.env['BROWSER'] === 'webkit', 'the click left no focus');
      await page.mouse.move(700, 880);
      same((await known(page, PLACE)).href, '/shared', 'after leaving it');
    },
  },
  {
    name: 'corner: a new tab, the menu of the browser and dragging get the address', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(PLACE).waitFor();
      await page.evaluate(() => {
        const its: Record<string, string[]> = { click: [], auxclick: [], contextmenu: [], dragstart: [] };
        Object.assign(window, { its });
        // Whatever the browser does with it, it does with what is there at the end of these.
        for (const [name, all] of Object.entries(its)) addEventListener(name, (e) => {
          const link = (e.target as Element).closest?.('a[data-ours]');
          if (link) all.push(link.getAttribute('href') ?? 'nothing');
        });
      });
      const box = await boxOf(page, PLACE);
      await page.mouse.move(box.x + 60, box.y + 12);
      same((await known(page, PLACE)).href, null, 'the address with the mouse on it');
      await page.mouse.down();
      await page.mouse.move(box.x + 90, box.y + 60, { steps: 6 });
      await page.mouse.move(box.x + 300, box.y + 200, { steps: 4 });
      await page.mouse.up();
      await page.locator(PLACE).click({ button: 'right' });
      await page.keyboard.press('Escape');
      const its = () => page.evaluate(() => (window as unknown as { its: Record<string, string[]> }).its);
      same(await its(), { click: [], auxclick: (await its())['auxclick']!, contextmenu: ['/shared'], dragstart: ['/shared'] }, 'what the browser gets');
      // Only Chromium opens a tab without somebody looking.
      if (process.env['BROWSER'] === 'webkit') return;
      for (const how of [{ modifiers: ['ControlOrMeta' as const] }, { button: 'middle' as const }]) {
        const [tab] = await Promise.all([page.context().waitForEvent('page'), page.locator(PLACE).click(how)]);
        await tab.waitForURL(/\/shared$/);
        await tab.close();
      }
      must(page.url().endsWith('/at/projects/api'), 'this page went there as well');
    },
  },
  {
    name: 'corner: the keyboard keeps its place and the address', at: '/at/projects/api', on: desktop,
    async run(page) {
      const next = '.nb-side a.nb-place:has-text("Trash")';
      await page.locator(next).hover();
      same((await known(page, next)).href, null, 'the address with the mouse on it');
      await page.locator(next).evaluate((el) => (el.closest('.nb-side-group')!.querySelector('a') as HTMLElement).focus());
      for (let i = 0; i < 8 && !(await known(page, next)).focus; i++) await page.keyboard.press(process.env['BROWSER'] === 'webkit' ? 'Alt+Tab' : 'Tab');
      await page.waitForTimeout(50);
      same(await known(page, next), { ...PLAIN, href: '/trash', focus: true }, 'with the focus and the mouse on it');
      await page.mouse.move(60, (await boxOf(page, next)).y + 14);
      same(await known(page, next), { ...PLAIN, href: '/trash', focus: true }, 'when the mouse moves on it');
      await page.keyboard.press('Enter');
      await page.waitForURL(/\/trash$/);
    },
  },
  {
    name: 'corner: a newer address stays, and links that somebody wrote say where they lead', at: '/at/projects/harbor%20news', on: desktop,
    async run(page) {
      await page.locator(PLACE).hover();
      await page.locator(PLACE).evaluate((el) => el.setAttribute('href', '/newer'));
      await page.mouse.move(700, 880);
      same(await known(page, PLACE), { ...PLAIN, href: '/newer' }, 'an address that came meanwhile');
      // None of what is inside of words is one of ours.
      for (const at of ['/at/projects/harbor%20news', NOTE, '/apps/mail/inbox/support/t1']) {
        await page.goto(new URL(at, page.url()).href);
        await page.locator('.nb-bar h1').first().waitFor();
        await page.waitForTimeout(400);
        same(await page.locator(':is(.nb-prose, .ed-said, .cm-content, .nb-embed) a[data-ours]').count(), 0, `links that keep quiet in words at ${at}`);
      }
      // One that leads out of the app, even if something marked it.
      await page.evaluate(() => { document.querySelector('.nb-bar')!.insertAdjacentHTML('beforeend', '<a id="out" data-ours href="https://harbor.example/tide" style="padding:9px">out</a>'); });
      await page.locator('#out').hover();
      same(await page.locator('#out').getAttribute('href'), 'https://harbor.example/tide', 'the address of a link that leaves');
    },
  },
  ...([['a window', { width: 1100, height: 520 }], ['a narrow window', { width: 760, height: 420 }]] as const).map(([what, viewport]): Check => ({
    name: `sidebar: in ${what} its top and bottom stay while the list scrolls under them`, at: '/at/projects/api', on: { ...desktop, viewport },
    async run(page) {
      const side = page.locator('.nb-left');
      await side.getByRole('button', { name: 'Show more' }).click();
      await page.locator('.nb-side-list').evaluate((el) => { el.scrollTop = 0; });
      await page.waitForTimeout(200);
      const stay = async () => {
        const at = async (one: ReturnType<typeof side.getByRole>) => { const box = await one.boundingBox(); must(box !== null, 'something is gone'); return [box.x, box.y, box.width, box.height]; };
        return { search: await at(side.getByRole('button', { name: /^Search/ })), top: await at(side.getByRole('link', { name: 'Tidewater', exact: true })), me: await at(side.locator('.nb-you').getByRole('link', { name: 'Sam' })), bell: await at(side.getByRole('link', { name: /^Notices/ })) };
      };
      const before = await stay();
      const blurs = () => page.locator('.nb-left .nb-feather').evaluateAll((all) => all.map((one) => getComputedStyle(one).visibility === 'visible'));
      same(await blurs(), [false, true], 'what is blurred at the top of the list');
      must(before.bell[1]! + before.bell[3]! <= viewport.height, 'the bell is out of sight');
      must(before.me[0]! + before.me[2]! <= before.bell[0]!, 'the name lies under the bell');
      // Also with the mouse on what stands still.
      await page.mouse.move(before.top[0]! + 40, before.top[1]! + 10);
      await page.mouse.wheel(0, 200);
      await page.waitForFunction(() => document.querySelector('.nb-side-list')!.scrollTop > 60);
      same(await stay(), before, 'where they stand');
      same(await blurs(), [true, true], 'what is blurred in the middle');
      // Nothing of the list ends up under them for good.
      await page.locator('.nb-side-list').evaluate((el) => { el.scrollTop = el.scrollHeight; });
      await page.waitForTimeout(100);
      same(await stay(), before, 'where they stand at the end');
      same(await blurs(), [true, false], 'what is blurred at the end');
      const last = await page.locator('.nb-side-list .nb-place').last().boundingBox();
      must(last !== null && last.y + last.height <= before.me[1]!, `the last place ends at ${last && last.y + last.height}, and the bottom begins at ${before.me[1]}`);
      must(await page.locator('.nb-left').evaluate((el) => el.querySelector('.nb-side-list')!.querySelector('.nb-you, .nb-place-find') === null), 'they are inside of what scrolls');
    },
  })),
  {
    name: 'sidebar: the keyboard goes from the top through the list to the bottom, and sees where it is', at: '/at/projects/api', on: small,
    async run(page) {
      await page.locator('.nb-side').getByRole('button', { name: /^Search/ }).focus();
      const seen: string[] = [];
      for (let i = 0; i < 40; i++) {
        const now = await page.evaluate(() => {
          const el = document.activeElement!;
          const at = el.getBoundingClientRect();
          const list = el.closest('.nb-side-list');
          const [top, foot] = [document.querySelector('.nb-side-top')!.getBoundingClientRect().bottom, document.querySelector('.nb-side-foot')!.getBoundingClientRect().top];
          return { name: el.getAttribute('aria-label') ?? el.querySelector('span:not(.nb-face)')?.textContent ?? '', side: el.closest('.nb-left') !== null, hidden: list !== null && (at.top < top - 1 || at.bottom > foot + 1) };
        });
        if (!now.side) break;
        must(!now.hidden, `${now.name} has the focus and is covered`);
        seen.push(now.name);
        await page.keyboard.press(process.env['BROWSER'] === 'webkit' ? 'Alt+Tab' : 'Tab');
      }
      same(seen.slice(0, 5), ['Search', 'Tidewater', 'Shared with me', 'Trash', 'Notes'], 'the first ones');
      same(seen.slice(-2), ['Sam', 'Notices, 3 new'], 'the last ones');
      same(await page.locator('.nb-left').getByRole('navigation').evaluateAll((all) => all.map((one) => one.getAttribute('aria-label'))), ['Places', 'You'], 'what a screen reader calls them');
    },
  },
  {
    name: 'sidebar: a call stands above the bottom, and the list ends above the call', at: '/at/projects/harbor%20news', on: { ...desktop, viewport: { width: 1100, height: 640 } },
    async run(page) {
      const list = () => page.locator('.nb-side-list').evaluate((el) => { el.scrollTop = el.scrollHeight; const at = [...el.querySelectorAll('.nb-place')].at(-1)!.getBoundingClientRect(); return at.bottom; });
      await page.getByRole('button', { name: 'Start a call' }).first().click();
      const call = page.locator('.nb-during').getByRole('region', { name: /^Call in/ });
      await call.waitFor();
      await page.waitForTimeout(400);
      const [bar, you] = [await call.boundingBox(), await page.locator('.nb-you').boundingBox()];
      must(bar !== null && you !== null && bar.y + bar.height <= you.y, 'the call lies over the bottom');
      must((await list()) <= bar.y, 'the list ends under the call');
      // It goes with its bar, and leaves the room to the list.
      await call.getByRole('button', { name: 'Leave the call' }).click();
      await call.waitFor({ state: 'detached' });
      await page.waitForTimeout(100);
      must((await list()) > bar.y, 'the room of the call stayed empty');
    },
  },
  {
    name: 'sidebar: a long name leaves the bell alone, and it says that nothing gets through', at: '/at/projects/api', on: { ...desktop, viewport: { width: 760, height: 600 } },
    async run(page) {
      const wire = (op: string, input: unknown) => page.evaluate(([what, sent]) => (window as unknown as { wire: { run: (...all: unknown[]) => Promise<unknown> } }).wire.run(what, sent), [op, input] as const);
      await wire('set_avatar', { ref: 'node:sam', name: 'Maximiliane Oberhuber von Hohenfels' });
      const me = page.locator('.nb-you').getByRole('link', { name: /^. ?Maximiliane/ });
      await me.waitFor();
      await page.evaluate(() => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(false));
      await me.getByText('Offline').waitFor();
      const [name, bell, side] = [await me.boundingBox(), await page.locator('.nb-you-bell').boundingBox(), await page.locator('.nb-left').boundingBox()];
      must(name !== null && bell !== null && side !== null && name.x + name.width <= bell.x && bell.x + bell.width <= side.x + side.width - 9, `the name ends at ${name && name.x + name.width}, the bell is from ${bell?.x} to ${bell && bell.x + bell.width}`);
      await page.evaluate(() => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(true));
      await me.getByText('Offline').waitFor({ state: 'detached' });
      await me.click();
      await page.waitForURL(/\/avatars\/sam/);
      same(await me.getAttribute('aria-current'), 'page', 'where somebody is');
      await page.locator('.nb-you-bell').click();
      await page.waitForURL(/\/notices$/);
      same(await page.locator('.nb-you-bell').getAttribute('aria-current'), 'page', 'where somebody is then');
    },
  },
  {
    name: 'sidebar: the buttons of a window on a Mac have their place, also while the list scrolls', at: '/at/projects/api?mac', on: small,
    async run(page) {
      const search = page.locator('.nb-side').getByRole('button', { name: /^Search/ });
      await search.waitFor();
      const at = async () => { const [bar, first] = [await page.locator('.nb-titlebar').boundingBox(), await search.boundingBox()]; must(bar !== null && first !== null, 'something is gone'); return [bar.y, bar.height, first.y]; };
      same(await at(), [0, 52, 52], 'where they are');
      await page.locator('.nb-side-list').evaluate((el) => { el.scrollTop = 150; });
      same(await at(), [0, 52, 52], 'where they are after scrolling');
      must((await page.locator('.nb-titlebar').boundingBox())!.width > 150, 'there is little to hold the window by');
    },
  },
];
