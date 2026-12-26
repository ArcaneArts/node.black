// Uses a table the way a person would. A part of `pnpm check table`.

import { boxOf, type Check, desktop, menu, must, phone, rest, same, scrollFrames, touch } from '@node-black/ui/testing';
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
/** Playwright scrolls to what still moves, and can put a column out of sight for good. */
const ready = async (page: Page) => { await line(page, CRANE).waitFor(); await rest(page); };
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
    name: 'table: typing what is chosen already keeps it, and pressing it takes it out', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await pick(page, CRANE, 'tags');
      await page.keyboard.type('har');
      await page.keyboard.press('Enter');
      await page.keyboard.type('boa');
      await page.keyboard.press('Enter');
      await has(page, CRANE, 'tags', ['harbor', 'boats']);
      await page.getByRole('option', { name: 'Harbor' }).click();
      await has(page, CRANE, 'tags', ['boats']);
      await page.keyboard.press('Enter');
      same(await page.locator('.tb-found').count(), 0, 'lists after a second Enter');
    },
  },
  {
    name: 'table: what fits nothing in the list is never dropped without a word', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await pick(page, HULL, 'owner');
      await page.keyboard.type('nobody we know');
      await page.keyboard.press('Enter');
      await page.getByText(/nobody here is called nobody we know/).waitFor();
      await has(page, HULL, 'owner', 'lee');
      await pick(page, HULL, 'status');
      await page.keyboard.type('sleeping');
      await page.keyboard.press('Enter');
      await page.getByText(/sleeping is not one of/).waitFor();
      await has(page, HULL, 'status', 'doing');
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
      same(await copy(page), '2026-12-25\tUrgent\tHarbor\t480\t2\n2026-12-28 to 2026-12-31\tHigh\tBoats\t210.5\t14', 'the block');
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
    name: 'table: Add begins a task and never finishes it, in groups as well', at: `${TASKS}?view=list`, on: desktop,
    async run(page) {
      await page.locator('.tb-line-of').first().waitFor();
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await page.keyboard.type('A pennant for each boat');
      await page.keyboard.press('Enter');
      await has(page, 'A pennant for each boat', 'status', 'to_do');
      await page.goto(page.url().replace('view=list', 'view=by_status'));
      await ready(page);
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await page.keyboard.type('Another pennant');
      await page.keyboard.press('Enter');
      await has(page, 'Another pennant', 'status', 'to_do');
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
    name: 'table: the menu of a table is short, and what programs do is not in it', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await page.locator('.nb-bar').getByRole('button', { name: 'More' }).first().click();
      const all = await menu(page);
      must(all.length > 3 && all.length < 13, `${all.length} entries: ${all.join(', ')}`);
      same(all.filter((one) => ['Add several', 'Change several', 'Paste', 'Show rows', 'Look at a CSV file', 'Fill in'].includes(one)), [], 'entries for programs');
    },
  },
  {
    name: 'table: columns are sorted, hidden, made wider and moved', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      const heads = () => page.getByRole('columnheader').allInnerTexts();
      const head = (name: string) => page.getByRole('columnheader', { name, exact: true });
      await head('Owner').click();
      same(await menu(page), ['Sort upward', 'Sort downward', 'Filter', 'Group by this', 'Edit', 'Another type', 'Add beside it', 'Hide', 'Remove'], 'the menu');
      await head('Owner').click();
      await page.getByRole('menuitem', { name: 'Hide' }).click();
      await head('Owner').waitFor({ state: 'detached' });
      await page.getByText('Owner is hidden, for everybody.').waitFor();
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
      // Kept to oneself, everybody else has all of it again.
      await page.getByRole('button', { name: 'Only for me' }).click();
      await page.getByRole('tab', { name: 'All tasks, mine', selected: true }).waitFor();
      same(await head('Owner').count(), 0, 'the hidden column in my view');
      await page.getByRole('tab', { name: 'All tasks', exact: true }).click();
      await head('Owner').waitFor();
    },
  },
  {
    name: 'table: a column is made with its choices, and its choices are changed', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      const dialog = page.getByRole('dialog');
      const head = (name: string) => page.getByRole('columnheader', { name, exact: true });
      await page.locator('.tb-scroll').evaluate((el) => { el.scrollLeft = el.scrollWidth; });
      await page.getByRole('button', { name: 'Add a column' }).click();
      await dialog.getByRole('textbox', { name: 'Name' }).fill('Size');
      same(await dialog.getByText('Choices', { exact: true }).count(), 0, 'choices for a text');
      await dialog.getByRole('button', { name: /^Type/ }).click();
      await page.getByRole('option', { name: /^One choice/ }).click();
      await dialog.getByRole('textbox', { name: 'Choices' }).fill('Small\nLarge');
      await dialog.getByRole('button', { name: 'Add the column' }).click();
      await dialog.waitFor({ state: 'detached' });
      await page.locator('.tb-scroll').evaluate((el) => { el.scrollLeft = el.scrollWidth; });
      await head('Size').click();
      await page.getByRole('menuitem', { name: 'Choices' }).click();
      await dialog.getByRole('button', { name: 'Add a choice' }).click();
      await dialog.last().getByRole('textbox', { name: 'Name' }).fill('Huge');
      await dialog.last().getByRole('button', { name: 'Add', exact: true }).click();
      await page.getByRole('list', { name: 'Choices' }).getByText('Huge').waitFor();
      same(await page.getByRole('list', { name: 'Choices' }).locator('b').allInnerTexts(), ['Small', 'Large', 'Huge'], 'the choices');
    },
  },
  {
    name: 'table: a filter is put together, read, changed and taken away', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      const dialog = page.getByRole('dialog');
      await page.getByRole('columnheader', { name: 'Status', exact: true }).click();
      await page.getByRole('menuitem', { name: 'Filter' }).click();
      await dialog.getByRole('button', { name: /^Question/ }).click();
      await page.getByRole('option', { name: 'is one of' }).click();
      await dialog.getByRole('group', { name: 'Choices' }).getByText('Doing').click();
      await dialog.getByRole('button', { name: 'Filter', exact: true }).click();
      await line(page, 'Print the map').waitFor({ state: 'detached' });
      same(await page.locator('.tb-row').count(), 2, 'rows that are doing');
      await page.getByRole('button', { name: 'Status is one of Doing', exact: true }).click();
      await dialog.getByRole('group', { name: 'Choices' }).getByText('Waiting').click();
      await dialog.getByRole('button', { name: 'Save' }).click();
      await line(page, 'Write the launch page').waitFor();
      await page.getByRole('button', { name: 'Remove: Status is one of Doing, Waiting' }).click();
      await line(page, 'Print the map').waitFor();
    },
  },
  {
    name: 'table: a rule is made, read, switched off and removed', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      const dialog = page.getByRole('dialog');
      const kept = async () => ((await run(page, 'query', { ref: 'node:launch-tasks', query: { kind: 'rule' } })) as { items: Rec[] }).items;
      const choose = async (label: RegExp, name: string) => { await dialog.last().getByRole('button', { name: label }).click(); await page.getByRole('option', { name, exact: true }).click(); };
      await page.locator('.tb-views .nb-act').click();
      await page.getByRole('menuitem', { name: 'Rules' }).click();
      const list = page.getByRole('list', { name: 'Rules' });
      await list.getByText('Tell whoever is in Owner').waitFor();
      await dialog.getByRole('button', { name: 'Add a rule' }).click();
      await choose(/^Column/, 'Status');
      await choose(/^Only if it becomes/, 'Done');
      await choose(/^Whom/, 'Everybody');
      await dialog.last().getByRole('textbox', { name: 'What' }).fill('{Task} is done');
      await dialog.last().getByRole('button', { name: 'Add the rule' }).click();
      await list.getByText('When Status changes to Done').waitFor();
      await list.getByText('Tell everybody \u201c{Task} is done\u201d').waitFor();
      const made = (await kept()).find((one) => one.id !== 'due_today');
      same([made?.fields.field, made?.fields.value, made?.fields.do], ['status', 'done', [{ tell: 'everyone', text: '{Task} is done' }]], 'the rule');
      await list.getByRole('switch').last().click();
      await until(page, 'it is still on', async () => (await kept()).find((one) => one.id === made?.id)?.fields.on === false);
    },
  },
  {
    name: 'table: a CSV file is looked at first, and then comes in', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      const dialog = page.getByRole('dialog');
      await page.locator('.tb-views .nb-act').click();
      await page.getByRole('menuitem', { name: 'Import a CSV file' }).click();
      // As Excel on Windows writes it: with semicolons, and not in UTF-8.
      const file = Buffer.from('Task;Cost;Color;Weight\nK\u00e4se f\u00fcr das Fest;12,5;red;3\nRopes;80;blue;12\n', 'latin1');
      await dialog.locator('input[type=file]').setInputFiles({ name: 'winter.csv', mimeType: 'text/csv', buffer: file });
      await dialog.getByRole('button', { name: 'Look at it' }).click();
      const columns = page.getByRole('list', { name: 'Columns of the file' });
      await columns.getByText('K\u00e4se f\u00fcr das Fest, Ropes').waitFor();
      same((await rows(page)).length, 13, 'rows before anybody said yes');
      await columns.getByRole('button', { name: /^What Color becomes/ }).click();
      await page.getByRole('option', { name: 'Leave out' }).click();
      await dialog.getByRole('button', { name: 'Import 2 rows' }).click();
      await page.getByText('2 rows came in').waitFor();
      await line(page, 'K\u00e4se f\u00fcr das Fest').waitFor();
      await has(page, 'Ropes', 'cost', 80);
      await page.locator('.tb-scroll').evaluate((el) => { el.scrollLeft = el.scrollWidth; });
      await page.getByRole('columnheader', { name: 'Weight' }).waitFor();
      same(await page.getByRole('columnheader', { name: 'Color' }).count(), 0, 'the column that was left out');
      await page.getByRole('button', { name: 'Undo' }).last().click();
      await until(page, 'some of it is still there', async () => (await rows(page)).length === 13);
    },
  },
  {
    name: 'table: a view is made, renamed and removed', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      const dialog = page.getByRole('dialog');
      const act = async (name: string) => { await page.locator('.tb-views .nb-act').click(); await page.getByRole('menuitem', { name }).click(); };
      await act('New view');
      await dialog.getByRole('button', { name: /^As/ }).click();
      await page.getByRole('option', { name: /^Board/ }).click();
      await dialog.getByRole('textbox', { name: 'Name' }).fill('Harbor work');
      await dialog.getByRole('button', { name: 'Add the view' }).click();
      await page.getByRole('tab', { name: 'Harbor work', selected: true }).waitFor();
      await page.locator('.nb-lane[aria-label="Doing"] .nb-card').first().waitFor();
      // On a board there is no field at the end, so Add asks for the task.
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await dialog.getByRole('textbox').waitFor();
      await page.keyboard.type('Sweep the jetty');
      await page.keyboard.press('Enter');
      await page.keyboard.press('Escape');
      await page.locator('.nb-lane[aria-label="To do"] .nb-card', { hasText: 'Sweep the jetty' }).waitFor();
      await act('Rename');
      await dialog.getByRole('textbox', { name: 'Name' }).fill('Jetty');
      await dialog.getByRole('button', { name: 'Rename' }).click();
      await page.getByRole('tab', { name: 'Jetty' }).waitFor();
      await act('Remove view');
      await page.getByRole('tab', { name: 'Jetty' }).waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Undo' }).last().click();
      await page.getByRole('tab', { name: 'Jetty', selected: true }).waitFor();
    },
  },
  {
    name: 'table: whoever can only read sorts a view of their own', at: `${TASKS}?me=claude`, on: desktop,
    async run(page) {
      await ready(page);
      await page.getByRole('columnheader', { name: 'Due', exact: true }).click();
      await page.getByRole('menuitem', { name: 'Sort upward' }).click();
      await page.getByRole('tab', { name: 'All tasks, mine', selected: true }).waitFor();
      await until(page, 'it is not sorted', async () => (await page.locator('.tb-row .tb-cell[data-title] .tb-text').first().innerText()) === 'Print the map');
      const shared = (await run(page, 'query', { ref: 'node:launch-tasks', query: { kind: 'view' } })) as { items: Rec[] };
      const all = shared.items.find((one) => one.id === 'all');
      must(all !== undefined && all.fields.sort === undefined, 'the view of everybody was changed');
    },
  },
  {
    name: 'table: another type says first what will not fit', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      const dialog = page.getByRole('dialog');
      await page.getByRole('columnheader', { name: 'Priority', exact: true }).click();
      await page.getByRole('menuitem', { name: 'Another type' }).click();
      await dialog.getByRole('button', { name: /^Type/ }).click();
      await page.getByRole('option', { name: /^Number/ }).click();
      await dialog.getByText(/^0 values will fit\. 5 values will not, and stay as a text in their cell: Urgent, High$/).waitFor();
      await dialog.getByRole('button', { name: 'Change the type' }).click();
      await dialog.waitFor({ state: 'detached' });
      await cell(page, CRANE, 'priority').getByText('urgent').waitFor();
      await page.getByRole('button', { name: 'Undo' }).last().click();
      await cell(page, CRANE, 'priority').getByText('Urgent').waitFor();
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
      await until(page, 'the menu kept the keyboard', () => page.locator('.tb-type').evaluate((el) => el === document.activeElement));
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
      // The same for whoever just types.
      await page.getByRole('button', { name: 'Dismiss' }).last().click();
      await pick(page, CRANE, 'hours');
      await page.keyboard.type('9');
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
    name: 'table: a card is dragged to another lane, and its place is kept', at: `${TASKS}?view=board`, on: desktop,
    async run(page) {
      const card = (name: string) => page.locator('.nb-card', { hasText: name }).first();
      const lane = (name: string) => page.locator(`.nb-lane[aria-label="${name}"]`);
      await card('Order new fenders').waitFor();
      const [from, to] = [await card('Order new fenders').boundingBox(), await card(HULL).boundingBox()];
      must(from !== null && to !== null, 'the cards are not there');
      await page.mouse.move(from.x + 30, from.y + 15);
      await page.mouse.down();
      await page.mouse.move(to.x + 40, to.y + 8, { steps: 10 });
      await page.mouse.up();
      await has(page, 'Order new fenders', 'status', 'doing');
      await lane('Doing').locator('.nb-card', { hasText: 'Order new fenders' }).waitFor();
      same((await lane('Doing').locator('.nb-card b').allInnerTexts()), [CRANE, 'Order new fenders', HULL], 'the lane');
      same(await page.locator('.tb-one').count(), 0, 'rows that dragging opened');
      // The same with nothing but the keyboard, to Done, which crosses it off.
      await card('Order new fenders').focus();
      await page.keyboard.press('Space');
      await page.keyboard.press('ArrowRight');
      await page.keyboard.press('ArrowRight');
      await page.keyboard.press('Space');
      await has(page, 'Order new fenders', 'done', true);
    },
  },
  {
    name: 'table: a card is added to its lane, and opened and changed beside it', at: `${TASKS}?view=board`, on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Add to Waiting' }).click();
      const dialog = page.getByRole('dialog');
      await dialog.getByRole('textbox').waitFor();
      await page.keyboard.type('Oil the winch tomorrow @lee');
      await page.keyboard.press('Enter');
      await page.keyboard.press('Escape');
      await has(page, 'Oil the winch', 'status', 'waiting');
      await page.locator('.nb-card', { hasText: 'Oil the winch' }).click();
      const side = page.locator('.tb-one');
      await side.getByRole('textbox', { name: 'Hours' }).fill('3');
      await page.keyboard.press('Enter');
      await has(page, 'Oil the winch', 'hours', 3);
      await side.getByRole('button', { name: /^Status/ }).click();
      await page.getByRole('option', { name: 'Doing' }).click();
      await page.locator('.nb-lane[aria-label="Doing"] .nb-card', { hasText: 'Oil the winch' }).waitFor();
      await side.getByRole('textbox', { name: 'Task', exact: true }).fill('Oil both winches');
      await page.keyboard.press('Enter');
      await page.locator('.nb-card', { hasText: 'Oil both winches' }).waitFor();
    },
  },
  {
    name: 'table: a row leads to others of the same table, from the grid and from the row', at: `${TASKS}?row=t3`, on: desktop,
    async run(page) {
      const fact = page.locator('.tb-fact', { hasText: 'Waits for' });
      await fact.getByRole('button', { name: 'Add' }).click();
      await page.getByRole('dialog').getByRole('searchbox').fill('crane');
      await page.getByRole('list', { name: 'Rows' }).getByText(CRANE).click();
      await fact.getByRole('link', { name: CRANE }).waitFor();
      // In the same table only the ID is kept. The driver refuses anything else.
      await has(page, 'Write the launch page', 'waits', ['t1']);
      await fact.getByRole('button', { name: `Take out ${CRANE}` }).click();
      await has(page, 'Write the launch page', 'waits', null);
    },
  },
  {
    name: 'table: files are added to a row and taken out', at: `${TASKS}?row=t3`, on: desktop,
    async run(page) {
      const files = page.locator('.tb-files');
      await files.locator('input[type=file]').setInputFiles([{ name: 'plan.pdf', mimeType: 'application/pdf', buffer: Buffer.from('%PDF-1.4') }, { name: 'boat.png', mimeType: 'image/png', buffer: Buffer.from('png') }]);
      await files.getByRole('link', { name: 'boat.png' }).waitFor();
      same(await files.getByRole('link').allInnerTexts(), ['plan.pdf', 'boat.png'], 'the files');
      await until(page, 'they are not kept', async () => ((await rowCalled(page, 'Write the launch page'))?.files as string[] | undefined)?.length === 2);
      await files.getByRole('button', { name: 'Take out plan.pdf' }).click();
      const left = async () => ((await rowCalled(page, 'Write the launch page'))?.files as string[] | undefined)?.length;
      for (let i = 0; i < 60 && (await left()) !== 1; i++) await page.waitForTimeout(50);
      same([await left(), await files.getByRole('link').allInnerTexts()], [1, ['boat.png']], 'what is left');
    },
  },
  {
    name: 'table: a row opens from the grid, with its subtasks, and Back closes it', at: TASKS, on: desktop,
    async run(page) {
      await ready(page);
      await pick(page, CRANE, 'title');
      await page.keyboard.press('Space');
      const checks = page.getByRole('group', { name: 'Subtasks' });
      await checks.getByText('Tell the fishing boats').click();
      await has(page, 'Tell the fishing boats', 'done', true);
      await page.getByRole('textbox', { name: 'Add a subtask' }).fill('Bring the papers');
      await page.keyboard.press('Enter');
      await has(page, 'Bring the papers', 'parent', 't1');
      await checks.getByText('Bring the papers').waitFor();
      await page.goBack();
      await page.locator('.tb-one').waitFor({ state: 'detached' });
      await ready(page);
    },
  },
  {
    name: 'table: in the calendar a row is dragged to another day, and added on one', at: `${TASKS}?view=month`, on: desktop,
    async run(page) {
      const day = (date: string) => page.locator(`.tb-day[data-day="${date}"]`);
      const chip = (date: string, name: string) => day(date).locator('.tb-chip', { hasText: name });
      await chip('2026-12-28', HULL).waitFor();
      await chip('2026-12-31', HULL).waitFor();
      const [from, to] = [await chip('2026-12-25', CRANE).boundingBox(), await day('2026-12-23').boundingBox()];
      must(from !== null && to !== null, 'the days are not there');
      await page.mouse.move(from.x + 20, from.y + 8);
      await page.mouse.down();
      await page.mouse.move(to.x + 30, to.y + 40, { steps: 8 });
      await page.mouse.up();
      await has(page, CRANE, 'due', '2026-12-23');
      await chip('2026-12-23', CRANE).waitFor();
      same(await page.locator('.tb-one').count(), 0, 'rows that dragging opened');
      // The one that lasts four days, with the keyboard, keeps all four.
      await chip('2026-12-28', HULL).focus();
      await page.keyboard.press('Shift+ArrowRight');
      await has(page, HULL, 'due__end', '2027-01-01');
      await has(page, HULL, 'due', '2026-12-29');
      await day('2026-12-30').hover();
      await day('2026-12-30').getByRole('button', { name: /^Add on/ }).click();
      await page.getByRole('dialog').getByRole('textbox').waitFor();
      await page.keyboard.type('Check the ropes @lee');
      await page.keyboard.press('Enter');
      await has(page, 'Check the ropes', 'due', '2026-12-30');
      await page.keyboard.press('Escape');
      await page.getByRole('button', { name: 'The next month' }).click();
      await page.getByRole('heading', { name: 'Jan 2027' }).waitFor();
    },
  },
  {
    name: 'table: on the timeline a bar is moved and its end is pulled', at: `${TASKS}?view=time`, on: desktop,
    async run(page) {
      const bar = page.getByRole('button', { name: `${HULL}, 28 Dec to 31 Dec` });
      const at = await bar.boundingBox();
      must(at !== null, 'there is no bar');
      await page.mouse.move(at.x + at.width / 2, at.y + 10);
      await page.mouse.down();
      await page.mouse.move(at.x + at.width / 2 + 68, at.y + 10, { steps: 6 });
      await page.mouse.up();
      await has(page, HULL, 'due', '2026-12-30');
      await has(page, HULL, 'due__end', '2027-01-02');
      const next = await page.getByRole('button', { name: `${HULL}, 30 Dec to 2 Jan 2027` }).boundingBox();
      must(next !== null, 'the bar did not move');
      await page.mouse.move(next.x + next.width - 4, next.y + 10);
      await page.mouse.down();
      await page.mouse.move(next.x + next.width - 4 + 34, next.y + 10, { steps: 6 });
      await page.mouse.up();
      await has(page, HULL, 'due__end', '2027-01-03');
      await has(page, HULL, 'due', '2026-12-30');
    },
  },
  {
    name: 'table: a form is filled in, says thank you, and asks for something else', at: `${TASKS}?view=ask`, on: phone,
    async run(page) {
      await page.getByRole('button', { name: 'Send' }).tap();
      await page.getByText('This needs an answer').waitFor();
      await page.getByRole('textbox', { name: 'What is it?' }).fill('Two more life jackets');
      await page.getByRole('button', { name: 'Send' }).tap();
      await page.getByText('Thank you. We will have a look.').waitFor();
      must((await rowCalled(page, 'Two more life jackets')) !== undefined, 'it is not in the table');
      await page.getByRole('button', { name: 'Fill in another' }).tap();
      await page.getByRole('button', { name: 'What it asks' }).tap();
      await page.getByRole('list', { name: 'Questions' }).getByRole('listitem').filter({ hasText: 'Owner' }).getByRole('switch').tap();
      await page.keyboard.press('Escape');
      await page.getByText('Owner', { exact: true }).first().waitFor();
    },
  },
  {
    name: 'tables: what is mine to do is ticked off, opened, and comes back', at: '/apps/tables', on: desktop,
    async run(page) {
      const mine = (name: string) => page.locator('.tb-mine .tb-line-of', { hasText: name });
      await mine('Call Noor about the six people').first().waitFor();
      // Only what is mine and not done, wherever it is.
      same(await mine('Print the map').count(), 0, 'what is done');
      same(await mine(CRANE).count(), 0, 'what is for Dana');
      await page.getByRole('checkbox', { name: 'Done: Call Noor about the six people' }).click();
      await has(page, 'Call Noor about the six people', 'done', true);
      await mine('Call Noor about the six people').first().waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Undo' }).click();
      await has(page, 'Call Noor about the six people', 'status', 'to_do');
      await mine('Call Noor about the six people').first().waitFor();
      await mine('Invite the harbor office').locator('[data-row]').click();
      await page.locator('.tb-one').waitFor();
      same(await page.getByRole('textbox', { name: 'Task', exact: true }).inputValue(), 'Invite the harbor office', 'the row');
      await page.goBack();
      await page.getByRole('list', { name: 'Tables' }).getByText('launch tasks').click();
      await ready(page);
    },
  },
  {
    name: 'tables: as an app of its own a table opens in it, and Back leads to all of them', at: '/?only=tables', on: phone,
    async run(page) {
      await page.getByRole('list', { name: 'Tables' }).getByText('launch tasks').tap();
      await page.locator('.tb-row').first().waitFor();
      await page.getByRole('tab', { name: 'List', exact: true }).tap();
      await page.locator('.tb-line-of', { hasText: 'Order new fenders' }).locator('[data-row]').tap();
      await page.locator('.tb-one').waitFor();
      await page.getByRole('dialog').getByRole('button', { name: 'Close' }).tap();
      await page.getByRole('link', { name: 'Back to Tables' }).tap();
      await page.getByRole('list', { name: 'Tables' }).waitFor();
      await page.locator('.tb-mine .tb-line-of', { hasText: 'Invite the harbor office' }).locator('[data-row]').tap();
      await page.locator('.tb-one').waitFor();
    },
  },
  {
    name: 'tables: a task from anywhere, into the list that is chosen', at: '/apps/tables?new', on: desktop,
    async run(page) {
      const field = page.getByRole('dialog').getByRole('textbox', { name: 'What is to do?' });
      await field.waitFor();
      await until(page, 'the field has no keyboard', () => field.evaluate((el) => el === document.activeElement));
      await page.keyboard.type('Buy lamp oil tomorrow @sam');
      await page.keyboard.press('Enter');
      await has(page, 'Buy lamp oil', 'due', '2026-12-25');
      await page.keyboard.press('Escape');
      await page.locator('.tb-mine .tb-line-of', { hasText: 'Buy lamp oil' }).waitFor();
      same(new URL(page.url()).search, '', 'the address');
    },
  },
  {
    name: 'tables: a new one starts from a template, in the app and in a folder', at: '/apps/tables', on: phone,
    async run(page) {
      const dialog = page.getByRole('dialog');
      await page.getByRole('button', { name: 'New', exact: true }).tap();
      await page.getByRole('menuitem', { name: 'New table' }).tap();
      await dialog.getByRole('radio', { name: /^Contacts/ }).tap();
      await dialog.getByRole('textbox', { name: 'Name' }).fill('people we know');
      await dialog.getByRole('button', { name: 'Make the table' }).tap();
      await page.getByText('people we know is in').waitFor();
      const made = (await run(page, 'find', { kind: 'table' })) as { items: { name: string; ref: string }[] };
      must(made.items.some((one) => one.name === 'people we know'), 'there is no such table');
    },
  },
  {
    name: 'table: the list is walked, ticked off and added to with the keyboard', at: `${TASKS}?view=list`, on: desktop,
    async run(page) {
      const one = (name: string) => page.locator('.tb-line-of', { hasText: name });
      await one('Call Noor about the six people').waitFor();
      await one('Call Noor about the six people').locator('[data-row]').focus();
      // Both within one frame, as fast hands do it.
      const [, , below] = await Promise.all([page.keyboard.press('ArrowDown'), page.keyboard.press('Space'), page.evaluate(() => new Promise((done) => setTimeout(() => done(document.activeElement?.textContent), 100)))]);
      same(below, 'Order new fenders', 'the line below');
      await has(page, 'Order new fenders', 'status', 'done');
      await page.locator('.tb-line-of[data-done]', { hasText: 'Order new fenders' }).waitFor();
      await add(page, 1).fill('Oil the winch');
      await page.keyboard.press('Enter');
      await has(page, 'Oil the winch', 'status', 'doing');
      await one(CRANE).locator('[data-row]').focus();
      await page.keyboard.press('ArrowRight');
      await one('Tell the fishing boats').waitFor();
      await page.keyboard.press('Enter');
      await page.locator('.tb-one').waitFor();
      same(await page.getByRole('textbox', { name: 'Task', exact: true }).inputValue(), CRANE, 'the row that opened');
    },
  },
  {
    name: 'table: on a phone a task is ticked off and opened with a finger', at: `${TASKS}?view=list`, on: phone,
    async run(page) {
      const one = page.locator('.tb-line-of', { hasText: 'Order new fenders' });
      await one.getByRole('checkbox').tap();
      await has(page, 'Order new fenders', 'done', true);
      await page.locator('.tb-line-of', { hasText: 'Invite the harbor office' }).locator('[data-row]').tap();
      await page.locator('.tb-one').waitFor();
      same(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true, 'fits');
    },
  },
  {
    name: 'table: a link leads to one row by itself', at: `${TASKS}?on=row/t3`, on: phone,
    async run(page) {
      await page.locator('.tb-one').waitFor();
      same(await page.getByRole('textbox', { name: 'Task', exact: true }).inputValue(), 'Write the launch page', 'the row');
      await page.getByRole('button', { name: /^Priority/ }).first().tap();
      await page.getByRole('option', { name: 'Low' }).tap();
      await has(page, 'Write the launch page', 'priority', 'low');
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
