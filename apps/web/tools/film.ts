// Pictures of a screen while it comes in, each at a moment of its animations and not
// of the clock, so a busy computer takes the same ones. WebKit leaves the sidebar out of
// them on a desktop, because the change of pages is held. It is there in real time.
//   pnpm film             a page, a note, a chat and a week, in both sizes
//   pnpm film week        only the ones with this in their name
//   BROWSER=webkit pnpm film

import { mkdir } from 'node:fs/promises';
import { desktop, phone, start } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const inApp = (page: Page, to: string) => page.evaluate((path) => {
  history.pushState({ step: 1 }, '', path);
  dispatchEvent(new PopStateEvent('popstate', { state: { step: 1 } }));
}, to);
/** From one page to another, the way a press does it. */
const FILMS: Readonly<Record<string, { from: string; to: string }>> = {
  me: { from: '/at/projects', to: '/at/avatars/dana' },
  note: { from: '/apps/notes', to: '/at/projects/api/README.md' },
  chat: { from: '/at/projects', to: '/apps/chat/harbor' },
  week: { from: '/apps/calendar/week/2026-12-14', to: '/apps/calendar/week/2026-12-21' },
  folder: { from: '/notices', to: '/at/projects/api' },
};
const TIMES = [0, 60, 120, 200, 400];

const only = process.argv.slice(2).filter((one) => one !== '--');
const folder = new URL('../pictures/film/', import.meta.url).pathname;
await mkdir(folder, { recursive: true });
const site = await start((to) => to.slice(1), { mode: 'made-up' });
const kind = process.env.BROWSER === 'webkit' ? 'webkit' : 'chromium';
const queue = Object.entries(FILMS).filter(([one]) => only.length === 0 || only.some((word) => one.includes(word))).flatMap(([name, way]) => [desktop, phone].map((size) => ({ name, size, ...way })));
await Promise.all(Array.from({ length: 3 }, async () => {
  for (let one = queue.shift(); one; one = queue.shift()) {
    const { name, size, from, to } = one;
    const wrong: string[] = [];
    const page = await site.open(`${from}?me=dana&wait=15`, { ...size, colorScheme: 'light' }, wrong);
    const there = () => page.waitForFunction(() => document.querySelector('.nb-main .nb-bar') && !document.querySelector('.nb-main :is(.nb-loading, [aria-busy=true])'), undefined, { timeout: 60_000 });
    await there();
    await page.waitForTimeout(900);
    // Whatever begins is held before it moves, also what comes a frame later.
    await page.evaluate(() => {
      const hold = () => {
        for (const one of document.getAnimations()) {
          if (one.effect?.getTiming().iterations !== 1 || one.playState === 'paused') continue;
          one.pause();
          one.currentTime = 0;
        }
        requestAnimationFrame(hold);
      };
      requestAnimationFrame(hold);
    });
    await inApp(page, to);
    await page.waitForTimeout(500);
    await there();
    await page.waitForTimeout(500);
    for (const at of TIMES) {
      await page.evaluate((ms) => { for (const one of document.getAnimations()) if (one.effect?.getTiming().iterations === 1) { one.pause(); one.currentTime = ms; } }, at);
      await page.screenshot({ path: `${folder}${name}-${size === phone ? 'phone' : 'desktop'}-${kind}-${String(at).padStart(3, '0')}.png`, timeout: 60_000 });
    }
    if (wrong.length > 0) console.error(name, wrong.join('\n'));
    await page.context().close();
  }
}));
await site.close();
console.log(folder);
