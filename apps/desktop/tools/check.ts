// Uses the window of the tray like a person: `pnpm --dir apps/desktop check`

import { type Check, menu, must, runChecks, same, start } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const on = { viewport: { width: 372, height: 560 } };
const asked = (page: Page) => page.evaluate(() => (window as unknown as { asked: unknown[] }).asked);

const checks: Check[] = [
  {
    name: 'a button hands back to Rust what came from it', at: 'stuck', on,
    async run(page) {
      await page.getByRole('button', { name: 'Put them back' }).click();
      same(await asked(page), [['does', { do: 'decide', folder: 'folder-Harbor photos', what: 'put_back' }]], 'asked');
      await page.getByRole('button', { name: 'Put them back' }).waitFor({ state: 'detached' });
    },
  },
  {
    name: 'pause has three lengths, and there is a way to go on', at: 'moving', on,
    async run(page) {
      await page.getByRole('button', { name: 'Pause' }).click();
      same(await menu(page), ['For an hour', 'Until tomorrow', 'Until I go on'], 'lengths');
      await page.getByRole('button', { name: 'Pause' }).click();
      await page.getByRole('menuitem', { name: 'Until tomorrow' }).click();
      await page.getByRole('heading', { name: 'Paused' }).waitFor();
      await page.getByRole('button', { name: 'Go on' }).click();
      await page.getByRole('heading', { name: 'Everything is in step' }).waitFor();
      same(await asked(page), [['pause', 'morning'], ['pause', null]], 'asked');
    },
  },
  {
    name: 'starting with the computer is off until somebody switches it on', at: 'in-step', on,
    async run(page) {
      const more = page.getByRole('button', { name: /^More/ }).first();
      await more.click();
      const start = page.getByRole('menuitemcheckbox', { name: 'Start with this computer' });
      same(await start.getAttribute('aria-checked'), 'false', 'at first');
      await start.click();
      same(await asked(page), [['starts', true]], 'asked');
      await page.keyboard.press('Escape');
      if (await page.locator('[role=menu]').count() === 0) await more.click();
      same(await start.getAttribute('aria-checked'), 'true', 'after that');
    },
  },
  {
    name: 'news from Rust show up by themselves', at: 'in-step', on,
    async run(page) {
      await page.evaluate(() => (window as unknown as { change: (to: object) => void }).change({ title: '2 things on their way' }));
      await page.getByRole('heading', { name: '2 things on their way' }).waitFor();
    },
  },
  {
    name: 'signed out has one thing to do', at: 'signed-out', on,
    async run(page) {
      await page.getByRole('button', { name: 'Sign in' }).click();
      same(await asked(page), [['does', { do: 'sign_in' }]], 'asked');
    },
  },
  {
    name: 'Escape closes a menu first and the window after that', at: 'in-step', on,
    async run(page) {
      await page.getByRole('button', { name: 'Pause' }).click();
      await page.locator('[role=menu]').waitFor();
      await page.keyboard.press('Escape');
      await page.locator('[role=menu]').waitFor({ state: 'detached' });
      same(await asked(page), [], 'asked');
      await page.keyboard.press('Escape');
      same(await asked(page), [['close']], 'asked');
    },
  },
  {
    name: 'the keyboard reaches everything', at: 'stuck', on,
    async run(page) {
      const reached = new Set<string>();
      for (let i = 0; i < 40; i++) {
        await page.keyboard.press('Tab');
        reached.add(await page.evaluate(() => document.activeElement?.getAttribute('aria-label') ?? document.activeElement?.textContent ?? ''));
      }
      for (const name of ['Pause', 'Put them back', 'Move them to the trash', 'Got it']) must([...reached].some((one) => one.includes(name)), `${name} is not reached: ${[...reached].join(' | ')}`);
    },
  },
];

await runChecks(checks, await start((to) => `tray.html?scene=${to}`));
