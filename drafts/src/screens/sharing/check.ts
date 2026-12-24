import type { Locator, Page } from 'playwright';
import { desktop, phone } from '../../../tools/site.ts';
import { type Check, must, same, touch } from '../../../tools/try.ts';

const row = (who: string) => `[data-who="${who}"]`;
const names = (page: Page) => page.locator('.sh-item .sh-name b').allInnerTexts();
const heads = (page: Page) => page.locator('.sh-head').evaluateAll((all) => all.map((one) => one.textContent));
const level = async (page: Page, who: string) => (await page.locator(`${row(who)} .sh-level`).innerText()).trim();
const focus = (page: Page) => page.evaluate(() => {
  const at = document.activeElement;
  return at?.getAttribute('aria-label') ?? at?.querySelector('b')?.textContent ?? at?.textContent ?? '';
});
/** Focus returns a moment after the dialog is gone. */
const returned = (at: Locator) => expectSoon(() => at.evaluate((el) => el === document.activeElement), 'focus did not come back');
async function expectSoon(ok: () => Promise<boolean>, why: string) {
  for (let i = 0; i < 20; i++) {
    if (await ok()) return;
    await new Promise((done) => setTimeout(done, 25));
  }
  must(false, why);
}
const gone = (page: Page) => page.getByRole('dialog').waitFor({ state: 'detached' });
const field = (page: Page) => page.getByRole('textbox', { name: 'Add or find someone' });
const treeRow = (name: string) => `[role=row]:has(b:text-is("${name}"))`;

