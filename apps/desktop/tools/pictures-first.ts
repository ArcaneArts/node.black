// Takes a picture of every page of the first start, in the window of the app and on a phone, light
// and dark: `pnpm --dir apps/desktop pictures`

import { mkdir } from 'node:fs/promises';
import { phone, start } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const folder = new URL('../pictures/', import.meta.url).pathname;
await mkdir(folder, { recursive: true });
const type = (text: string) => async (page: Page) => {
  await page.getByLabel('Address or invitation').fill(text);
  await page.getByRole('button', { name: 'Continue' }).click();
};
/** What to keep comes only on a computer. */
const pages: { id: string; at: string; then?: (page: Page) => Promise<void>; computer?: true }[] = [
  { id: 'where', at: 'where' },
  { id: 'where-nobody', at: 'where', then: type('gone.example.org') },
  { id: 'where-other', at: 'where', then: type('news.example.org') },
  { id: 'where-offline', at: 'where', then: async (page) => { await page.context().setOffline(true); await type('files.example.org')(page); } },
  { id: 'where-open', at: 'where', then: type('192.168.1.20:4747') },
  { id: 'server-old', at: 'where', then: type('old.example.org') },
  { id: 'app-old', at: 'where', then: type('new.example.org') },
  { id: 'keep', at: 'keep', computer: true },
  { id: 'keep-many', at: 'keep-many', computer: true, then: async (page) => { await page.getByRole('button', { name: /^Show all/ }).click(); } },
  { id: 'keep-full', at: 'keep-full', computer: true, then: async (page) => { await page.getByRole('switch', { name: /photos/ }).click(); } },
  { id: 'keep-away', at: 'keep-away', computer: true },
];
const site = await start((to) => `look.html?at=${to}`);
const wrong: string[] = [];
const sizes = { computer: { viewport: { width: 1120, height: 760 }, deviceScaleFactor: 2 }, phone };

await Promise.all((['computer', 'phone'] as const).flatMap((size) => (['light', 'dark'] as const).map(async (colorScheme) => {
  for (const { id, at, then, computer } of pages) {
    if (computer && size === 'phone') continue;
    const name = `first-${id}-${size}-${colorScheme}`;
    const page = await site.open(at, { ...sizes[size], colorScheme, reducedMotion: 'reduce' }, wrong);
    page.setDefaultTimeout(8000);
    try {
      await then?.(page);
      await page.waitForTimeout(200);
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      if (wide > 0) wrong.push(`${name}: scrolls ${wide}px sideways`);
    } catch (e) {
      wrong.push(`${name}: ${e instanceof Error ? e.message.split('\n')[0] : String(e)}`);
    }
    await page.screenshot({ path: `${folder}${name}.png` });
    await page.context().close();
  }
})));
await site.close();
console.log(`the first start is in ${folder}`);
if (wrong.length > 0) {
  console.error([...new Set(wrong)].join('\n'));
  process.exitCode = 1;
}
