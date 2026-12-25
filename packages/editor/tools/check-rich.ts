import { type Bench, type Check, must, press, same, seen, text } from './try.ts';

const MOD = 'ControlOrMeta';
/** Puts the cursor right after these words that somebody sees, or on them. */
const goTo = (page: import('playwright').Page, words: string, select = false) => page.evaluate(([find, whole]) => {
  const { editor } = window as unknown as Bench;
  const at = editor.view.state.doc.toString().indexOf(find);
  if (at < 0) throw new Error(`no "${find}" in the page`);
  editor.view.dispatch({ selection: whole ? { anchor: at, head: at + find.length } : { anchor: at + find.length }, userEvent: 'select' });
  editor.focus();
}, [words, select] as const);

export const RICH_CHECKS: Check[] = [
  {
    name: 'rich: typing changes only that place in the file, and undo puts it back',
    at: 'rich',
    async run(page) {
      const before = await text(page);
      await goTo(page, 'the key');
      await page.keyboard.type(' (\u20ac5)');
      same(await text(page), before.replace('for the key,', 'for the key (\\u8364?5),'), 'the file');
      must((await seen(page)).includes('for the key (\u20ac5), or'), 'it is not on the page');
      await press(page, `${MOD}+z`);
      same(await text(page), before, 'after undo');
      await press(page, `${MOD}+Shift+z`);
      must((await text(page)).includes('\\u8364?5'), 'redo did nothing');
    },
  },
  {
    name: 'rich: looks from the bar and the keyboard',
    at: 'rich',
    async run(page) {
      const before = await text(page);
      const on = (name: string) => page.getByRole('button', { name, exact: true }).getAttribute('aria-pressed');
      await goTo(page, 'north jetty', true);
      same(await on('Bold'), 'false');
      await page.getByRole('button', { name: 'Bold', exact: true }).click();
      same(await on('Bold'), 'true');
      same(await text(page), before.replace('north jetty', '{\\b north jetty}'), 'bold');
      await press(page, `${MOD}+u`);
      await page.getByRole('button', { name: 'Color' }).click();
      await page.getByRole('menuitem', { name: 'Blue' }).click();
      must((await text(page)).includes('{\\b\\ul\\cf5 north jetty}') && (await text(page)).includes('\\red17\\green85\\blue204;}'), `it says ${(await text(page)).slice(0, 700)}`);
      await page.getByRole('button', { name: /^Size/ }).click();
      await page.getByRole('menuitem', { name: '24', exact: true }).click();
      same(await page.getByRole('button', { name: /^Size/ }).innerText(), '24');
      for (let i = 0; i < 4; i++) await press(page, `${MOD}+z`);
      same(await text(page), before, 'after undo');
      // For what is typed next.
      await goTo(page, 'alone.');
      await press(page, `${MOD}+b`);
      await page.keyboard.type(' Never');
      await press(page, `${MOD}+b`);
      await page.keyboard.type(' ever');
      const line = page.locator('.cm-line', { hasText: 'alone.' });
      same(await line.locator('span', { hasText: 'Never' }).last().evaluate((el) => getComputedStyle(el).fontWeight), '700', 'Never');
      same(await line.locator('span', { hasText: 'ever' }).last().evaluate((el) => getComputedStyle(el).fontWeight), '400', 'ever');
    },
  },
  {
    name: 'rich: a list goes on, a table keeps its cells, and a paragraph is aligned',
    at: 'rich',
    async run(page) {
      await goTo(page, 'caf\u00e9 too');
      await press(page, 'Enter');
      await page.keyboard.type('Lock the shed');
      same(await page.locator('.ed-rich-dot').allInnerTexts(), ['1.', '2.', '3.']);
      const rows = () => page.locator('.ed-rich-row').count();
      same(await rows(), 2);
      await goTo(page, 'Sails', true);
      await page.keyboard.type('Ropes');
      // Over the edge of a cell nothing goes.
      await page.evaluate(() => {
        const { view } = (window as unknown as Bench).editor;
        const at = view.state.doc.toString().indexOf('Ropes');
        view.dispatch({ selection: { anchor: at, head: at + 9 } });
      });
      await press(page, 'Backspace');
      must((await seen(page)).includes('Ropes'), 'the cell is gone');
      same(await rows(), 2);
      await goTo(page, 'We close');
      await page.getByRole('button', { name: 'Align' }).click();
      await page.getByRole('menuitem', { name: 'Center' }).click();
      const align = (words: string) => page.locator('.cm-line', { hasText: words }).evaluate((el) => getComputedStyle(el).textAlign);
      same([await align('We close'), await align('Bring in'), await align('The harbor'), await align('written by')], ['center', 'start', 'center', 'right']);
    },
  },
  {
    name: 'rich: somebody else saves it, and what is typed here stays undoable',
    at: 'rich',
    async run(page) {
      await goTo(page, 'the key');
      await page.keyboard.type('s');
      const mine = await text(page);
      await page.evaluate((theirs) => (window as unknown as Bench).editor.replace(theirs), mine.replace('in winter', 'in summer').replace('Sails', 'Sails and ropes'));
      must((await seen(page)).includes('The harbor in summer') && (await seen(page)).includes('Sails and ropes'), 'their words are not here');
      await press(page, `${MOD}+z`);
      const now = await text(page);
      must(now.includes('in summer') && now.includes('Sails and ropes') && now.includes('for the key,'), `undo took the wrong thing back: ${/The harbor in \w+/.exec(now)?.[0]}, ${/for the key\w*/.exec(now)?.[0]}, ${/Sails[^\\]*/.exec(now)?.[0]}`);
    },
  },
  {
    name: 'rich: only to read, a link opens and nothing changes',
    at: 'rich-locked',
    async run(page) {
      const before = await text(page);
      await page.locator('.ed-rich-link', { hasText: 'the tides' }).click();
      same(await page.evaluate(() => (window as unknown as Bench).opened), [{ address: 'https://example.org/tides' }]);
      await page.keyboard.type('x');
      same(await text(page), before);
      await page.waitForFunction(() => document.querySelector<HTMLImageElement>('.ed-rich-picture img')?.naturalWidth === 96);
      same(await page.getByRole('toolbar').count(), 0, 'bars');
    },
  },
];
