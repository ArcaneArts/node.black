// Takes a picture of the tray's window in every scene, light and dark.
//   pnpm --dir apps/desktop pictures          all of them
//   pnpm --dir apps/desktop pictures stuck    only this one

import { mkdir, readFile } from 'node:fs/promises';
import { start } from '@node-black/ui/testing';

const only = process.argv.slice(2).filter((one) => one !== '--');
const scenes = [
  ...Object.keys(JSON.parse(await readFile(new URL('../web/scenes.json', import.meta.url), 'utf8')) as object),
  // With another computer in the same network, and after an Admin turned passing files off.
  'in-step&near', 'in-step&all-off',
].filter((one) => only.length === 0 || only.includes(one));
const folder = new URL('../pictures/', import.meta.url).pathname;
await mkdir(folder, { recursive: true });
const site = await start((to) => `tray.html?scene=${to}`);
const wrong: string[] = [];

await Promise.all((['light', 'dark'] as const).map(async (colorScheme) => {
  for (const scene of scenes) {
    const page = await site.open(scene, { viewport: { width: 372, height: 560 }, deviceScaleFactor: 2, colorScheme, reducedMotion: 'reduce' }, wrong);
    // As high as Rust would make the window.
    await page.waitForFunction(() => 'fits' in window);
    await page.waitForTimeout(150);
    const height = await page.evaluate(() => (window as unknown as { fits: number }).fits);
    await page.setViewportSize({ width: 372, height: Math.min(620, Math.max(180, height)) });
    const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    if (wide > 0) wrong.push(`${scene}: scrolls ${wide}px sideways`);
    const over = await page.evaluate(() => { const it = document.querySelector('.nb-scroll')!; return it.scrollHeight - it.clientHeight; });
    if (height < 620 && over > 0) wrong.push(`${scene}: scrolls ${over}px, although all of it fits`);
    // What these are about is at the end.
    if (scene.includes('&')) await page.evaluate(() => { const it = document.querySelector('.nb-scroll')!; it.scrollTop = it.scrollHeight; });
    await page.waitForTimeout(100);
    await page.screenshot({ path: `${folder}${scene.replace('&', '-')}-${colorScheme}.png` });
    await page.context().close();
  }
}));
await site.close();
console.log(`${scenes.length * 2} pictures in ${folder}`);
if (wrong.length > 0) {
  console.error([...new Set(wrong)].join('\n'));
  process.exitCode = 1;
}
