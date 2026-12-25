import type { Page } from 'playwright';
import { arrive } from './site.ts';
import { type Bench, type Check, must, press, same } from './try.ts';

const MOD = 'ControlOrMeta';
type Small = Bench & { written?: string };
const written = (page: Page) => page.evaluate(() => (window as unknown as Small).written ?? '');
const bar = (page: Page, i = 0) => page.locator('.ed-small .cm-content').nth(i);
/** The last message, as somebody sees it. */
const last = (page: Page) => page.locator('.bench-chat article .ed-said').last();
const seen = (page: Page, i = 0) => bar(page, i).innerText();

export const SMALL_CHECKS: Check[] = [
  {
    name: 'small: a message is written, sent with Enter, and shown',
    at: 'small',
    async run(page) {
      await bar(page).click();
      await page.keyboard.type('the *wind* is **too much**');
      must(!(await seen(page)).includes('*'), `a mark is showing: ${await seen(page)}`);
      await press(page, 'Shift+Enter');
      await page.keyboard.type('ask @da');
      await page.locator('.ed-offers li', { hasText: 'Dana' }).waitFor();
      await press(page, 'Enter');
      await page.keyboard.type('or look at [[hand');
      await page.locator('.ed-offers li', { hasText: 'Handbook' }).waitFor();
      await press(page, 'Enter');
      await page.keyboard.type(':boat');
      await page.locator('.ed-offers li', { hasText: 'boat sail' }).waitFor();
      await press(page, 'Enter');
      same(await written(page), 'the *wind* is **too much**\nask [@Dana](node:dana) or look at [Handbook](node:h4ndb) \u26F5 ');
      await press(page, 'Enter');
      same(await written(page), '', 'after sending');
      same(await last(page).innerText(), 'the wind is too much\nask @Dana or look at Handbook \u26F5');
      same(await last(page).locator('strong').innerText(), 'too much');
      await last(page).getByRole('link', { name: '@Dana' }).click();
      same(await page.evaluate(() => (window as unknown as Small).opened), [{ address: 'node:dana' }]);
      await page.keyboard.type('x');
    },
  },
  {
    name: 'small: code keeps its lines, and a list goes on',
    at: 'small',
    async run(page) {
      await bar(page).click();
      await page.keyboard.type('```js\nlet a = 1;\nlet b = 2;');
      same(await written(page), '```js\nlet a = 1;\nlet b = 2;\n```');
      await press(page, `${MOD}+Enter`);
      await last(page).locator('pre .tok-keyword').first().waitFor();
      same(await last(page).locator('pre').innerText(), 'let a = 1;\nlet b = 2;');
      await page.keyboard.type('- one');
      await press(page, 'Shift+Enter');
      await page.keyboard.type('two');
      same(await written(page), '- one\n- two');
      await press(page, 'Enter');
      same(await last(page).locator('li').allInnerTexts(), ['one', 'two']);
    },
  },
  {
    name: 'small: a longer comment, where Enter makes a new line',
    at: 'small',
    async run(page) {
      await bar(page, 1).click();
      await page.keyboard.type('one\n\nthree');
      same(await written(page), 'one\n\nthree');
      await press(page, 'Backspace', 'Backspace', 'Backspace', 'Backspace', 'Backspace', 'Backspace', 'Backspace');
      same(await written(page), 'one');
      await press(page, `${MOD}+Enter`);
      same(await last(page).innerText(), 'one');
    },
  },
  {
    name: 'small: commands only at the start, up in an empty bar, and files',
    at: 'small',
    async run(page) {
      await bar(page).click();
      await press(page, 'ArrowUp');
      same(await page.evaluate(() => (window as unknown as Small).said), ['up']);
      await page.keyboard.type('/po');
      await page.locator('.ed-offers li', { hasText: 'poll' }).waitFor();
      await press(page, 'Enter');
      await page.keyboard.type('and /po');
      await page.waitForTimeout(150);
      same(await page.locator('.ed-offers li').count(), 0, 'offers in the middle');
      same(await written(page), '/poll and /po');
      await page.evaluate(() => {
        const data = new DataTransfer();
        data.items.add(new File(['x'], 'map.png', { type: 'image/png' }));
        document.activeElement?.dispatchEvent(new ClipboardEvent('paste', { bubbles: true, cancelable: true, clipboardData: data }));
      });
      await page.getByText('map.png').waitFor();
      same(await written(page), '/poll and /po', 'after a file');
    },
  },
  {
    name: 'small: what is typed before the editor is there stays',
    at: 'small',
    slow: /small-editor/,
    async run(page) {
      const plain = page.locator('.ed-writing-plain textarea').first();
      const edge = await plain.evaluate((dom) => dom.getBoundingClientRect().left + Number.parseFloat(getComputedStyle(dom).paddingLeft));
      await plain.click();
      await page.keyboard.type('fast');
      arrive(page);
      await page.locator('.ed-small').first().waitFor();
      must(await page.evaluate(() => document.activeElement?.closest('.ed-small') !== null), 'the focus is gone');
      await page.keyboard.type('er **now**');
      same(await written(page), 'faster **now**');
      same(await seen(page), 'faster now');
      const line = page.locator('.ed-small .cm-line').first();
      same(await line.evaluate((dom) => dom.getBoundingClientRect().left + Number.parseFloat(getComputedStyle(dom).paddingLeft)), edge, 'the text jumped sideways');
    },
  },
  {
    name: 'small: shown text runs nothing and asks nobody',
    at: 'small',
    async run(page) {
      await bar(page).click();
      const bad = '<img src=x onerror=alert(1)> [a](javascript:alert(1)) ![b](https://example.org/spy.png) <script>x</script>';
      await page.evaluate((words) => {
        const data = new DataTransfer();
        data.setData('text/markdown', words);
        document.activeElement?.dispatchEvent(new ClipboardEvent('paste', { bubbles: true, cancelable: true, clipboardData: data }));
      }, bad);
      await press(page, 'Enter');
      same(await last(page).locator('img, script, [href^="javascript"]').count(), 0);
      same(await last(page).getByRole('link').evaluateAll((all) => all.map((one) => [one.textContent, one.getAttribute('href'), one.getAttribute('rel')])), [['b', 'https://example.org/spy.png', 'noreferrer noopener']]);
    },
  },
  {
    name: 'small: on a phone',
    at: 'small',
    phone: true,
    async run(page) {
      await bar(page).tap();
      await page.keyboard.insertText('hello ');
      await page.keyboard.insertText('there');
      await press(page, 'Enter');
      same(await last(page).innerText(), 'hello there');
      same(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0, 'scrolls sideways');
      same(await bar(page).evaluate((dom) => getComputedStyle(dom).fontSize), '16px', 'smaller text makes Safari zoom in');
    },
  },
];
