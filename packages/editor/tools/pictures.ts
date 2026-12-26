// Takes a picture of every case, on a desktop and a phone, light and dark.
//   pnpm pictures          all of them
//   pnpm pictures code     only the ones whose name starts with this

import { mkdir } from 'node:fs/promises';
import { CASES } from '../bench/cases.ts';
import { DESKTOP, few, PHONE, start } from './site.ts';

const only = process.argv.slice(2).filter((one) => one !== '--');
// The one with others needs a server. tools/live.ts takes its picture.
const cases = CASES.filter((one) => one.is !== 'live' && (only.length === 0 || only.some((name) => one.id.startsWith(name))));
const jobs = cases.flatMap((one) => [DESKTOP, PHONE].flatMap((size) => (['light', 'dark'] as const).map((colorScheme) => ({ one, size, colorScheme }))));
const folder = new URL('../pictures/', import.meta.url).pathname;
await mkdir(folder, { recursive: true });
const site = await start(['chromium'], { blur: true });
const wrong: string[] = [];
await few(jobs, 8, async ({ one, size, colorScheme }) => {
  const name = `${one.id}-${size === PHONE ? 'phone' : 'desktop'}-${colorScheme}`;
  const said: string[] = [];
  const page = await site.open('chromium', one.id, { ...size, deviceScaleFactor: 2, colorScheme, reducedMotion: 'reduce' }, said);
  // Languages and pictures arrive after the text.
  await page.waitForTimeout(400);
  const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  if (wide > 0) said.push(`scrolls ${wide}px sideways`);
  await page.screenshot({ path: `${folder}${name}.png` });
  await page.context().close();
  wrong.push(...said.map((one) => `${name}: ${one}`));
});
await site.close();
console.log(`${jobs.length} pictures in ${folder}`);
if (wrong.length > 0) {
  console.error(wrong.join('\n'));
  process.exitCode = 1;
}
