// Uses the page of an automation the way a person would. A part of `pnpm check
// automation`.

import { type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const LETTERS = '/at/projects/boathouse/letters%20to%20tasks';
const EMPTY = '/at/projects/boathouse/new%20automation';
type Wire = { run: (op: string, input: unknown) => Promise<unknown>; other: (who: string, op: string, input: unknown) => Promise<unknown> };
type Rec = { id: string; fields: Record<string, unknown> };
/** What the made-up server really has. */
const records = async (page: Page, kind: string, of = 'letters-to-tasks'): Promise<Rec[]> => ((await page.evaluate(([ref, what]) => (window as unknown as { wire: Wire }).wire.run('query', { ref, query: { kind: what, limit: 100 } }), [`node:${of}`, kind] as const)) as { items: Rec[] }).items;
const start = async (page: Page, of?: string) => (await records(page, 'start', of))[0]?.fields ?? {};
const steps = (page: Page) => page.getByRole('list', { name: 'Steps' }).first();
const isOn = (page: Page) => page.getByRole('switch', { name: /^On (It|Whoever)/ }).isChecked();
const ready = (page: Page) => page.getByText('Write down a task').first().waitFor();
const menuOf = async (page: Page, step: string, entry: string) => {
  await steps(page).getByRole('button', { name: `More for ${step}` }).click();
  await page.getByRole('menuitem', { name: entry }).click();
};

export const AUTOMATION: Check[] = [
  {
    name: 'automation: it reads as a sentence, and says who it acts for', at: LETTERS, on: desktop,
    async run(page) {
      await ready(page);
      await page.getByText('a message arrives in mail, if subject has crane or subject has harbor').waitFor();
      await page.getByText('It acts for Sam').waitFor();
      must(await isOn(page), 'it is not on');
      // A run shows what each step did, and what went wrong in words.
      await page.getByText('Whoever it acts for cannot do that there').first().waitFor();
    },
  },
  {
    name: 'automation: a new title for a step keeps it on', at: LETTERS, on: desktop,
    async run(page) {
      await ready(page);
      await menuOf(page, 'Write down a task', 'Change');
      await page.getByRole('textbox', { name: 'What to call this step' }).fill('Make a task of it');
      await page.getByRole('button', { name: 'Save' }).click();
      await page.getByText('Make a task of it').first().waitFor();
      same((await records(page, 'step')).find((one) => one.id === 'task')?.fields.input, { title: '{start.subject}', text: 'From {start.name}: {start|link}' }, 'what the step does');
      must(await isOn(page), 'a new title turned it off');
    },
  },
  {
    name: 'automation: somebody else changes it, and it stops until it is turned on', at: LETTERS, on: desktop,
    async run(page) {
      await ready(page);
      await page.evaluate(() => (window as unknown as { wire: Wire }).wire.other('dana', 'call', { ref: 'node:letters-to-tasks', action: 'save', on: null, input: { start: { when: 'hand' }, steps: [] } }));
      await page.getByText('It was changed, and does nothing until somebody turns it on again.').waitFor();
      must(!(await isOn(page)), 'it is still on');
      await page.getByRole('button', { name: 'Turn on' }).click();
      await page.getByText('It is on, and acts for you').waitFor();
      // The switch follows what the server says, a moment after the message.
      await page.getByRole('switch', { name: /^On (It|Whoever)/, checked: true }).waitFor();
    },
  },
  {
    name: 'automation: an action becomes a form, and a value goes in from a list', at: LETTERS, on: desktop,
    async run(page) {
      await ready(page);
      await page.getByRole('button', { name: 'Add a step' }).click();
      await page.getByRole('menuitem', { name: 'Do something somewhere' }).click();
      await page.getByRole('button', { name: 'Choose where' }).click();
      const picker = page.getByRole('dialog', { name: 'Where?' });
      for (const name of ['projects', 'boathouse', 'launch tasks']) await picker.getByRole('button', { name, exact: true }).click();
      await picker.getByRole('button', { name: 'Here' }).click();
      const dialog = page.getByRole('dialog', { name: 'Do something' });
      await dialog.getByRole('button', { name: 'What to do' }).click();
      await page.getByRole('option', { name: 'Add', exact: true }).click();
      const title = dialog.getByRole('textbox', { name: 'Title' });
      await title.fill('Answer: ');
      await dialog.locator('[data-field="title"]').getByRole('button', { name: 'Put in' }).click();
      await page.getByRole('menuitem', { name: 'Subject', exact: true }).click();
      await page.waitForFunction(() => document.activeElement instanceof HTMLInputElement && document.activeElement.value === 'Answer: {start.subject}');
      await dialog.getByRole('button', { name: 'Add', exact: true }).click();
      await page.getByText('The step is added').waitFor();
      const added = (await records(page, 'step')).find((one) => one.id === 's1');
      same([added?.fields.at, added?.fields.action, added?.fields.input], ['node:launch-tasks', 'add', { title: 'Answer: {start.subject}' }], 'the step');
      must(await isOn(page), 'Sam turned it on, and still stands behind it');
    },
  },
  {
    name: 'automation: a step stays behind what it needs', at: LETTERS, on: desktop,
    async run(page) {
      await ready(page);
      await menuOf(page, 'Write down a task', 'Remove');
      await page.getByText('needs something that a step before it makes').waitFor();
      same((await records(page, 'step')).length, 4, 'steps');
    },
  },
  {
    name: 'automation: an empty one gets a start and a condition', at: EMPTY, on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Say what starts it' }).click();
      await page.getByRole('button', { name: 'Choose where' }).click();
      const picker = page.getByRole('dialog', { name: 'Where does it happen?' });
      for (const name of ['projects', 'boathouse', 'launch tasks']) await picker.getByRole('button', { name, exact: true }).click();
      await picker.getByRole('button', { name: 'Here' }).click();
      await page.getByRole('button', { name: 'What happens' }).click();
      await page.getByRole('option', { name: 'A row arrives' }).click();
      await page.getByRole('button', { name: 'Save' }).click();
      await page.getByText('a row arrives in launch tasks').waitFor();
      same((await start(page, 'empty-automation')).record, 'row', 'what starts it');
      await page.getByRole('button', { name: 'Only if' }).click();
      await page.getByRole('button', { name: 'Add a condition' }).click();
      const one = page.getByRole('dialog', { name: 'Only if', exact: true });
      await one.getByRole('button', { name: 'What to look at' }).click();
      await page.getByRole('option', { name: 'Title' }).click();
      await one.getByRole('button', { name: 'How' }).click();
      await page.getByRole('option', { name: 'has', exact: true }).click();
      await one.getByRole('textbox', { name: 'What it should be' }).fill('crane');
      await one.getByRole('button', { name: 'Add' }).click();
      await page.getByRole('button', { name: 'Save' }).click();
      await page.getByText('if title has crane').waitFor();
      same((await start(page, 'empty-automation')).only, [{ what: '{start.title}', is: 'has', value: 'crane' }], 'the condition');
    },
  },
  {
    name: 'automation: trying it says what would happen, on a phone', at: LETTERS, on: phone,
    async run(page) {
      await ready(page);
      await page.getByRole('button', { name: 'Try it' }).tap();
      await page.getByText('Two books are due').tap();
      await page.getByText('This is what would happen. Nothing was done.').waitFor();
      same((await records(page, 'run')).length, 3, 'runs');
    },
  },
];
