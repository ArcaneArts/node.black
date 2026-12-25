// Uses a table the way a person would. A part of `pnpm check table`.

import { boxOf, type Check, desktop, menu, must, phone, same, scrollFrames, touch } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const TASKS = '/at/projects/boathouse/launch%20tasks';
const EMPTY = '/at/projects/boathouse/new%20table';
const MANY = '/at/projects/boathouse/every%20task%20ever?rows=100000';
const CRANE = 'Book the crane for Friday';
const HULL = 'Paint the hull of the small boat';
type Wire = { run: (op: string, input: unknown) => Promise<unknown>; other: (who: string, op: string, input: unknown) => Promise<unknown>; plug: (on: boolean) => void };
type Rec = { id: string; fields: Record<string, unknown> };
const run = (page: Page, op: string, input: unknown) => page.evaluate(([what, sent]) => (window as unknown as { wire: Wire }).wire.run(what, sent), [op, input] as const);
/** What the made-up server really has. */
const rows = async (page: Page, table = 'launch-tasks'): Promise<Rec[]> => ((await run(page, 'query', { ref: `node:${table}`, query: { kind: 'row', limit: 500, sort: [{ field: 'pos' }] } })) as { items: Rec[] }).items;
const rowCalled = async (page: Page, title: string, table?: string) => (await rows(page, table)).find((one) => one.fields.title === title)?.fields;
const until = async (page: Page, what: string, test: () => Promise<boolean>) => {
  for (let i = 0; i < 60; i++) { if (await test()) return; await page.waitForTimeout(50); }
  must(false, what);
};
const has = (page: Page, title: string, field: string, value: unknown, table?: string) => until(page, `${field} of ${title} never became ${JSON.stringify(value)}`, async () => JSON.stringify((await rowCalled(page, title, table))?.[field] ?? null) === JSON.stringify(value));
const line = (page: Page, title: string) => page.locator(`.tb-row:has(.tb-cell[data-title] .tb-text:text-is("${title}"))`);
const COLUMNS = ['title', 'status', 'owner', 'due', 'priority', 'tags', 'cost', 'hours'];
const cell = (page: Page, title: string, field: string) => line(page, title).locator(`[aria-colindex="${COLUMNS.indexOf(field) + 1}"]`);
/** Chooses a cell. The columns far to the right are only there after scrolling. */
const pick = async (page: Page, title: string, field: string) => {
  const box = page.locator('.tb-scroll');
  const right = COLUMNS.indexOf(field) > 4;
  await box.evaluate((el, to) => { el.scrollLeft = to ? 500 : 0; }, right);
  await cell(page, title, field).click();
};
const at = (page: Page) => page.locator('.tb-type').getAttribute('aria-label');
const ready = (page: Page) => line(page, CRANE).waitFor();
const add = (page: Page, group = 0) => page.getByRole('textbox', { name: 'Add a row' }).nth(group);
/** Puts something on the clipboard and pastes it, as if it came from Excel. */
const paste = (page: Page, text: string) => page.locator('.tb-type').evaluate((el, said) => { const data = new DataTransfer(); data.setData('text/plain', said); el.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true })); }, text);
const copy = (page: Page) => page.locator('.tb-type').evaluate((el) => { const data = new DataTransfer(); el.dispatchEvent(new ClipboardEvent('copy', { clipboardData: data, bubbles: true, cancelable: true })); return data.getData('text/plain'); });