export const SHARING_CHECKS: Check[] = [
  {
    name: 'adding someone is a name, a level and one press', at: '/projects/api?share', on: desktop,
    async run(page) {
      await page.keyboard.type('mik');
      await page.keyboard.press('Enter');
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('Enter');
      same(await level(page, 'mika'), 'Write', 'Mika');
      same((await names(page))[0], 'Mika Holm', 'first in the list');
      same(await focus(page), 'Mika Holm', 'focus');
      await page.locator(row('mika')).getByRole('button', { name: 'Undo' }).click();
      same(await page.locator(row('mika')).count(), 0, 'rows for Mika after undo');
    },
  },
  {
    name: 'nothing is shared by looking', at: '/projects/api?share&who=mika', on: desktop,
    async run(page) {
      await page.getByRole('radio', { name: 'Admin' }).click();
      await page.getByRole('button', { name: 'Cancel' }).click();
      same(await page.locator(row('mika')).count(), 0, 'rows for Mika');
      await page.keyboard.press('Escape');
      await gone(page);
      same(await page.locator('.toast').count(), 0, 'notices');
    },
  },
  {
    name: 'changing a level happens at once, and undo brings it back', at: '/projects/api?share&who=claude', on: desktop,
    async run(page) {
      await page.locator(row('claude')).getByRole('radio', { name: 'Read' }).click();
      same(await level(page, 'claude'), 'Read', 'after');
      await page.locator(row('claude')).getByText('Was Write').waitFor();
      await page.locator(row('claude')).getByText('Ends in 7 days').waitFor();
      await page.locator(row('claude')).getByRole('button', { name: 'Undo' }).click();
      same(await level(page, 'claude'), 'Write', 'after undo');
    },
  },
  {
    name: 'someone removed stays in place until you leave, with undo', at: '/projects/api?share&who=claude', on: desktop,
    async run(page) {
      const before = await names(page);
      await page.getByRole('button', { name: 'Remove' }).click();
      same(await names(page), before, 'the order');
      same(await focus(page), 'Undo for Claude', 'focus');
      await page.keyboard.press('Escape');
      await gone(page);
      await page.getByText('Claude can no longer open api').waitFor();
      same(await page.locator('.share-faces .face').count(), 3, 'faces in the bar');
      await page.locator('.toast').getByRole('button', { name: 'Undo' }).click();
      same(await page.locator('.share-faces .face').count(), 4, 'faces after undo');
    },
  },
  {
    name: 'the list says where access comes from, and goes there and back', at: '/projects/api?share', on: desktop,
    async run(page) {
      same(await heads(page), ['Added here', 'From projects', 'From Tidewater'], 'groups');
      await page.getByRole('button', { name: 'From projects' }).click();
      await page.getByRole('heading', { name: 'Share projects' }).waitFor();
      same(await heads(page), ['Added here', 'From Tidewater'], 'groups of projects');
      await page.getByRole('button', { name: 'From Tidewater' }).click();
      await page.getByRole('heading', { name: 'Who can open Tidewater' }).waitFor();
      await page.getByRole('button', { name: 'Back to projects' }).click();
      await page.getByRole('button', { name: 'Back to api' }).click();
      await page.getByRole('heading', { name: 'Share api' }).waitFor();
    },
  },
  {
    name: 'access from above can grow here and never shrink', at: '/projects/boathouse?share&who=lee', on: desktop,
    async run(page) {
      const lee = page.locator(row('lee'));
      same(await lee.getByRole('button', { name: 'Remove' }).count(), 0, 'ways to remove');
      await lee.getByText('cannot be removed here').waitFor();
      await lee.getByRole('radio', { name: 'Write' }).click();
      same(await heads(page), ['Added here', 'From projects', 'From Tidewater'], 'groups');
      await lee.getByRole('radio', { name: 'Read' }).click();
      same(await heads(page), ['From projects', 'From Tidewater'], 'groups after going back');
      same(await level(page, 'lee'), 'Read', 'Lee');
    },
  },
  {
    name: 'an own list keeps out everyone from above except Admins', at: '/projects/boathouse?share&who=lee', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Limit boathouse to its own list' }).click();
      same(await heads(page), ['From projects', 'From Tidewater', 'Kept out'], 'groups');
      same(await names(page), ['Sam', 'Dana', 'Lee'], 'people');
      must(await page.getByRole('switch', { name: 'People from above' }).evaluate((el) => el === document.activeElement), 'focus is not on the switch');
      await page.keyboard.press('Space');
      same(await heads(page), ['From projects', 'From Tidewater'], 'groups after switching back');
    },
  },
  {
    name: 'an avatar names who can connect AIs, before the choice', at: '/projects/api?share=/projects/api/contracts&who=claude', on: desktop,
    async run(page) {
      const card = page.locator(`${row('claude')} .sh-card`);
      const text = await card.innerText();
      must(text.indexOf('Dana and Lee can connect AIs') >= 0, 'the names are missing');
      must(text.indexOf('Dana and Lee') < text.indexOf('Read'), 'the names come after the levels');
      must(text.includes('Lee cannot open contracts without it'), 'the way in for Lee is missing');
    },
  },
  {
    name: 'without Admin there is nothing that looks like it can change', at: '/support?share', on: desktop,
    async run(page) {
      same(await field(page).count(), 0, 'fields');
      same(await page.getByRole('dialog').locator('[role=radio], [role=switch], [aria-expanded]').count(), 0, 'controls');
      await page.getByText('Dana decides who can open support').waitFor();
    },
  },
  {
    name: 'giving up your own Admin says who can give it back, and ends the controls', at: '/projects?share&who=sam', on: desktop,
    async run(page) {
      await page.getByText('only Dana can give it back').waitFor();
      await page.locator(`${row('sam')} [data-level=write]`).click();
      await page.getByText('Dana decides who can open projects').waitFor();
      await page.locator('.sh-card').waitFor({ state: 'detached' });
      same(await page.getByRole('dialog').locator('[role=radio], [role=switch], .sh-undo').count(), 0, 'controls');
    },
  },
  {
    name: 'only this folder is not offered on a file', at: '/projects/api?share=/projects/api/README.md&who=mika', on: desktop,
    async run(page) {
      same(await page.getByText('Only this folder').count(), 0, 'on a file');
      await page.goto(page.url().replace(/#.*/, '#/projects/api?share&who=mika'));
      await page.getByText('Only this folder').waitFor();
    },
  },
  {
    name: 'until takes a day, and shows in the list', at: '/projects/api?share&who=mika', on: desktop,
    async run(page) {
      await page.getByLabel('Last day').fill('2027-01-14');
      await page.getByText('Until Thu 14 Jan 2027').waitFor();
      await page.getByRole('switch', { name: 'Only this folder' }).click();
      await page.getByRole('button', { name: 'Share', exact: true }).click();
      same((await page.locator(`${row('mika')} .sh-marks`).innerText()).replace(/\s+/g, ' '), 'Only this folder Ends in 21 days', 'marks');
    },
  },
  {
    name: 'someone who asked can be let in or told no', at: '/projects/boathouse?share&case=asked', on: desktop,
    async run(page) {
      await page.locator(row('claude')).getByRole('button', { name: 'No', exact: true }).click();
      same(await focus(page), 'Undo for Claude', 'focus');
      await page.locator(`${row('noor')} .sh-row`).click();
      same(await page.locator('.sh-levels [aria-checked=true] b').innerText(), 'Write', 'what Noor asked for');
      await page.getByRole('button', { name: 'Share', exact: true }).click();
      same(await level(page, 'noor'), 'Write', 'Noor');
      same(await heads(page), ['Asked for access', 'Added here', 'From projects', 'From Tidewater'], 'groups');
    },
  },
  {
    name: 'the keyboard does everything', at: '/projects/api', on: desktop,
    async run(page) {
      const opener = page.getByRole('button', { name: 'Who has access' });
      await opener.focus();
      await page.keyboard.press('Enter');
      await page.getByRole('dialog').waitFor();
      same(await focus(page), 'Add or find someone', 'focus going in');
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('ArrowDown');
      same(await focus(page), 'Lee', 'second row');
      await page.keyboard.press('Enter');
      const lee = page.locator(row('lee'));
      for (let i = 0; i < 6 && !(await lee.locator('[role=radio]:focus').count()); i++) await page.keyboard.press('Tab');
      await page.keyboard.press('ArrowDown');
      same(await level(page, 'lee'), 'Write', 'Lee, while only moving');
      await page.keyboard.press('Space');
      same(await level(page, 'lee'), 'Admin', 'Lee');
      await page.keyboard.press('Escape');
      same(await focus(page), 'Lee', 'one step back');
      await page.keyboard.press('Escape');
      await gone(page);
      await returned(opener);
    },
  },
  {
    name: 'opened from the menu, focus comes back to the list', at: '/projects/api', on: desktop,
    async run(page) {
      const list = page.getByRole('treegrid');
      await page.locator(treeRow('contracts')).click();
      await page.keyboard.press('Shift+F10');
      await page.getByRole('menuitem', { name: 'Share' }).press('Enter');
      await page.getByRole('heading', { name: 'Share contracts' }).waitFor();
      await page.keyboard.press('Escape');
      await gone(page);
      await returned(list);
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await page.keyboard.press('Shift+F10');
      await page.getByRole('menuitem', { name: 'Share' }).press('Enter');
      await page.getByRole('dialog').waitFor();
      await page.keyboard.press('Escape');
      await gone(page);
      await returned(list);
      await page.keyboard.press('Shift+F10');
      await page.getByRole('menuitem', { name: 'Rename' }).press('Enter');
      await page.getByRole('textbox', { name: 'Name', exact: true }).waitFor();
      await page.keyboard.type('papers');
      await page.keyboard.press('Enter');
      await page.locator(treeRow('papers')).waitFor();
    },
  },
  {
    name: 'right-click, and a press, open the same entry', at: '/projects/api?share', on: desktop,
    async run(page) {
      const card = page.locator(`${row('lee')} .sh-card`);
      await page.locator(`${row('lee')} .sh-row`).click({ button: 'right' });
      const right = await card.innerText();
      await page.locator(`${row('lee')} .sh-row`).click();
      await card.waitFor({ state: 'detached' });
      await page.locator(`${row('lee')} .sh-row`).click();
      same(await card.innerText(), right, 'the entry');
    },
  },
  {
    name: 'touch and hold opens the same entry', at: '/projects/api?share', on: phone,
    async run(page) {
      await page.waitForTimeout(450);
      const box = await page.locator(`${row('lee')} .sh-row`).boundingBox();
      must(box !== null, 'no row');
      await touch(page, box.x + 100, box.y + 20, { hold: 700 });
      await page.locator(`${row('lee')} .sh-card`).waitFor();
      must(await page.locator(`${row('lee')} .sh-row`).getAttribute('aria-expanded') === 'true', 'it closed again');
    },
  },
  {
    name: 'clicking outside closes it', at: '/projects/api?share', on: desktop,
    async run(page) {
      await page.mouse.click(40, 880);
      await gone(page);
      must(!page.url().includes('share'), 'the address still says share');
    },
  },
  {
    name: 'swiping down closes it, from the title or the list', at: '/projects/api?share', on: phone,
    async run(page) {
      for (const from of ['.overlay header', row('dana')]) {
        await page.goto(page.url().replace(/#.*/, '#/projects/api?share'));
        await page.getByRole('dialog').waitFor();
        await page.waitForTimeout(450);
        const box = await page.locator(from).boundingBox();
        must(box !== null, `no ${from}`);
        await touch(page, 160, box.y + 20, { dy: 60 });
        same(await page.getByRole('dialog').count(), 1, 'dialogs after a short pull');
        await page.waitForTimeout(350);
        await touch(page, 160, box.y + 20, { dy: 160 });
        await gone(page);
      }
    },
  },
  {
    name: 'a scrolled list goes back to its top before it closes', at: '/projects/api?share&case=many', on: phone,
    async run(page) {
      await page.waitForTimeout(450);
      const top = () => page.locator('.overlay-body').evaluate((el) => el.scrollTop);
      await touch(page, 160, 600, { dy: -300 });
      await page.waitForTimeout(500);
      const before = await top();
      must(before > 100, `it only scrolled ${before} pixels`);
      await touch(page, 160, 400, { dy: 200 });
      await page.waitForTimeout(500);
      must((await top()) < before, 'it did not scroll back');
      same(await page.getByRole('dialog').count(), 1, 'dialogs');
    },
  },
  {
    name: 'fits a small phone', at: '/projects/api?share=/projects/api/contracts&who=claude', on: { ...phone, viewport: { width: 320, height: 568 } },
    async run(page) {
      same(await page.evaluate(() => document.documentElement.scrollWidth), 320, 'width');
      same(await page.locator('.overlay-body').evaluate((el) => el.scrollWidth - el.clientWidth), 0, 'sideways in the flyout');
    },
  },
  {
    name: 'nothing moves with reduced motion', at: '/projects/api?share', on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      await page.locator(`${row('lee')} .sh-row`).click();
      same(await page.evaluate(() => document.getAnimations().length), 0, 'animations');
    },
  },
  {
    name: 'searching 344 people', at: '/projects/api?share&case=many', on: desktop, alone: true,
    async run(page) {
      await page.getByRole('button', { name: 'Show all 342' }).click();
      same(await page.locator('.sh-item').count(), 344, 'rows');
      const times: number[] = [];
      for (const key of 'rosa') {
        times.push(await page.evaluate(async (add) => {
          const input = document.activeElement?.matches('.sh-find input') ? document.activeElement : document.querySelector('.sh-find input');
          if (!(input instanceof HTMLInputElement)) return NaN;
          const start = performance.now();
          Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, input.value + add);
          input.dispatchEvent(new Event('input', { bubbles: true }));
          await new Promise((done) => requestAnimationFrame(() => setTimeout(done)));
          return performance.now() - start;
        }, key));
      }
      must((await names(page)).every((one) => one.startsWith('Rosa')), 'someone else was found');
      const worst = Math.round(Math.max(...times));
      must(worst < 100, `a letter takes ${worst} ms`);
      return `${times.map((one) => Math.round(one)).join(', ')} ms for each letter`;
    },
  },
];
