import { desktop, phone } from './site.ts';
import { boxOf, type Check, menu, must, part, same, scrollFrames, touch } from './try.ts';

const row = (name: string) => `[role=row]:has(b:text-is("${name}"))`;
const ENTRIES = ['Open', 'Share', 'Always sync', 'Copy link', 'Rename', 'Move', 'Move to trash'];
const lanes = (page: import('playwright').Page) => page.locator('[data-lane]').evaluateAll((all) => Object.fromEntries(all.map((one) => [one.getAttribute('data-lane'), [...one.querySelectorAll('[data-card]')].map((card) => card.getAttribute('data-card'))])));

export const CHECKS: Check[] = [
  {
    name: 'menu: right-click, the button and the keyboard open the same one', at: '/screen/tree', on: desktop,
    async run(page) {
      await page.locator(row('contracts')).click({ button: 'right' });
      same(await menu(page), ENTRIES, 'right-click');
      await page.locator(row('contracts')).getByRole('button', { name: 'More' }).click();
      same(await menu(page), ENTRIES, 'button');
      await page.getByRole('treegrid').focus();
      await page.keyboard.press('Shift+F10');
      same(await menu(page), ENTRIES, 'keyboard');
    },
  },
  {
    name: 'menu: says why something cannot be done, and shows the command', at: '/screen/tree', on: desktop,
    async run(page) {
      await page.locator(row('code')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Move Needs Admin' }).waitFor();
      must(await page.getByRole('menuitem', { name: 'Move Needs Admin' }).isDisabled(), 'it can be pressed');
      await page.getByRole('menuitem', { name: 'Share' }).hover();
      await page.getByText('nbk share "code"').waitFor();
    },
  },
  {
    name: 'menu: touch and hold opens it, a tap opens the thing', at: '/screen/tree', on: phone,
    async run(page) {
      const box = await boxOf(page, row('contracts'));
      await touch(page, box.x + 120, box.y + 20, { hold: 700 });
      same(await menu(page), ENTRIES, 'hold');
      same(await page.locator('.nb-notice').count(), 0, 'things opened by holding');
      await touch(page, box.x + 120, box.y + 20);
      await page.getByText('Opened contracts').waitFor();
    },
  },
  {
    name: 'browse: scrolling with a finger does nothing else', at: '/screen/pictures', on: phone,
    async run(page) {
      await touch(page, 180, 600, { dy: -300, hold: 700 });
      same(await page.locator('[role=menu]').count(), 0, 'menus');
      must((await page.locator('.nb-scroll').evaluate((el) => el.scrollTop)) > 100, 'it did not scroll');
    },
  },
  {
    name: 'browse: swiping a row does its action, and half a swipe does not', at: '/screen/tree', on: phone,
    async run(page) {
      const box = await boxOf(page, row('launch'));
      await touch(page, 300, box.y + 30, { dx: -50 });
      await page.waitForTimeout(80);
      same(await page.locator('.nb-notice').count(), 0, 'notices after half a swipe');
      await touch(page, 300, box.y + 30, { dx: -160 });
      await page.getByText('launch is in the trash').waitFor();
    },
  },
  {
    name: 'browse: the keyboard reaches everything', at: '/screen/tree', on: desktop,
    async run(page) {
      const list = page.getByRole('treegrid');
      for (let i = 0; i < 40 && !(await list.evaluate((el) => el === document.activeElement)); i++) await page.keyboard.press('Tab');
      must(await list.evaluate((el) => el === document.activeElement), 'Tab never reached the list');
      const at = () => page.locator('[role=row][aria-selected=true] b').innerText();
      await page.keyboard.press('Home');
      same(await at(), 'code', 'first row');
      must((await page.locator('[role=row][aria-selected=true]').evaluate((el) => getComputedStyle(el).boxShadow)) !== 'none', 'the row with focus looks like any other');
      await page.keyboard.press('ArrowRight');
      await page.keyboard.press('ArrowRight');
      same(await at(), 'src', 'inside code');
      await page.keyboard.press('ArrowLeft');
      await page.keyboard.press('ArrowLeft');
      same(await page.locator(row('code')).getAttribute('aria-expanded'), 'false', 'closed again');
      await page.keyboard.type('sur');
      same(await at(), 'survey.pdf', 'typing a name');
      await page.keyboard.press('F2');
      await page.keyboard.type('depths');
      await page.keyboard.press('Enter');
      await page.getByText('Renamed to depths.pdf').waitFor();
      await page.keyboard.press('Backspace');
      await page.getByText('survey.pdf is in the trash').waitFor();
    },
  },
  {
    name: 'browse: several can be marked, and share one menu', at: '/screen/tree', on: desktop,
    async run(page) {
      await page.locator(row('contracts')).click();
      await page.locator(row('launch')).click({ modifiers: ['Shift'] });
      same(await page.locator('[role=row][data-marked]').count(), 3, 'marked rows');
      await page.locator(row('interviews')).click({ button: 'right' });
      same(await menu(page), ['Move to trash'], 'menu');
      await page.locator(row('budget.md')).click();
      same(await page.locator('[role=row][data-marked]').count(), 0, 'marked rows after a click');
    },
  },
  {
    name: 'path: slash lets you type one', at: '/screen/tree', on: desktop,
    async run(page) {
      await page.keyboard.press('/');
      await page.keyboard.type('con');
      await page.getByRole('option', { name: 'contracts/' }).waitFor();
      await page.keyboard.press('Tab');
      same(await page.getByRole('combobox', { name: 'Path' }).inputValue(), '/projects/api/contracts/', 'completed');
      await page.keyboard.press('Escape');
      await page.getByRole('heading', { name: 'api', level: 1 }).waitFor();
    },
  },
  {
    name: 'drop: a file on a folder says where it goes', at: '/screen/tree', on: desktop,
    async run(page) {
      const data = await page.evaluateHandle(() => {
        const all = new DataTransfer();
        all.items.add(new File(['x'], 'tide table.txt'));
        return all;
      });
      await page.dispatchEvent(row('contracts'), 'dragenter', { dataTransfer: data });
      await page.getByText('Drop to add to /projects/api/contracts').waitFor();
      same(await page.locator('[role=row][data-target] b').innerText(), 'contracts', 'lit row');
    },
  },
  {
    name: 'board: a card can be dragged with a mouse', at: '/screen/board', on: desktop,
    async run(page) {
      const card = await boxOf(page, '[data-card=t2]');
      const target = await boxOf(page, '[data-card=t4]');
      await page.mouse.move(card.x + 40, card.y + 20);
      await page.mouse.down();
      await page.mouse.move(card.x + 60, card.y + 30, { steps: 3 });
      await page.mouse.move(target.x + 60, target.y + 6, { steps: 8 });
      await page.mouse.up();
      same((await lanes(page)).doing, ['t1', 't2', 't4'], 'Doing');
    },
  },
  {
    name: 'board: and with a finger after a short hold, and with the keyboard', at: '/screen/board', on: phone,
    async run(page) {
      const card = await boxOf(page, '[data-card=t2]');
      const last = await boxOf(page, '[data-card=t6]');
      await touch(page, card.x + 60, card.y + 30, { first: 350, dy: last.y + last.height - card.y, hold: 80 });
      same((await lanes(page)).todo, ['t3', 't6', 't2'], 'after the finger');
      await page.locator('[data-card=t3]').focus();
      for (const key of [' ', 'ArrowRight', ' ']) await page.keyboard.press(key);
      same((await lanes(page)).doing, ['t3', 't1', 't4'], 'after the keyboard');
      await page.getByText('is in Doing').waitFor({ state: 'attached' });
    },
  },
  {
    name: 'dialog: a click outside or Escape closes it, and focus comes back', at: '/sheet/do', on: desktop,
    async run(page) {
      const open = page.getByRole('button', { name: 'Open a dialog' });
      await open.click();
      await page.getByRole('dialog').waitFor();
      must(await page.getByRole('textbox', { name: 'Name' }).evaluate((el) => el === document.activeElement), 'the first field has no focus');
      await page.keyboard.press('Escape');
      await page.getByRole('dialog').waitFor({ state: 'detached' });
      // It comes back a moment after the dialog is gone.
      await page.waitForFunction(() => document.activeElement?.textContent === 'Open a dialog', undefined, { timeout: 2000 });
      await open.click();
      await page.getByRole('dialog').waitFor();
      await page.mouse.click(20, 400);
      await page.getByRole('dialog').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'dialog: a click right after opening counts, every time', at: '/sheet/do', on: desktop,
    async run(page) {
      for (let i = 0; i < 8; i++) {
        await page.getByRole('button', { name: 'Open a dialog' }).click();
        await page.getByRole('dialog').waitFor();
        await page.mouse.click(20, 400);
        await page.getByRole('dialog').waitFor({ state: 'detached', timeout: 1500 });
      }
    },
  },
  {
    name: 'dialog: on a phone it is a flyout, and a swipe down closes it', at: '/sheet/do', on: phone,
    async run(page) {
      await page.getByRole('button', { name: 'Open a dialog' }).tap();
      await page.getByRole('dialog').waitFor();
      await page.waitForTimeout(450);
      const box = await boxOf(page, '[role=dialog]');
      same(Math.round(box.y + box.height), 844, 'its bottom');
      await touch(page, 195, box.y + 30, { dy: 200 });
      await page.getByRole('dialog').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'form: says what is missing, and goes there', at: '/sheet/ask', on: desktop,
    async run(page) {
      const form = part(page, 'Form: empty, press the button to see what is missing');
      await form.getByRole('button', { name: 'Make the event' }).click();
      await form.getByText('Title is needed').waitFor();
      await form.getByText('Starts is needed').waitFor();
      must(await form.getByRole('textbox', { name: 'Title' }).evaluate((el) => el === document.activeElement), 'the first wrong field has no focus');
      await page.keyboard.type('x');
      same(await form.getByText('Title is needed').count(), 0, 'the message after typing');
    },
  },
  {
    name: 'form: steps keep what was filled in', at: '/sheet/ask', on: desktop,
    async run(page) {
      const form = part(page, 'Form: in steps');
      await form.getByRole('textbox', { name: 'Title' }).fill('Regatta');
      await form.getByRole('button', { name: 'Calendar' }).click();
      await page.getByRole('option', { name: 'boats' }).click();
      await form.getByRole('button', { name: 'Next' }).click();
      await form.getByText('2 of 2').waitFor();
      await form.getByRole('button', { name: 'Back' }).click();
      same(await form.getByRole('textbox', { name: 'Title' }).inputValue(), 'Regatta', 'the title');
    },
  },
  {
    name: 'pick: finds by typing, and leaves out what cannot be picked', at: '/sheet/ask', on: desktop,
    async run(page) {
      const field = part(page, 'PickOne: picked, empty, not allowed').getByRole('button', { name: 'Status' }).first();
      await field.click();
      await page.getByRole('combobox', { name: 'Find status' }).fill('ne');
      must(await page.getByRole('option', { name: 'Never' }).isDisabled(), 'Never can be picked');
      await page.getByRole('combobox', { name: 'Find status' }).fill('harbor');
      await page.keyboard.press('Enter');
      same(await field.innerText(), 'Waiting for the harbor', 'picked');
    },
  },
  {
    name: 'pick: a moment, by day and by typing the time', at: '/sheet/ask', on: desktop,
    async run(page) {
      const field = part(page, 'PickTime: a day, and a moment').getByRole('button', { name: 'Starts' });
      await field.click();
      await page.getByRole('dialog').getByRole('button', { name: 'Thu 31 Dec' }).click();
      await page.getByRole('textbox', { name: 'Time' }).fill('3:30pm');
      await page.keyboard.press('Enter');
      same(await field.innerText(), 'Thu 31 Dec, 15:30', 'picked');
    },
  },
  {
    name: 'compose: offers people after @, and keeps new lines', at: '/screen/chat', on: desktop,
    async run(page) {
      const box = page.getByRole('textbox', { name: 'Message #harbor' });
      await box.click();
      await page.keyboard.type('ask @da');
      await page.getByRole('option', { name: 'Dana' }).waitFor();
      await page.keyboard.press('Enter');
      same(await box.inputValue(), 'ask @Dana ', 'after choosing');
      await page.keyboard.press('Shift+Enter');
      await page.keyboard.type('please');
      same(await box.inputValue(), 'ask @Dana \nplease', 'with a new line');
      await page.keyboard.press('Enter');
      same(await box.inputValue(), '', 'after sending');
    },
  },
  {
    name: 'thread: starts at the newest message', at: '/screen/chat', on: { ...desktop, viewport: { width: 1200, height: 420 } },
    async run(page) {
      const gap = await page.locator('.nb-scroll').evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
      must(gap < 2, `${gap} pixels from the end`);
    },
  },
  {
    name: 'command bar: finds things and actions from the keyboard', at: '/screen/tree', on: desktop,
    async run(page) {
      await page.keyboard.press(process.platform === 'darwin' ? 'Meta+K' : 'Control+K');
      await page.getByRole('combobox', { name: 'Search, or do something' }).waitFor();
      await page.keyboard.type('copy link');
      await page.getByRole('option', { name: 'Copy link' }).waitFor();
      await page.keyboard.press('Enter');
      await page.getByText('Link copied').waitFor();
    },
  },
  {
    name: 'panel: opens beside the page, and as a flyout on a phone', at: '/screen/note', on: phone,
    async run(page) {
      await page.getByRole('button', { name: 'Comments, 1' }).tap();
      await page.getByRole('dialog', { name: 'Comments' }).getByText('Is that people or boats?').waitFor();
    },
  },
  {
    name: 'history: the slider moves with the keyboard', at: '/sheet/looks', on: desktop,
    async run(page) {
      const shown = part(page, 'History: now');
      await shown.getByRole('slider', { name: 'Version' }).focus();
      await page.keyboard.press('ArrowLeft');
      await shown.getByText('made it warmer').waitFor();
      await shown.getByRole('button', { name: 'Back to now' }).click();
      await shown.getByText('replaced the picture').waitFor();
    },
  },
  {
    name: 'nothing moves with reduced motion', at: '/screen/tree', on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      await page.locator(row('contracts')).click({ button: 'right' });
      same(await page.evaluate(() => document.getAnimations().length), 0, 'animations');
    },
  },
  {
    name: 'follows the system theme while open', at: '/screen/tree', on: { ...desktop, colorScheme: 'light' },
    async run(page) {
      const ground = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
      const light = await ground();
      await page.emulateMedia({ colorScheme: 'dark' });
      must((await ground()) !== light, 'the background stayed the same');
    },
  },
  ...['tree', 'letter', 'chat', 'board', 'note', 'code', 'settings'].map((id): Check => ({
    name: `${id}: fits a small phone`, at: `/screen/${id}`, on: { ...phone, viewport: { width: 320, height: 568 } },
    async run(page) {
      same(await page.evaluate(() => document.documentElement.scrollWidth), 320, 'width');
    },
  })),
  {
    // The frame times are printed and decide nothing: they depend on the
    // machine. How much is drawn does not.
    name: 'browse: 50,000 pictures, scrolling', at: '/screen/pictures', on: { ...desktop, deviceScaleFactor: 2 }, alone: true,
    async run(page) {
      await page.mouse.move(700, 500);
      const { typical, slow, frames } = await scrollFrames(page);
      const far = await page.locator('.nb-scroll').evaluate((el) => el.scrollTop);
      must(far > 5000, `it only scrolled ${far} pixels`);
      const drawn = await page.locator('[role=option]').count();
      must(drawn > 0 && drawn < 140, `${drawn} are drawn`);
      await page.getByRole('listbox').focus();
      await page.keyboard.press('End');
      await page.getByRole('option', { name: 'IMG_50000.jpg' }).waitFor();
      return `${drawn} drawn, ${frames} frames, ${typical} ms typical, ${slow} ms slowest 1%`;
    },
  },
];
