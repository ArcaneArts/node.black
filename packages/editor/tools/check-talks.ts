import type { Page } from 'playwright';
import type { Quote } from '../src/index.ts';
import { type Bench, type Check, goTo, must, press, same, text } from './try.ts';

type Talked = Bench & { chosen: string | null; choose: (id: string | null) => void };
const words = (page: Page, id: string) => page.locator(`.ed-talk-words[data-talk="${id}"]`).evaluateAll((all) => all.map((one) => one.textContent).join(''));
const chosen = (page: Page) => page.evaluate(() => (window as unknown as Talked).chosen);
const said = (page: Page) => page.evaluate(() => (window as unknown as Talked).said.at(-1) as Quote | undefined);
const offered = (page: Page) => page.locator('.ed-talk-offer button', { hasText: 'Comment' });

export const TALK_CHECKS: Check[] = [
  {
    name: 'talks: marked words open their comment, and stay with the words',
    at: 'talks',
    async run(page) {
      same(await words(page, 'date'), '14 January');
      await page.locator('.ed-talk-words[data-talk="date"]').first().click();
      same(await chosen(page), 'date');
      must(await page.locator('.ed-talk-words[data-talk="date"][data-on]').count() > 0, 'it does not show as chosen');
      await page.locator('.ed-talk-face[data-talk="page"]').click();
      same(await chosen(page), 'page');
      // Somebody writes before them, inside of them, and takes some away.
      await goTo(page, 'We open ');
      await page.keyboard.type('at last ');
      await goTo(page, 'This page says');
      await page.keyboard.type(' now');
      same(await words(page, 'page'), 'This page says now what has to be true by then');
      same(await words(page, 'date'), '14 January');
      // The words are gone, and so is the face.
      await goTo(page, '**14 January**', true);
      await press(page, 'Backspace');
      same(await page.locator('.ed-talk-face[data-talk="date"]').count(), 0);
      same(await text(page).then((all) => all.split('\n')[2]), 'We open at last the boathouse booking service on . This page says now what has to be true by then and who is looking after it.');
    },
  },
  {
    name: 'talks: a comment on selected words, with and without a mouse',
    at: 'talks',
    async run(page) {
      await goTo(page, 'from us, *about 140 of them*', true);
      await offered(page).click();
      same(await said(page), { quote: 'from us, *about 140 of them*', from: await page.evaluate(() => (window as unknown as Talked).editor.text.indexOf('from us, *about')), words: 'from us, about 140 of them' });
      same(await words(page, 'new-3'), 'from us, about 140 of them');
      same(await offered(page).count(), 0, 'the button stays');
      // Only spaces are nothing to talk about.
      await goTo(page, 'the wall. ', false);
      await press(page, 'Shift+ArrowLeft');
      await page.waitForTimeout(400);
      same(await offered(page).count(), 0, 'a button for a space');
      // Several paragraphs, from the keyboard.
      await goTo(page, 'Dana writes the texts\n2. Sam', true);
      await press(page, 'ControlOrMeta+Alt+m');
      same((await said(page))?.words, 'Dana writes the texts\nSam');
      // Typing takes the button away.
      await goTo(page, 'Pick a date', true);
      await offered(page).waitFor();
      await page.keyboard.type('Choose one');
      same(await offered(page).count(), 0, 'the button is still there');
    },
  },
  {
    name: 'talks: a table marks the cell, and its words can be talked about',
    at: 'talks',
    async run(page) {
      const cell = page.locator('td[data-talk="cell"]');
      same(await cell.innerText(), '210');
      await page.locator('td', { hasText: 'Small' }).click();
      await press(page, 'ControlOrMeta+a');
      await offered(page).click();
      const it = await said(page);
      same([it?.quote, it?.words], ['Small', 'Small']);
      same(await page.evaluate((at) => (window as unknown as Talked).editor.text.slice(at, at + 5), it?.from ?? 0), 'Small');
      await page.locator('td[data-talk="new-3"][data-on]').waitFor();
      await page.evaluate(() => (window as unknown as Talked).choose('cell'));
      await page.locator('td[data-talk="cell"][data-on]').waitFor();
    },
  },
  {
    name: 'talks: in code, and one far away comes into view',
    at: 'talks-code',
    async run(page) {
      same(await words(page, 'half'), 'HALF_DAY = 12');
      await goTo(page, 'this.taken', true);
      await offered(page).click();
      same((await said(page))?.words, 'this.taken');
      await page.evaluate(() => (window as unknown as Talked).choose('half'));
      await page.locator('.ed-talk-words[data-talk="half"][data-on]').first().waitFor();
    },
  },
  {
    name: 'talks: on a phone, the button is under the selection',
    at: 'talks',
    phone: true,
    async run(page) {
      same(await page.locator('.ed-talk-face').first().isVisible(), false, 'a face without room');
      await goTo(page, 'the handbook', true);
      const button = offered(page);
      await button.waitFor();
      const [box, size] = [await button.boundingBox(), page.viewportSize()];
      must(box !== null && size !== null && box.height >= 44 && box.x >= 0 && box.x + box.width <= size.width, `the button is hard to press: ${JSON.stringify(box)}`);
      await button.tap();
      same((await said(page))?.quote, 'the handbook');
      same(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0, 'scrolls sideways');
    },
  },
  {
    name: 'changes: a page shows what is new and what is gone, also in a table',
    at: 'changes',
    async run(page) {
      const all = (kind: string) => page.locator(kind).allInnerTexts();
      same((await all('.ed-new')).map((one) => one.trim()), ['21', 'looks', 'by phone', 'We write down what broke', '230', 'come in March. Until then Dana sends the invoices.']);
      same(await all('.ed-gone'), ['14', 'is looking', 'See who has the boat right now', 'We used to write bookings on the wall. It worked until somebody painted the wall.', '210', 'can wait.']);
      same(await page.locator('td', { hasText: '230' }).innerText(), '210 230');
      await page.locator('.cm-content').click();
      await page.keyboard.type('x');
      must(!(await page.locator('.cm-content').innerText()).includes('x21'), 'it can be changed');
    },
  },
];
