import type { BrowserContextOptions, Page } from 'playwright';

export interface Check {
  name: string;
  at: string;
  on: BrowserContextOptions;
  /** Throws if something is wrong. May return a measurement to print. */
  run: (page: Page) => Promise<string | void>;
  alone?: true;
}

export function must(ok: boolean, why: string): asserts ok {
  if (!ok) throw new Error(why);
}

export const same = <T>(got: T, want: T, what: string) =>
  must(JSON.stringify(got) === JSON.stringify(want), `${what}: got ${JSON.stringify(got)}, wanted ${JSON.stringify(want)}`);

/** Every choice in the open menu. Closes it again. */
export async function menu(page: Page): Promise<string[]> {
  await page.locator('[role=menu]').waitFor();
  const all = await page.locator('[role=menu] [role^=menuitem]').allInnerTexts();
  await page.keyboard.press('Escape');
  await page.locator('[role=menu]').waitFor({ state: 'detached' });
  return all.map((one) => one.split('\n')[0] ?? '');
}

/** Puts a finger down, waits, and lifts it. Moves it first if asked to. */
export async function touch(page: Page, x: number, y: number, { hold = 60, dy = 0 } = {}) {
  const client = await page.context().newCDPSession(page);
  await client.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
  for (let i = 1; i <= 6 && dy !== 0; i++) {
    await client.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x, y: y + (dy * i) / 6 }] });
    await page.waitForTimeout(16);
  }
  await page.waitForTimeout(hold);
  await client.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
}

/** Wheels through a page and measures the time between frames. */
export async function scrollFrames(page: Page, seconds = 3): Promise<{ typical: number; slow: number; worst: number; frames: number }> {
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
  const end = Date.now() + seconds * 1000;
  while (Date.now() < end) await page.mouse.wheel(0, 900);
  const times = await page.evaluate(() => (window as unknown as { times: number[] }).times.slice(2));
  const sorted = times.toSorted((a, b) => a - b);
  const at = (part: number) => Math.round((sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * part))] ?? 0) * 10) / 10;
  return { typical: at(0.5), slow: at(0.99), worst: at(1), frames: times.length };
}
