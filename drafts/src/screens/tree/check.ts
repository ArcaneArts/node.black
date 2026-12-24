import { desktop, phone } from '../../../tools/site.ts';
import { type Check, menu, must, same, scrollFrames, touch } from '../../../tools/try.ts';

const row = (name: string) => `[role=row]:has(b:text-is("${name}"))`;
const FOR_A_FOLDER = ['Open', 'Share', 'Always sync', 'Remove from this Mac', 'Copy link', 'Rename', 'Move', 'Move to trash'];
const drawn = '[role=rowgroup] [role=row]';

export const TREE_CHECKS: Check[] = [
  {
    name: 'right-click, the button and the keyboard open the same menu', at: '/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('contracts')).click({ button: 'right' });
      same(await menu(page), FOR_A_FOLDER, 'right-click');
      await page.locator(row('contracts')).getByRole('button', { name: 'More' }).click();
      same(await menu(page), FOR_A_FOLDER, 'button');
      await page.getByRole('treegrid').focus();
      await page.keyboard.press('Shift+F10');
      same(await menu(page), FOR_A_FOLDER, 'keyboard');
    },
  },
  {
    name: 'touch and hold opens the menu, and does not open the folder', at: '/projects/api', on: phone,
    async run(page) {
      const box = await page.locator(row('contracts')).boundingBox();
      must(box !== null, 'no row');
      await touch(page, box.x + 120, box.y + 20, { hold: 700 });
      same(await menu(page), FOR_A_FOLDER.map((one) => one.replace('Mac', 'phone')), 'hold');
      must(page.url().endsWith('/projects/api'), 'holding opened the folder');
      await page.locator(row('contracts')).getByRole('button', { name: 'More' }).tap();
      same(await menu(page), FOR_A_FOLDER.map((one) => one.replace('Mac', 'phone')), 'button');
      await touch(page, box.x + 120, box.y + 20);
      await page.getByRole('heading', { name: 'contracts' }).waitFor();
    },
  },
  {
    name: 'scrolling with a finger does not open the menu', at: '/photos/archive?as=rows', on: phone,
    async run(page) {
      await touch(page, 180, 600, { dy: -300, hold: 700 });
      await page.waitForTimeout(100);
      same(await page.locator('[role=menu]').count(), 0, 'menus');
      must((await page.locator('.scroll').evaluate((el) => el.scrollTop)) > 100, 'it did not scroll');
    },
  },
  {
    name: 'the keyboard reaches everything', at: '/', on: desktop,
    async run(page) {
      const list = page.getByRole('treegrid');
      for (let i = 0; i < 40 && !(await list.evaluate((el) => el === document.activeElement)); i++) await page.keyboard.press('Tab');
      must(await list.evaluate((el) => el === document.activeElement), 'Tab never reached the list');
      const at = () => page.locator('[aria-selected=true] b').innerText();
      const ring = () => page.locator('[aria-selected=true]').evaluate((el) => getComputedStyle(el).boxShadow);
      same(await at(), 'photos', 'first row');
      must((await ring()) !== 'none', 'the row with focus looks like any other');
      await page.keyboard.press('ArrowRight');
      await page.keyboard.press('ArrowRight');
      same(await at(), 'archive', 'inside photos');
      await page.keyboard.press('ArrowLeft');
      await page.keyboard.press('ArrowLeft');
      same(await page.locator(row('photos')).getAttribute('aria-expanded'), 'false', 'closed again');
      await page.keyboard.type('hand');
      same(await at(), 'handbook.md', 'typing a name');
      await page.keyboard.press('F2');
      await page.keyboard.type('rules');
      await page.keyboard.press('Enter');
      await page.locator(row('rules.md')).waitFor();
      await page.keyboard.press('Tab');
      await page.keyboard.press('Tab');
      await page.keyboard.press('/');
      await page.keyboard.type('projects/bo');
      await page.keyboard.press('Tab');
      await page.keyboard.press('Enter');
      await page.getByRole('heading', { name: 'boathouse', level: 1 }).waitFor();
    },
  },
  {
    name: 'enter opens, back returns to the same row', at: '/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('contracts')).dblclick();
      await page.getByRole('heading', { name: 'contracts', level: 1 }).waitFor();
      await page.goBack();
      await page.getByRole('heading', { name: 'api', level: 1 }).waitFor();
      same(await page.locator('[aria-selected=true] b').innerText(), 'contracts', 'chosen row');
    },
  },
  {
    name: 'always sync covers what is inside, and can be undone', at: '/projects/api', on: desktop,
    async run(page) {
      const marks = () => page.locator(`${drawn} .where`).evaluateAll((all) => all.map((one) => one.getAttribute('aria-label')));
      await page.locator(row('contracts')).getByRole('button', { name: 'Look inside' }).click();
      const before = await marks();
      await page.locator(row('contracts')).click({ button: 'right' });
      await page.getByRole('menuitemcheckbox', { name: 'Always sync' }).click();
      same((await marks()).slice(1, 4), ['Always synced', 'Always synced', 'Always synced'], 'after');
      await page.getByRole('button', { name: 'Undo' }).click();
      same((await marks())[1], before[1], 'after undo');
    },
  },
  {
    name: 'dropping a file on a folder sends it there', at: '/projects', on: desktop,
    async run(page) {
      const data = await page.evaluateHandle(() => {
        const all = new DataTransfer();
        all.items.add(new File(['x'.repeat(2000)], 'tide table.txt'));
        return all;
      });
      await page.dispatchEvent(row('boathouse'), 'dragenter', { dataTransfer: data });
      await page.getByText('Drop to add to /projects/boathouse').waitFor();
      await page.dispatchEvent(row('boathouse'), 'drop', { dataTransfer: data });
      await page.locator(`${row('tide table.txt')} .now`).getByText('Sending').waitFor();
    },
  },
  {
    name: 'moving shows places that do not fit, with the reason', at: '/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('README.md')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Move', exact: true }).click();
      const dialog = page.getByRole('dialog');
      await dialog.getByRole('button', { name: 'Tidewater' }).click();
      await dialog.getByText('No access').waitFor();
      await dialog.getByRole('button', { name: 'photos' }).click();
      await dialog.getByRole('button', { name: 'Move here' }).click();
      same(await page.locator(row('README.md')).count(), 0, 'still here');
      await page.getByRole('button', { name: 'Undo' }).click();
      await page.locator(row('README.md')).waitFor();
    },
  },
  {
    name: 'clicking outside or swiping down closes a flyout', at: '/projects/api', on: phone,
    async run(page) {
      const open = async () => {
        await page.locator(row('README.md')).getByRole('button', { name: 'More' }).tap();
        await page.getByRole('menuitem', { name: 'Move', exact: true }).tap();
        await page.getByRole('dialog').waitFor();
        await page.waitForTimeout(450);
      };
      await open();
      await page.touchscreen.tap(195, 40);
      await page.getByRole('dialog').waitFor({ state: 'detached' });
      await open();
      const box = await page.getByRole('dialog').boundingBox();
      must(box !== null, 'no flyout');
      await touch(page, 195, box.y + 30, { dy: 200 });
      await page.getByRole('dialog').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'sharing opens over the folder, and closing it stays there', at: '/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('contracts')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Share' }).click();
      await page.getByRole('dialog').waitFor();
      await page.keyboard.press('Escape');
      await page.getByRole('dialog').waitFor({ state: 'detached' });
      await page.getByRole('heading', { name: 'api', level: 1 }).waitFor();
      same(await page.locator('[aria-selected=true] b').innerText(), 'contracts', 'chosen row');
    },
  },
  {
    name: 'follows the system theme while open', at: '/', on: { ...desktop, colorScheme: 'light' },
    async run(page) {
      const ground = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
      const light = await ground();
      await page.emulateMedia({ colorScheme: 'dark' });
      must((await ground()) !== light, 'the background stayed the same');
    },
  },
  {
    name: 'nothing moves with reduced motion', at: '/', on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      await page.locator(row('projects')).dblclick();
      same(await page.evaluate(() => document.getAnimations().length), 0, 'animations');
    },
  },
  {
    name: 'fits a small phone', at: '/projects/api', on: { ...phone, viewport: { width: 320, height: 568 } },
    async run(page) {
      same(await page.evaluate(() => document.documentElement.scrollWidth), 320, 'width');
    },
  },
  ...(['rows', 'pictures'] as const).map((as): Check => ({
    name: `50,000 files as ${as}, scrolling`, at: `/photos/archive?as=${as}`, on: { ...desktop, deviceScaleFactor: 2 }, alone: true,
    async run(page) {
      await page.mouse.move(700, 500);
      const { typical, slow, worst, frames } = await scrollFrames(page);
      const far = await page.locator('.scroll').evaluate((el) => el.scrollTop);
      must(far > 5000, `it only scrolled ${far} pixels`);
      const count = await page.locator(as === 'rows' ? drawn : '[role=option]').count();
      must(count > 0 && count < 120, `${count} rows are drawn`);
      must(typical < 18 && slow < 34, `a frame takes ${typical} ms, and ${slow} ms for the slowest 1%`);
      await page.getByRole(as === 'rows' ? 'treegrid' : 'listbox').focus();
      await page.keyboard.press('End');
      await page.getByText('IMG_50000.jpg').first().waitFor();
      return `${count} drawn, ${frames} frames, ${typical} ms typical, ${slow} ms slowest 1%, ${worst} ms worst`;
    },
  })),
];
