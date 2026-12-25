import type { Page } from 'playwright';
import { type Bench, type Check, goTo, must, same, text } from './try.ts';

const bar = (page: Page) => page.locator('.ed-keys');
const tool = (page: Page, name: string) => bar(page).getByRole('button', { name, exact: true });
/** On Android the page gets smaller when the keyboard comes. */
const keyboard = (page: Page, open: boolean) => page.setViewportSize({ width: 390, height: open ? 500 : 844 });
/** On an iPhone only the part that can be seen does. */
const iphone = (page: Page, height: number) => page.evaluate((now) => {
  const seen = window.visualViewport;
  if (!seen) throw new Error('no visual viewport');
  Object.defineProperty(seen, 'height', { configurable: true, value: now });
  seen.dispatchEvent(new Event('resize'));
}, height);

export const PHONE_CHECKS: Check[] = [
  {
    name: 'phone: the bar above the keyboard does what keys cannot',
    at: 'brief',
    phone: true,
    async run(page) {
      same(await bar(page).count(), 0, 'a bar without a keyboard');
      await page.locator('.cm-line', { hasText: 'See who has the boat' }).tap();
      await keyboard(page, true);
      await bar(page).waitFor();
      const box = await bar(page).boundingBox();
      same([box?.x, box?.width, (box?.y ?? 0) + (box?.height ?? 0)], [0, 390, 500], 'its place');
      await goTo(page, 'See who has the boat right now');
      await tool(page, 'More indentation').tap();
      must((await text(page)).includes('\n  - See who has the boat right now'), 'not deeper');
      await tool(page, 'Checklist').tap();
      must((await text(page)).includes('\n  - [ ] See who has the boat right now'), 'not a task');
      must(await page.evaluate(() => document.activeElement?.closest('.cm-content') !== null), 'the focus is gone, and with it the keyboard');
      await tool(page, 'Undo').tap();
      await tool(page, 'Undo').tap();
      must((await text(page)).includes('\n- See who has the boat right now'), 'not undone');
      // The menu opens above it, and the keyboard stays.
      await bar(page).locator('.ed-bar-style').tap();
      const menu = await page.locator('.ed-menu').boundingBox();
      must(menu !== null && menu.y >= 0 && menu.y + menu.height <= 452, `the menu is at ${JSON.stringify(menu)}`);
      await page.getByRole('menuitem', { name: 'Small heading' }).tap();
      must((await text(page)).includes('### See who has the boat right now'), await text(page));
      await tool(page, 'Put the keyboard away').tap();
      await bar(page).waitFor({ state: 'detached' });
    },
  },
  {
    name: 'phone: on an iPhone the bar follows what can be seen, and so does the cursor',
    at: 'brief',
    phone: true,
    async run(page) {
      await page.evaluate(() => {
        const { editor } = window as unknown as Bench;
        editor.goTo(editor.text.slice(0, editor.text.indexOf('Payments')).split('\n').length);
      });
      await page.locator('.cm-line', { hasText: 'Payments' }).tap();
      await goTo(page, 'Payments can wait.');
      await iphone(page, 480);
      await bar(page).waitFor();
      const box = await bar(page).boundingBox();
      same((box?.y ?? 0) + (box?.height ?? 0), 480, 'its place');
      await page.keyboard.type(' Yes');
      await page.waitForFunction(() => {
        const at = getSelection()?.getRangeAt(0).getBoundingClientRect();
        return at !== undefined && at.bottom > 0 && at.bottom <= 430;
      });
      // The address bar of the browser comes and goes, and is no keyboard.
      await iphone(page, 780);
      await bar(page).waitFor({ state: 'detached' });
    },
  },
  {
    name: 'phone: in code it has the signs, and closes brackets',
    at: 'code',
    phone: true,
    async run(page) {
      await page.locator('.cm-line', { hasText: 'open = true;' }).tap();
      await goTo(page, 'open = true;');
      await keyboard(page, true);
      await tool(page, '{').tap();
      must((await text(page)).includes('open = true;{}'), 'no bracket, or not closed');
      await tool(page, 'More indentation').tap();
      must((await text(page)).includes('\n    open = true;{}'), 'not deeper');
    },
  },
  {
    name: 'phone: in a table it works on the cell',
    at: 'brief',
    phone: true,
    async run(page) {
      const cell = page.locator('td', { hasText: 'Small' });
      await cell.scrollIntoViewIfNeeded();
      await cell.tap();
      await keyboard(page, true);
      await bar(page).waitFor();
      await page.keyboard.press('ControlOrMeta+a');
      await tool(page, 'Bold').tap();
      must((await text(page)).includes('| **Small** |'), await text(page).then((all) => all.slice(all.indexOf('| Boat'), all.indexOf('| Boat') + 160)));
      must(await tool(page, 'Checklist').isDisabled(), 'a list in a cell');
    },
  },
];
