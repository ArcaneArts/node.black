// Takes a picture of every case, on a desktop and a phone, light and dark.
//   pnpm pictures              all of them
//   pnpm pictures tree-many    only the ones whose name starts with this

import { mkdir } from 'node:fs/promises';
import { desktop, phone, start } from '@node-black/ui/testing';
import { CASES } from './cases.ts';

const only = process.argv.slice(2).filter((one) => one !== '--');
const cases = CASES.filter((one) => only.length === 0 || only.some((start) => one.id.startsWith(start)));
const folder = new URL('../pictures/', import.meta.url).pathname;
await mkdir(folder, { recursive: true });
const site = await start((to) => to.slice(1), { mode: 'made-up' });
const wrong: string[] = [];

// One after the other for each size and theme, and those four side by side.
await Promise.all([desktop, phone].flatMap((size) => (['light', 'dark'] as const).map(async (colorScheme) => {
  for (const { id, to, then } of cases) {
    const name = `${id}-${size === phone ? 'phone' : 'desktop'}-${colorScheme}`;
    const page = await site.open(to, { ...size, colorScheme, reducedMotion: 'reduce' }, wrong);
    page.setDefaultTimeout(8000);
    try {
      if (!to.includes('slow')) {
        await page.locator('.nb-bar h1, .nb-front h1').first().waitFor();
        await page.waitForFunction(() => document.querySelector('.nb-loading') === null);
      } else await page.waitForTimeout(600); // Until then nothing is drawn of a wait.
      await page.waitForTimeout(250);
      await then?.(page, size === phone);
      await page.waitForTimeout(150);
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      if (wide > 0) wrong.push(`${name}: scrolls ${wide}px sideways`);
    } catch (e) {
      wrong.push(`${name}: ${e instanceof Error ? e.message.split('\n')[0] : String(e)}`);
    }
    await page.screenshot({ path: `${folder}${name}.png`, timeout: 60_000 });
    await page.context().close();
  }
})));
await site.close();
console.log(`${cases.length * 4} pictures in ${folder}`);
if (wrong.length > 0) {
  console.error([...new Set(wrong)].join('\n'));
  process.exitCode = 1;
}
