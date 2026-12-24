import { type Bench, type Check, goTo, must, press, same, text } from './try.ts';

const MOD = 'ControlOrMeta';
const bars = 'Bars beside changed lines';

export const CODE_CHECKS: Check[] = [
  {
    name: 'code: Enter keeps the indentation of the file, and brackets close',
    at: 'code',
    async run(page) {
      await goTo(page, 'boat: Boat, hours: number): number {');
      await press(page, 'Enter');
      await page.keyboard.type('if (hours');
      await press(page, 'End');
      await page.keyboard.type(' {');
      await press(page, 'Enter');
      await page.keyboard.type('return 0;');
      must((await text(page)).includes('number {\n    if (hours) {\n      return 0;\n    }\n    const days'), await text(page));
    },
  },
  {
    name: 'code: several cursors',
    at: 'code',
    async run(page) {
      await goTo(page, 'days', true);
      await press(page, `${MOD}+d`, `${MOD}+d`);
      await page.keyboard.type('span');
      must(/const span = [^]*boat\.price \* span/.test(await text(page)), 'only one of them changed');
      must(!(await text(page)).includes('const days'), 'the first did not change');
    },
  },
  {
    name: 'code: find, count and replace',
    at: 'code',
    async run(page) {
      await goTo(page, 'import ');
      await press(page, `${MOD}+f`);
      await page.keyboard.type('Boat');
      const many = (words: RegExp, all: string) => all.match(words)?.length ?? 0;
      await page.locator('.nb-find-count', { hasText: `of ${many(/boat/gi, await text(page))}` }).waitFor();
      await page.getByRole('button', { name: 'Match capitals' }).click();
      await page.locator('.nb-find-count', { hasText: `of ${many(/Boat/g, await text(page))}` }).waitFor();
      await page.getByRole('textbox', { name: 'Replace with' }).fill('Ship');
      await page.getByRole('button', { name: 'Replace all of them' }).click();
      const now = await text(page);
      must(!/\bBoat\b/.test(now) && now.includes('boat: Ship') && now.includes("'./boat.ts'"), now);
      await press(page, 'Escape');
      same(await page.locator('.nb-find').count(), 0, 'find is still open');
    },
  },
  {
    name: 'code: going to a line, and folding',
    at: 'code',
    async run(page) {
      await goTo(page, 'import ');
      await page.evaluate(() => (window as unknown as Bench).editor.do('line'));
      await page.locator('.cm-dialog input').fill('23');
      await press(page, 'Enter');
      same(await page.evaluate(() => {
        const { state } = (window as unknown as Bench).editor.view;
        return state.doc.lineAt(state.selection.main.head).number;
      }), 23);
      const lines = () => page.locator('.cm-line').count();
      const before = await lines();
      await page.locator('.nb-fold:not(.nb-folded)').first().click({ force: true });
      must(await lines() < before, 'nothing folded');
      await page.locator('.cm-foldPlaceholder').click();
      await page.locator('.cm-foldPlaceholder').waitFor({ state: 'detached' });
      same(await lines(), before);
    },
  },
  {
    name: 'code: comments, problems and changes beside the lines',
    at: 'code',
    async run(page) {
      await page.locator('.nb-face:not(.nb-offer)').click();
      same(await page.evaluate(() => (window as unknown as Bench).said), ['one']);
      const third = await page.locator('.cm-line').nth(2).boundingBox();
      const talk = await page.locator('.nb-talk').boundingBox();
      await page.mouse.click((talk?.x ?? 0) + 14, (third?.y ?? 0) + 10);
      same(await page.evaluate(() => (window as unknown as Bench).said), ['one', 3]);
      same(await page.locator('.nb-trouble.nb-wrong').innerText(), 'boat.pric');
      await page.locator('.nb-trouble.nb-wrong').hover();
      await page.locator('.nb-about', { hasText: 'does not exist' }).waitFor();
      const count = () => page.locator('.nb-bars i').count();
      const before = await count();
      must(before > 0, bars);
      await goTo(page, "from './boat.ts';");
      await press(page, 'Enter');
      await page.keyboard.type('// new');
      must(await count() > before, 'a new line has no bar');
      same(await page.evaluate(() => (window as unknown as Bench).editor.commentLines), [{ id: 'one', line: 18 }], 'the comment');
    },
  },
  {
    name: 'code: plain text has no numbers and wraps',
    at: 'plain',
    async run(page) {
      same(await page.locator('.cm-lineNumbers').count(), 0);
      await goTo(page, '  the key');
      await press(page, 'Enter');
      await page.keyboard.type('**not bold**');
      must((await text(page)).includes('  the key\n  **not bold**\n'), await text(page));
    },
  },
  {
    name: 'code: two versions, beside each other and in one column',
    at: 'sides',
    async run(page) {
      const count = () => page.evaluate(() => (window as unknown as Bench).compare.count);
      same(await count(), { added: 6, removed: 5 });
      same(await page.locator('.cm-merge-a, .cm-merge-b').count(), 2);
      must(await page.locator('.cm-merge-b .cm-changedText', { hasText: 'open' }).count() > 0, 'no part of a line is marked');
      await page.locator('.cm-merge-b .nb-offer').first().click({ force: true });
      same(await page.evaluate(() => (window as unknown as Bench).said), [['after', 1]]);
      await page.locator('.cm-merge-b .cm-content').click();
      await page.keyboard.type('x');
      same(await count(), { added: 6, removed: 5 }, 'a comparison can be typed in');
    },
  },
];
