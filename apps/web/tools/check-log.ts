// The page of a log.

import { type Check, desktop, must, phone, same, scrollFrames } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const still = { reducedMotion: 'reduce' } as const;
type Wire = { run: (op: string, input: unknown) => Promise<{ entry: { ref: string } }> };
const run = (page: Page, op: string, input: unknown) => page.evaluate(([what, sent]) => (window as unknown as { wire: Wire }).wire.run(String(what), sent), [op, input] as const);

const clock = (i: number) => `2026-12-25T${String(8 + Math.floor(i / 3600)).padStart(2, '0')}:${String(Math.floor(i / 60) % 60).padStart(2, '0')}:${String(i % 60).padStart(2, '0')}Z`;
const line = (i: number) => `${clock(i)} ${i % 50 === 0 ? 'ERROR' : i % 10 === 0 ? 'WARN ' : 'INFO '} tide ${i}`;
const SAME = Array.from({ length: 72 }, (_, i) => `${clock(20_000 + i)} WARN  no answer, trying again`);
/** Numbered lines, 72 that differ only in the time, and a stack trace. */
const text = (from: number, to: number) => Array.from({ length: to - from }, (_, i) => `${line(from + i)}\n`).join('');
const TIDE = `${text(0, 20_000)}${SAME.join('\n')}\n${clock(20_100)} ERROR it broke\njava.lang.IllegalStateException: no tide\n\tat com.tide.Harbor.open(Harbor.java:12)\n${text(20_200, 20_210)}`;

const open = async (page: Page, name = 'tide.log', said = TIDE) => {
  const { entry: { ref } } = await run(page, 'create', { in: 'node:api', name, text: said });
  await page.locator(`[role=row]:has(b:text-is("${name}"))`).dblclick();
  await page.getByRole('log').waitFor();
  return ref;
};
const inSight = (page: Page, words: string) => page.waitForFunction((want) => {
  const box = document.querySelector('.log-scroll')?.getBoundingClientRect();
  return box !== undefined && [...document.querySelectorAll('.log-row')].some((row) => {
    const at = row.getBoundingClientRect();
    return at.top >= box.top - 2 && at.bottom <= box.bottom + 2 && row.querySelector('.log-text')?.textContent?.includes(want);
  });
}, words, { timeout: 8000 });
/** The first line that is seen whole. */
const top = (page: Page) => page.evaluate(() => {
  const box = document.querySelector('.log-scroll')!.getBoundingClientRect();
  return [...document.querySelectorAll('.log-row')].find((row) => row.getBoundingClientRect().top >= box.top)?.querySelector('.log-text')?.textContent ?? '';
});
const follows = (page: Page) => page.getByRole('button', { name: 'Follow the end' }).getAttribute('aria-pressed');

