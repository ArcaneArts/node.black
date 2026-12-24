// Takes pictures of the workbench, on a desktop and a phone, light and dark.
//   pnpm pictures              everything
//   pnpm pictures mail ask     only these screens and groups
//   pnpm pictures Browse       only this component

import { mkdir } from 'node:fs/promises';
import type { BrowserContextOptions } from 'playwright';
import type { Workbench } from '../workbench/main.tsx';
import { desktop, phone, start } from './site.ts';

const only = process.argv.slice(2).filter((one) => one !== '--');
interface Job { name: string; to: string; part?: string }

function jobsFrom({ sheets, screens }: Workbench): Job[] {
  const all: Job[] = [...Object.keys(sheets).map((id) => ({ name: `parts-${id}`, to: `/sheet/${id}` })), ...screens.map((id) => ({ name: `screen-${id}`, to: `/screen/${id}` }))];
  if (only.length === 0) return all;
  return only.flatMap((one) => {
    const sheet = Object.keys(sheets).find((id) => sheets[id]?.includes(one));
    const found = all.filter((job) => job.name.replace(/^\w+-/, '') === one);
    if (!sheet && found.length === 0) throw new Error(`There is no ${one}. Sheets: ${Object.keys(sheets).join(', ')}. Screens: ${screens.join(', ')}. Or the name of a component.`);
    return sheet ? [{ name: `part-${one}`, to: `/sheet/${sheet}`, part: one }] : found;
  });
}

const folder = new URL('../pictures/', import.meta.url).pathname;
await mkdir(folder, { recursive: true });
const site = await start();
const wrong: string[] = [];
let taken = 0;

// One page for each size and theme, which goes from one to the next.
await Promise.all([desktop, phone].flatMap((size) => (['light', 'dark'] as const).map(async (colorScheme) => {
  const options: BrowserContextOptions = { ...size, colorScheme, reducedMotion: 'reduce' };
  const page = await site.open('/sheet/marks', options, wrong);
  const jobs = jobsFrom(await page.evaluate(() => (window as unknown as { workbench: Workbench }).workbench));
  taken += jobs.length;
  for (const { name, to, part } of jobs) {
    const file = `${name}-${size === phone ? 'phone' : 'desktop'}-${colorScheme}`;
    await page.goto(`${site.base}#${to}`);
    await page.locator(to.startsWith('/sheet') ? '.wb' : '.nb-shell').waitFor();
    if (to.startsWith('/sheet')) {
      // The whole sheet, however long.
      const height = await page.evaluate(() => document.querySelector('.wb')?.scrollHeight ?? innerHeight);
      await page.setViewportSize({ width: size.viewport?.width ?? 1440, height: Math.min(height, 12_000) });
    }
    await page.waitForTimeout(120);
    const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    if (wide > 0) wrong.push(`${file}: scrolls ${wide}px sideways`);
    const target = part ? page.locator(`article[id="${part}"]`) : page;
    await target.screenshot({ path: `${folder}${file}.png` });
    if (size.viewport) await page.setViewportSize(size.viewport);
  }
  await page.context().close();
})));
await site.close();
console.log(`${taken} pictures in ${folder}`);
if (wrong.length > 0) {
  console.error([...new Set(wrong)].join('\n'));
  process.exitCode = 1;
}
