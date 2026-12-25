// How the editor holds up with a page of 1 MB and code of 50,000 lines. Runs one
// thing at a time, and says how busy the computer was.
//   pnpm measure            in Chromium
//   pnpm measure webkit

import { cpus, loadavg } from 'node:os';
import type { Page } from 'playwright';
import { BROWSERS, DESKTOP, start } from './site.ts';
import type { Bench } from './try.ts';

const name = process.argv.slice(2).find((one) => one in BROWSERS) ?? 'chromium';
const site = await start([name], { blur: true });
const at = (times: number[], part: number) => {
  const sorted = times.toSorted((a, b) => a - b);
  return Math.round((sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * part))] ?? 0) * 10) / 10;
};
const say = (times: number[]) => `${at(times, 0.5)} ms typical, ${at(times, 0.95)} ms for the slowest 5%`;

/** What one letter costs, from the change to the page being laid out again. */
const typing = (page: Page, where: number) => page.evaluate(async (part) => {
  const { view } = (window as unknown as Bench).editor;
  const { doc } = view.state;
  let line = doc.lineAt(Math.floor(doc.length * part));
  // A line with words on it.
  while (!/^(?:The boat|  const speed)/.test(line.text)) line = doc.line(line.number + 1);
  view.dispatch({ selection: { anchor: line.from + 14 }, scrollIntoView: true, userEvent: 'select' });
  await new Promise((done) => setTimeout(done, 700));
  const times: number[] = [];
  for (let i = 0; i < 80; i++) {
    await new Promise(requestAnimationFrame);
    const start = performance.now();
    view.dispatch({ ...view.state.replaceSelection('abcdefgh '.charAt(i % 9)), userEvent: 'input.type' });
    view.contentDOM.getBoundingClientRect();
    times.push(performance.now() - start);
  }
  return times;
}, where);

/** The time between frames while the wheel turns. */
async function scrolling(page: Page): Promise<number[]> {
  await page.mouse.move(500, 500);
  await page.evaluate(() => {
    const times: number[] = [];
    let last = performance.now();
    const tick = (now: number) => {
      times.push(now - last);
      last = now;
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
    Object.assign(window, { times });
  });
  const end = Date.now() + 3000;
  while (Date.now() < end) {
    await page.mouse.wheel(0, 700);
    await page.waitForTimeout(8);
  }
  return page.evaluate(() => (window as unknown as { times: number[] }).times.slice(2));
}

console.log(`${name}, load ${loadavg()[0]?.toFixed(0)} on ${cpus().length} cores`);
for (const [id, what] of [['book', 'A page of 1 MB'], ['long', 'Code of 50,000 lines']] as const) {
  const wrong: string[] = [];
  const big = await site.open(name, id, DESKTOP, wrong);
  await big.waitForFunction(() => performance.getEntriesByName('opened').length > 0);
  const opened = await big.evaluate(() => performance.getEntriesByName('opened')[0]?.duration ?? 0);
  console.log(`${what}`);
  console.log(`  opening         ${Math.round(opened)} ms`);
  console.log(`  a letter, near the start   ${say(await typing(big, 0.01))}`);
  console.log(`  a letter, in the middle    ${say(await typing(big, 0.5))}`);
  console.log(`  a letter, near the end     ${say(await typing(big, 0.97))}`);
  await big.evaluate(() => (window as unknown as Bench).editor.goTo(1));
  await big.waitForTimeout(300);
  const frames = await scrolling(big);
  console.log(`  a frame while scrolling    ${say(frames)}, ${frames.length} frames in 3 s`);
  if (wrong.length > 0) console.log(wrong.join('\n'));
  await big.context().close();
}
await site.close();
