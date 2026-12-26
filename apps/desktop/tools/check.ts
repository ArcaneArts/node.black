// Uses the window of the tray like a person: `pnpm --dir apps/desktop check`

import { type Check, menu, must, phone, runChecks, same, start } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const on = { viewport: { width: 372, height: 560 } };
const asked = (page: Page) => page.evaluate(() => (window as unknown as { asked: unknown[] }).asked);

const checks: Check[] = [
  {
    name: 'a button hands back to Rust what came from it', at: 'stuck', on,
    async run(page) {
      await page.getByRole('button', { name: 'Put them back' }).click();
      same(await asked(page), [['does', { do: 'decide', folder: 'Harbor photos'.length, what: 'put_back' }]], 'asked');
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
    name: 'passing files directly says what is open, and can be turned off', at: 'in-step&near', on,
    async run(page) {
      const direct = page.getByRole('switch', { name: 'Pass files directly' });
      same(await direct.isChecked(), true, 'on at first');
      await page.getByText('listens at 192.168.1.20:4746').waitFor();
      await direct.click();
      await page.getByText('All files come from the server.').waitFor();
      same(await direct.isChecked(), false, 'on after that');
      same(await page.getByText('192.168.1.20').count(), 0, 'addresses that are said to be open');
      same(await asked(page), [['direct', false]], 'asked');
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
    name: 'a repository that somebody took off this computer comes back from its menu', at: 'in-step', on,
    async run(page) {
      await page.getByText('1 commit, 3 changed files not pushed').waitFor();
      await page.getByRole('button', { name: /^More for tide tables/ }).click();
      const now = await menu(page);
      must(now.includes('Bring it back') && !now.includes('Show the files'), `the menu has ${now.join(', ')}`);
      await page.getByRole('button', { name: /^More for tide tables/ }).click();
      await page.getByRole('menuitem', { name: 'Bring it back' }).click();
      await page.waitForFunction(() => (window as unknown as { asked: unknown[] }).asked.length > 0);
      same(await asked(page), [['does', { do: 'let_go', folder: 'tide tables'.length }]], 'asked');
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

const window_ = { viewport: { width: 1120, height: 760 } };
const did = (page: Page) => page.evaluate(() => (window as unknown as { did: unknown[] }).did);
const type = async (page: Page, text: string) => {
  await page.getByLabel('Address or invitation').fill(text);
  await page.getByRole('button', { name: 'Continue' }).click();
};
const first: Check[] = [
  {
    name: 'first: an address leads on, and the app belongs there before it does', at: 'where', on: window_,
    async run(page) {
      await type(page, 'files.example.org');
      await page.getByText('And on it goes.').waitFor();
      same(await did(page), [['find', 'files.example.org'], ['belong', 'https://files.example.org'], ['found', null]], 'did');
    },
  },
  {
    name: 'first: an invitation works in the same field', at: 'where', on: phone,
    async run(page) {
      await type(page, 'https://files.example.org/invite/tide-84-wren');
      await page.getByText('And on it goes.').waitFor();
      same((await did(page)).at(-1), ['found', 'tide-84-wren'], 'found');
    },
  },
  {
    name: 'first: without protection it takes a second press, for this address only', at: 'where', on: window_,
    async run(page) {
      await type(page, '192.168.1.20:4747');
      await page.getByText('Anybody on the same network can read').waitFor();
      same(await did(page), [['find', '192.168.1.20:4747']], 'after one press');
      // Another address starts from the beginning.
      await page.getByLabel('Address or invitation').fill('192.168.1.21:4747');
      await page.getByRole('button', { name: 'Continue' }).waitFor();
      await page.getByLabel('Address or invitation').fill('192.168.1.20:4747');
      await page.getByRole('button', { name: 'Continue' }).click();
      await page.getByRole('button', { name: 'Go on without protection' }).click();
      await page.getByText('And on it goes.').waitFor();
      same((await did(page)).slice(-2), [['belong', 'http://192.168.1.20:4747'], ['found', null]], 'after the second');
    },
  },
  {
    name: 'first: it goes on by itself when the connection is back', at: 'where', on: window_,
    async run(page) {
      await page.context().setOffline(true);
      await type(page, 'files.example.org');
      await page.getByText('This Mac has no connection.').waitFor();
      await page.context().setOffline(false);
      await page.getByText('And on it goes.').waitFor();
    },
  },
  {
    name: 'first: what does not work says why, and what was typed stays', at: 'where', on: window_,
    async run(page) {
      for (const [text, why] of [['gone.example.org', 'Nobody answers at gone.example.org'], ['news.example.org', 'it is not node.black'], ['hello', 'This is no address']] as const) {
        await type(page, text);
        await page.getByText(why).waitFor();
      }
      await type(page, 'old.example.org');
      await page.getByRole('heading', { name: 'The server is too old for this app' }).waitFor();
      await page.getByRole('button', { name: 'Use another address' }).click();
      same(await page.getByLabel('Address or invitation').inputValue(), 'old.example.org', 'the field');
      await type(page, 'new.example.org');
      await page.getByRole('heading', { name: 'This app is too old for the server' }).waitFor();
      same((await did(page)).filter((one) => (one as string[])[0] === 'belong'), [], 'belongs to one of them');
    },
  },
  {
    name: 'first: their own folder is chosen, and starting with the computer is not', at: 'keep', on: window_,
    async run(page) {
      await page.getByRole('switch', { name: /projects/ }).click();
      await page.getByRole('button', { name: 'Done' }).click();
      await page.getByText('And on it goes.').waitFor();
      same(await did(page), [['done', ['node:sam', 'node:projects'], false]], 'did');
    },
  },
  {
    name: 'first: more than fits cannot be chosen', at: 'keep-full', on: window_,
    async run(page) {
      await page.getByRole('switch', { name: /photos/ }).click();
      await page.getByText('216 GB do not fit.').waitFor();
      must(await page.getByRole('button', { name: 'Done' }).isDisabled(), 'Done can be pressed');
      await page.getByRole('switch', { name: /photos/ }).click();
      must(await page.getByRole('button', { name: 'Done' }).isEnabled(), 'Done cannot be pressed');
    },
  },
  {
    // Pressed too early it kept nothing, and nobody was ever asked again.
    name: 'first: nobody can finish before there is something to choose', at: 'keep-slow', on: window_,
    async run(page) {
      const done = page.getByRole('button', { name: 'Done' });
      await done.waitFor();
      must(await done.isDisabled(), 'Done can be pressed without a list');
      await page.evaluate(() => (window as unknown as { arrive: () => void }).arrive());
      await page.getByRole('switch', { name: /Your own folder/ }).waitFor();
      await done.click();
      await page.getByText('And on it goes.').waitFor();
      same(await did(page), [['done', ['node:sam'], false]], 'did');
    },
  },
  {
    name: 'first: without a server it goes on, and is asked again another time', at: 'keep-away', on: window_,
    async run(page) {
      await page.getByText('You are asked again the next time').waitFor();
      must(await page.getByRole('button', { name: 'Done' }).count() === 0, 'there is a Done with nothing to choose');
      await page.getByRole('button', { name: 'Not now' }).click();
      await page.getByText('And on it goes.').waitFor();
      same(await did(page), [], 'did');
    },
  },
  {
    name: 'first: once the server is back, it can be chosen after all', at: 'keep-away', on: window_,
    async run(page) {
      await page.getByRole('button', { name: 'Try again' }).click();
      await page.getByRole('switch', { name: /projects/ }).click();
      await page.getByRole('button', { name: 'Done' }).click();
      await page.getByText('And on it goes.').waitFor();
      same(await did(page), [['done', ['node:sam', 'node:projects'], false]], 'did');
    },
  },
];

const only = process.argv.slice(2);
if (!only.includes('first')) await runChecks(checks, await start((to) => `tray.html?scene=${to}`));
await runChecks(first, await start((to) => `look.html?at=${to}`));
