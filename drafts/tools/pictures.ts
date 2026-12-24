// Takes a picture of every case, on a desktop and a phone, light and dark.
//   pnpm pictures            all of them
//   pnpm pictures tree-many  only the ones whose name starts with this

import { mkdir } from 'node:fs/promises';
import { SCREENS } from '../src/cases.ts';
import { desktop, few, phone, start } from './site.ts';

const only = process.argv.slice(2).filter((one) => one !== '--');
const cases = SCREENS.flatMap((screen) => screen.cases).filter((one) => only.length === 0 || only.some((start) => one.id.startsWith(start)));
const jobs = cases.flatMap((one) => [desktop, phone].flatMap((size) => (['light', 'dark'] as const).map((colorScheme) => ({ one, size, colorScheme }))));

const folder = new URL('../pictures/', import.meta.url).pathname;
await mkdir(folder, { recursive: true });
const site = await start();
const wrong: string[] = [];

await few(jobs, 6, async ({ one, size, colorScheme }) => {
  const page = await site.open(one.to, { ...size, colorScheme, reducedMotion: 'reduce' }, wrong);
  await page.waitForTimeout(150);
  const name = `${one.id}-${size === phone ? 'phone' : 'desktop'}-${colorScheme}`;
  const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  if (wide > 0) wrong.push(`${name}: scrolls ${wide}px sideways`);
  await page.screenshot({ path: `${folder}${name}.png` });
  await page.context().close();
});
await site.close();

console.log(`${jobs.length} pictures in ${folder}`);
if (wrong.length > 0) {
  console.error(wrong.join('\n'));
  process.exitCode = 1;
}
