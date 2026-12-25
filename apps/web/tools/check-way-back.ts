// The way back out of the trash, links, and what a screen is called.

import { type Check, desktop, menu, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const row = (name: string) => `[role=row]:has(b:text-is("${name}"))`;
const other = (page: Page, user: string, op: string, input: unknown) => page.evaluate(([who, what, sent]) => (window as unknown as { wire: { other: (...all: unknown[]) => Promise<unknown> } }).wire.other(who, what, sent), [user, op, input] as const);
const heading = (page: Page, name: string) => page.getByRole('heading', { name, level: 1, exact: true }).waitFor();

export const WAY_BACK: Check[] = [
  {
    name: 'trash: found by itself, and what is in it goes back', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('README.md')).click();
      await page.getByRole('treegrid').focus();
      await page.keyboard.press('Backspace');
      await page.locator(row('README.md')).waitFor({ state: 'detached' });
      // Without the message at the bottom, which is gone after a moment.
      await page.locator('.nb-side').getByRole('link', { name: 'Trash' }).click();
      await heading(page, 'Trash');
      await page.locator(row('README.md')).click({ button: 'right' });
      same(await menu(page), ['Open', 'Put back', 'Delete for good'], 'menu');
      await page.locator(row('README.md')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Put back' }).click();
      await page.getByText('README.md is back in api').waitFor();
      await page.locator(row('README.md')).waitFor({ state: 'detached' });
      await page.goBack();
      await page.locator(row('README.md')).waitFor();
    },
  },
  {
    name: 'trash: deleting for good says so first, and Escape keeps it', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('README.md')).click();
      await page.getByRole('treegrid').focus();
      await page.keyboard.press('Backspace');
      await page.locator('.nb-side').getByRole('link', { name: 'Trash' }).click();
      const ask = async () => {
        await page.locator(row('README.md')).click({ button: 'right' });
        await page.getByRole('menuitem', { name: 'Delete for good' }).click();
        await page.getByRole('dialog').getByText('cannot be taken back').waitFor();
      };
      await ask();
      await page.keyboard.press('Escape');
      await page.getByRole('dialog').waitFor({ state: 'detached' });
      must(await page.locator(row('README.md')).isVisible(), 'Escape deleted it');
      await ask();
      await page.getByRole('dialog').getByRole('button', { name: 'Delete for good' }).click();
      await page.getByText('README.md is gone').waitFor();
      await page.locator(row('README.md')).waitFor({ state: 'detached' });
    },
  },
  {
    name: 'trash: on a phone it is with the apps', at: '/apps', on: phone,
    async run(page) {
      await page.getByRole('link', { name: 'Trash' }).tap();
      await heading(page, 'Trash');
    },
  },
  {
    name: 'links: one opens what it leads to, and shows it beside the list', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('README.md')).waitFor();
      await other(page, 'dana', 'link', { to: '/projects/api/launch brief.md', in: '/projects/api', name: 'the brief' });
      await page.locator(row('the brief')).click();
      await page.getByText('Link to', { exact: false }).waitFor();
      await page.keyboard.press('Enter');
      await heading(page, 'launch brief.md');
      same(decodeURIComponent(new URL(page.url()).pathname), '/at/projects/api/launch brief.md', 'address');
      // Back returns to the folder, and not to the link that leads here again.
      await page.goBack();
      await heading(page, 'api');
    },
  },
  {
    name: 'titles: the tab is called what is on the screen', at: '/at/projects/api', on: desktop,
    async run(page) {
      const called = (name: string) => page.waitForFunction((want) => document.title.startsWith(want), name);
      await called('api');
      await page.locator(row('README.md')).dblclick();
      await called('README.md');
      await page.locator('.nb-side').getByRole('link', { name: 'Shared with me' }).click();
      await called('Shared with me');
    },
  },
  {
    name: 'bar: on a phone the faces never lie over the name', at: '/at/projects/boathouse/launch%20tasks', on: phone,
    async run(page) {
      await page.locator('.nb-bar-does').waitFor();
      await page.waitForTimeout(400);
      const [name, next] = await page.evaluate(() => {
        const first = [...document.querySelectorAll('.nb-bar-does > *')].find((one) => one.getBoundingClientRect().width > 0);
        return [document.querySelector('.nb-bar h1')?.getBoundingClientRect().right ?? 0, first?.getBoundingClientRect().left ?? 0];
      });
      must((name ?? 0) <= (next ?? 0), `the name ends at ${name}, and what is next to it begins at ${next}`);
    },
  },
];