export const LOG: Check[] = [
  {
    name: 'log: opens at its end, follows it, and stops when somebody scrolls up', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      const ref = await open(page);
      await inSight(page, 'tide 20209');
      same(await follows(page), 'true', 'follows');
      await run(page, 'write', { ref, text: `${TIDE}${text(20_210, 20_300)}` });
      await inSight(page, 'tide 20299');
      await page.locator('.log-scroll').hover();
      await page.mouse.wheel(0, -900);
      await page.waitForFunction(() => document.querySelector('[aria-label="Follow the end"]')?.getAttribute('aria-pressed') === 'false');
      await page.waitForTimeout(500);
      const before = await top(page);
      await run(page, 'write', { ref, text: `${TIDE}${text(20_210, 20_400)}` });
      await page.waitForTimeout(400);
      same(await top(page), before, 'the line at the top');
      await page.getByRole('button', { name: 'To the end' }).click();
      await inSight(page, 'tide 20399');
      same(await follows(page), 'false', 'going to the end is not following');
      await page.getByRole('button', { name: 'Follow the end' }).click();
      await run(page, 'write', { ref, text: 'a new day\n' });
      await inSight(page, 'a new day');
      await page.getByText('The file was replaced, and this is the new one.').waitFor();
    },
  },
  {
    name: 'log: lines that differ only in the time are one, and open', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      const fold = page.getByRole('button', { name: '72 times the same. Show all of them' });
      await fold.waitFor();
      same(await page.locator('.log-text', { hasText: 'no answer' }).count(), 1, 'lines');
      await fold.click();
      await page.waitForFunction(() => [...document.querySelectorAll('.log-text')].filter((one) => one.textContent?.includes('no answer')).length > 20);
      await page.getByRole('button', { name: '72 times the same. Show them as one' }).click();
      await fold.waitFor();
      // A step of a stack trace is as bad as its line.
      same(await page.locator('.log-row', { hasText: 'Harbor.java:12' }).getAttribute('data-level'), 'error', 'level');
      await page.locator('.log-text', { hasText: 'tide 20205' }).click();
      await page.locator('.log-foot').getByText(/1 s after the line before/).waitFor();
    },
  },
  {
    name: 'log: words are found in all of it, folded and far away', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      await inSight(page, 'tide 20209');
      await page.keyboard.press('ControlOrMeta+f');
      await page.keyboard.type('TIDE 77');
      await page.getByText('111 of 111 lines').waitFor();
      await inSight(page, 'tide 7799');
      // From the end up, and around.
      await page.keyboard.press('Enter');
      await page.getByText('110 of 111 lines', { exact: true }).waitFor();
      await page.keyboard.press('Shift+Enter');
      await page.keyboard.press('Shift+Enter');
      await page.getByText('1 of 111 lines', { exact: true }).waitFor();
      await inSight(page, 'tide 77');
      await page.keyboard.press('Enter');
      await inSight(page, 'tide 7799');
      await page.getByRole('searchbox').fill('trying again');
      await page.getByText('1 of 72 lines', { exact: true }).waitFor();
      // The last of them is folded away, and opens.
      await page.getByRole('button', { name: 'The one before' }).click();
      await page.getByText('72 of 72 lines').waitFor();
      await inSight(page, clock(20_071));
      await page.getByRole('button', { name: 'Match case' }).click();
      await page.getByRole('searchbox').fill('TIDE');
      await page.getByText('Nothing found').waitFor();
    },
  },
  {
    name: 'log: a time can be gone to, and both ends', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      await inSight(page, 'tide 20209');
      await page.getByRole('button', { name: 'Go to the start' }).click();
      await inSight(page, 'tide 0');
      await page.locator('.log-scroll').focus();
      await page.keyboard.press('End');
      await inSight(page, 'tide 20209');
      await page.getByRole('button', { name: 'Go to a time' }).click();
      await page.getByRole('dialog').getByRole('button', { name: 'Go there' }).click();
      await page.getByRole('dialog').waitFor({ state: 'detached' });
      must((await page.locator('.log-row[data-chosen]').count()) === 1, 'no line is chosen');
    },
  },
  {
    name: 'log: a phone wraps long lines, and none is cut off', at: '/at/projects/api', on: { ...phone, ...still },
    async run(page) {
      const long = `${clock(1)} INFO  ${'the harbor is quiet '.repeat(20)}end`;
      await run(page, 'create', { in: 'node:api', name: 'tide.log', text: `${text(0, 3000)}${long}\n${line(3001)}\n` });
      await page.getByText('tide.log').first().click();
      await inSight(page, 'tide 3001');
      const wide = await page.locator('.log-scroll').evaluate((el) => [el.scrollWidth, el.clientWidth]);
      same(wide[0], wide[1], 'width');
      const rows = await page.locator('.log-row').evaluateAll((all) => all.map((one) => [one.getBoundingClientRect().top, one.getBoundingClientRect().bottom]));
      for (const [i, row] of rows.entries()) if (i > 0) must(Math.abs((row[0] ?? 0) - (rows[i - 1]?.[1] ?? 0)) < 1, 'rows have gaps or lie on each other');
    },
  },
  {
    name: 'log: scrolling a long one is smooth', at: '/at/projects/api', on: { ...desktop, deviceScaleFactor: 2 }, alone: true,
    async run(page) {
      await open(page);
      await inSight(page, 'tide 20209');
      await page.getByRole('button', { name: 'Go to the start' }).click();
      await inSight(page, 'tide 0');
      await page.locator('.log-scroll').hover();
      const { typical, slow, frames } = await scrollFrames(page);
      const drawn = await page.locator('.log-row').count();
      must(drawn > 0 && drawn < 160, `${drawn} rows are drawn`);
      return `${drawn} drawn, ${frames} frames, ${typical} ms typical, ${slow} ms slowest 1%`;
    },
  },
  {
    name: 'log: a text that is one opens as one, and can still be written', at: '/at/projects/api', on: { ...desktop, ...still },
    async run(page) {
      await open(page, 'what the boat said.txt', text(0, 40));
      await inSight(page, 'tide 39');
      await page.getByRole('button', { name: 'Show how it is written' }).click();
      await page.getByRole('textbox', { name: 'what the boat said.txt' }).waitFor();
      await page.getByRole('button', { name: 'Show the log' }).click();
      await inSight(page, 'tide 39');
    },
  },
];