export const TABLE: Check[] = [
  {
    name: 'table: typing goes into the cell, and Enter and Tab go on', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await pick(page, CRANE, 'hours');
      await page.keyboard.type('3.5');
      await page.keyboard.press('Enter');
      must((await at(page))?.startsWith('Hours: 14.') === true, `Enter went to ${await at(page)}`);
      await page.keyboard.type('15');
      await page.keyboard.press('Tab');
      await has(page, CRANE, 'hours', 3.5);
      await has(page, HULL, 'hours', 15);
      await pick(page, CRANE, 'title');
      await page.keyboard.press('Enter');
      await page.keyboard.press('End');
      await page.keyboard.type(' at noon');
      await page.keyboard.press('Escape');
      await page.waitForTimeout(150);
      must((await rowCalled(page, CRANE)) !== undefined, 'Escape kept what was typed');
    },
  },
  {
    name: 'table: a status, a person and a day are typed as words', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await pick(page, HULL, 'status');
      await page.keyboard.type('wai');
      same(await page.getByRole('option').allInnerTexts(), ['Waiting'], 'what fits');
      await page.keyboard.press('Enter');
      await has(page, HULL, 'status', 'waiting');
      await pick(page, HULL, 'owner');
      await page.keyboard.type('da');
      await page.keyboard.press('Tab');
      await has(page, HULL, 'owner', 'dana');
      must((await at(page))?.startsWith('Due: 28 Dec') === true, `Tab went to ${await at(page)}`);
      await page.keyboard.type('tomorrow');
      await page.locator('.tb-days').getByText('Tomorrow', { exact: true }).waitFor();
      await page.keyboard.press('Enter');
      await has(page, HULL, 'due', '2026-12-25');
      await cell(page, HULL, 'due').getByText('25 Dec').waitFor();
    },
  },
  {
    name: 'table: done is crossed off at once, and Command+Z and Shift bring both back', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await pick(page, HULL, 'status');
      await page.keyboard.type('done');
      await page.keyboard.press('Enter');
      await page.locator(`.tb-row[data-done]:has-text("${HULL}")`).waitFor();
      await has(page, HULL, 'done', true);
      await page.keyboard.press('ControlOrMeta+z');
      await has(page, HULL, 'status', 'doing');
      await page.keyboard.press('ControlOrMeta+Shift+z');
      await has(page, HULL, 'status', 'done');
    },
  },
  {
    name: 'table: a block is copied the way Excel reads it, and pasted with new rows', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await pick(page, CRANE, 'due');
      await page.keyboard.press('Shift+ArrowDown');
      for (let i = 0; i < 4; i++) await page.keyboard.press('Shift+ArrowRight');
      same(await copy(page), '2026-12-25\tUrgent\tHarbor\t480\t2\n2026-12-28\tHigh\tBoats\t210.5\t14', 'the block');
      await pick(page, 'Print the map', 'title');
      await paste(page, 'Print the map twice\tdone\r\n"Two\nlines"\tdoing\r\nThe last one\tto do\r\n');
      await page.getByText('Pasted, with 2 new rows').waitFor();
      await has(page, 'Print the map twice', 'status', 'done');
      await has(page, 'Two\nlines', 'status', 'doing');
      await has(page, 'The last one', 'status', 'to_do');
      await page.getByRole('button', { name: 'Undo' }).click();
      await until(page, 'undo left some of it', async () => (await rows(page)).every((one) => one.fields.title !== 'The last one') && (await rowCalled(page, 'Print the map')) !== undefined);
    },
  },
  {
    name: 'table: what does not fit is said, and the rest is kept', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await pick(page, CRANE, 'cost');
      await paste(page, '500\nmany\n70');
      await page.getByText('1 cell did not fit: many is not a number').waitFor();
      await has(page, CRANE, 'cost', 500);
      await has(page, HULL, 'cost', 210.5);
      await has(page, 'Write the launch page', 'cost', 70);
    },
  },
  {
    name: 'table: filling down, by the corner and by key', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await pick(page, CRANE, 'hours');
      await page.keyboard.type('10');
      await page.keyboard.press('Enter');
      await page.keyboard.type('20');
      await page.keyboard.press('Enter');
      await has(page, HULL, 'hours', 20);
      await pick(page, CRANE, 'hours');
      await page.keyboard.press('Shift+ArrowDown');
      const corner = await boxOf(page, '.tb-handle');
      await page.mouse.move(corner.x + 5, corner.y + 5);
      await page.mouse.down();
      const to = await cell(page, 'Order new fenders', 'hours').boundingBox();
      await page.mouse.move(corner.x + 5, (to?.y ?? 0) + 17, { steps: 6 });
      await page.mouse.up();
      await has(page, 'Order new fenders', 'hours', 50);
      await has(page, 'Write the launch page', 'hours', 30);
      await pick(page, 'Write the launch page', 'priority');
      await page.keyboard.press('Shift+ArrowDown');
      await page.keyboard.press('Shift+ArrowDown');
      await page.keyboard.press('ControlOrMeta+d');
      await has(page, 'Order new fenders', 'priority', 'high');
    },
  },
  {
    name: 'table: a whole task in one line, and a word that is part of the name', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await page.locator('.tb-type').focus();
      await page.keyboard.press('ControlOrMeta+Enter');
      must(await add(page).evaluate((el) => el === document.activeElement), 'the key did not lead to the field');
      await page.keyboard.type('Call Noor tomorrow @dana !high #boats');
      same(await page.locator('.tb-marks button').allInnerTexts(), ['Tomorrow', 'Dana', 'High', 'Boats'], 'what was understood');
      await page.keyboard.press('Enter');
      await line(page, 'Call Noor').waitFor();
      await has(page, 'Call Noor', 'due', '2026-12-25');
      const made = await rowCalled(page, 'Call Noor');
      same([made?.owner, made?.priority, made?.tags, made?.status], ['dana', 'high', ['boats'], 'to_do'], 'the task');
      await page.keyboard.type('Watch Tomorrow Never Dies');
      await page.getByRole('button', { name: /^Tomorrow\. Keep/ }).click();
      await page.keyboard.press('Enter');
      await line(page, 'Watch Tomorrow Never Dies').waitFor();
      same((await rowCalled(page, 'Watch Tomorrow Never Dies'))?.due, undefined, 'its day');
      // One after the other, further than the screen is high.
      for (let i = 1; i <= 25; i++) { await page.keyboard.type(`Rope ${i}`); await page.keyboard.press('Enter'); }
      await line(page, 'Rope 25').waitFor();
      const [field, box] = [await add(page).boundingBox(), await page.locator('.tb-scroll').boundingBox()];
      must(field !== null && box !== null && field.y + field.height <= box.y + box.height + 1, 'the field went out of sight');
      const made25 = (await rows(page)).filter((one) => String(one.fields.title).startsWith('Rope ')).map((one) => one.fields.title);
      same(made25, Array.from({ length: 25 }, (_, i) => `Rope ${i + 1}`), 'the order');
    },
  },
  {
    name: 'table: a new row under this one, also in the middle', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await pick(page, HULL, 'status');
      await page.keyboard.press('Shift+Enter');
      await until(page, 'the new row was not selected', async () => (await at(page)) === 'Task: empty. ');
      await page.keyboard.type('And the other side');
      await page.keyboard.press('Enter');
      await line(page, 'And the other side').waitFor();
      await until(page, 'it is not under the row', async () => { const all = (await rows(page)).filter((one) => !one.fields.parent).map((one) => one.fields.title); return all.indexOf('And the other side') === all.indexOf(HULL) + 1; });
    },
  },
  {
    name: 'table: groups fold, and a row added in one belongs to it', at: `${TASKS}?view=by_status`, on: desktop,
    async run(page) {
      await ready(page);
      await add(page, 1).fill('Oil the winch');
      await page.keyboard.press('Enter');
      await has(page, 'Oil the winch', 'status', 'doing');
      await page.locator('.tb-group', { hasText: 'Doing' }).getByRole('button').click();
      await line(page, CRANE).waitFor({ state: 'detached' });
      await line(page, 'Print the map').waitFor();
    },
  },
  {
    name: 'table: subtasks open below their task', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await line(page, CRANE).getByRole('button', { name: '2 subtasks' }).click();
      await line(page, 'Ask how long it takes').waitFor();
      await pick(page, CRANE, 'title');
      await page.keyboard.press('ControlOrMeta+ArrowLeft');
      await line(page, 'Ask how long it takes').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'table: columns are sorted, hidden, made wider and moved', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      const heads = () => page.getByRole('columnheader').allInnerTexts();
      const head = (name: string) => page.getByRole('columnheader', { name, exact: true });
      await head('Owner').click();
      same(await menu(page), ['Sort upward', 'Sort downward', 'Group by this', 'Rename', 'Hide', 'Remove'], 'the menu');
      await head('Owner').click();
      await page.getByRole('menuitem', { name: 'Hide' }).click();
      await head('Owner').waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Undo' }).click();
      await head('Owner').waitFor();
      const from = await head('Status').boundingBox();
      const edge = { x: (from?.x ?? 0) + (from?.width ?? 0), y: (from?.y ?? 0) + 17 };
      await page.mouse.move(edge.x, edge.y);
      await page.mouse.down();
      await page.mouse.move(edge.x + 60, edge.y, { steps: 5 });
      await page.mouse.up();
      await until(page, 'the column is not wider', async () => Math.round((await head('Status').boundingBox())?.width ?? 0) === 200);
      const [due, status] = [await head('Due').boundingBox(), await head('Status').boundingBox()];
      await page.mouse.move((due?.x ?? 0) + 30, edge.y);
      await page.mouse.down();
      await page.mouse.move((status?.x ?? 0) + 20, edge.y, { steps: 8 });
      await page.mouse.up();
      await until(page, 'the column did not move', async () => (await heads()).slice(0, 3).join() === 'Task,Due,Status');
    },
  },
  {
    name: 'table: rows are removed and come back', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await pick(page, HULL, 'title');
      await page.keyboard.press('Shift+ArrowDown');
      await line(page, HULL).click({ button: 'right' });
      same(await menu(page), ['Archive', 'Remove 2 rows'], 'the menu');
      await page.keyboard.press('ControlOrMeta+Backspace');
      await line(page, HULL).waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Undo' }).click();
      await line(page, HULL).waitFor();
      await line(page, 'Write the launch page').waitFor();
    },
  },
  {
    name: 'table: somebody who can only read changes nothing, and hears why', at: `${TASKS}?me=claude`, on: desktop,
    async run(page) {
      await ready(page);
      same([await page.getByRole('button', { name: 'Add', exact: true }).count(), await add(page).count()], [0, 0], 'ways to add');
      await pick(page, CRANE, 'hours');
      await page.keyboard.press('Enter');
      await page.getByText('You can read this table. Changing it needs Write.').waitFor();
      await page.keyboard.press('Delete');
      await page.waitForTimeout(100);
      same((await rowCalled(page, CRANE))?.hours, 2, 'hours');
    },
  },
  {
    name: 'table: the keyboard gets in and out again', at: EMPTY, on: desktop,
    async run(page) {
      const field = page.locator('.tb-type');
      await field.waitFor({ state: 'attached' });
      await add(page).fill('The first row');
      await page.keyboard.press('Enter');
      await line(page, 'The first row').waitFor();
      const isIn = () => field.evaluate((el) => el === document.activeElement);
      for (let i = 0; i < 40 && !(await isIn()); i++) await page.keyboard.press('Tab');
      must(await isIn(), 'Tab never reached the grid');
      for (let i = 0; i < 8 && (await isIn()); i++) await page.keyboard.press('Tab');
      must(!(await isIn()), 'Tab never left the grid');
    },
  },
  {
    name: 'table: what somebody else changes shows up, and the selection stays on its row', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await pick(page, 'Order new fenders', 'title');
      await page.evaluate(() => (window as unknown as { wire: Wire }).wire.other('dana', 'call', { ref: 'node:launch-tasks', action: 'remove', input: { rows: ['t2'] } }));
      await line(page, HULL).waitFor({ state: 'detached' });
      must((await at(page))?.startsWith('Task: Order new fenders') === true, `it is on ${await at(page)}`);
    },
  },
  {
    name: 'table: a finger scrolls, taps to choose and taps again to change', at: TASKS, on: phone,
    async run(page) {
      await ready(page);
      const box = await boxOf(page, `.tb-row:has-text("${HULL}")`);
      await page.touchscreen.tap(box.x + 120, box.y + 17);
      same(await page.locator('.tb-type[data-on]').count(), 0, 'open after one tap');
      await page.touchscreen.tap(box.x + 120, box.y + 17);
      await page.locator('.tb-type[data-on]').waitFor();
      await page.keyboard.press('Escape');
      // A day that is there already is replaced, and what was understood of a
      // new task can be seen and pressed.
      await page.locator('.tb-scroll').evaluate((el) => { el.scrollLeft = 260; });
      await cell(page, HULL, 'due').tap();
      await cell(page, HULL, 'due').tap();
      await page.keyboard.type('tomorrow');
      await page.keyboard.press('Enter');
      await has(page, HULL, 'due', '2026-12-25');
      await add(page).tap();
      await page.keyboard.type('Oil it tomorrow @dana');
      await page.getByRole('button', { name: /^Dana\. Keep/ }).tap();
      await page.keyboard.press('Enter');
      await has(page, 'Oil it @dana', 'due', '2026-12-25');
      await page.locator('.tb-scroll').evaluate((el) => { el.scrollLeft = 0; });
      const far = () => page.locator('.tb-scroll').evaluate((el) => el.scrollLeft);
      await touch(page, 330, box.y + 17, { dx: -270 });
      await until(page, 'the finger did not scroll', async () => (await far()) > 50);
      same(await page.locator('.tb-block').count(), 0, 'blocks chosen by scrolling');
    },
  },
  {
    name: 'table: 100,000 rows and 60 columns, scrolling', at: MANY, on: { ...desktop, deviceScaleFactor: 2 }, alone: true,
    async run(page) {
      await page.locator('.tb-row').first().waitFor();
      await until(page, 'the whole order never came', async () => Number(await page.getByRole('grid').getAttribute('aria-rowcount')) > 100_000);
      await page.mouse.move(700, 500);
      const { typical, slow, frames } = await scrollFrames(page);
      const far = await page.locator('.tb-scroll').evaluate((el) => el.scrollTop);
      must(far > 5000, `it only scrolled ${far} pixels`);
      const drawn = await page.getByRole('gridcell').count();
      must(drawn > 0 && drawn < 900, `${drawn} cells are drawn`);
      await page.locator('.tb-type').focus();
      await page.keyboard.press('ControlOrMeta+End');
      await page.keyboard.press('ControlOrMeta+ArrowDown');
      await page.locator('.tb-row[aria-rowindex="100001"] .tb-text').first().waitFor();
      return `${drawn} cells drawn, ${frames} frames, ${typical} ms typical, ${slow} ms slowest 1%`;
    },
  },
];
