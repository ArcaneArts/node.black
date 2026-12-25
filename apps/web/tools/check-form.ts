// Puts a form together and fills it in, the way a person would. A part of
// `pnpm check form`.

import { type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const DAY = '/at/projects/boathouse/harbor%20day';
type Rec = { id: string; fields: Record<string, unknown> };
const records = async (page: Page, kind: string): Promise<Rec[]> => ((await page.evaluate((of) => (window as unknown as { wire: { run: (op: string, input: unknown) => Promise<unknown> } }).wire.run('query', { ref: 'node:harbor-day', query: { kind: of, limit: 500 } }), kind)) as { items: Rec[] }).items;
const dialog = (page: Page) => page.getByRole('dialog');
const questions = (page: Page) => page.getByRole('list', { name: 'Questions' });
const field = (page: Page, name: string) => page.getByRole('textbox', { name });
const row = (page: Page, name: string) => page.locator(`[role=row]:has(b:text-is("${name}"))`);
const until = async (what: string, test: () => Promise<boolean>) => {
  for (let i = 0; i < 80; i++) { if (await test()) return; await new Promise((done) => setTimeout(done, 50)); }
  must(false, what);
};

export const FORM: Check[] = [
  {
    name: 'form: a question with a condition is added, ordered and removed', at: `${DAY}?show=questions`, on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Add question' }).click();
      await page.getByRole('menuitem', { name: 'One of a list' }).click();
      await dialog(page).getByRole('button', { name: 'Add', exact: true }).click();
      await dialog(page).getByText('Question is needed').waitFor();
      await dialog(page).getByRole('textbox', { name: 'Question' }).fill('Which soup?');
      await dialog(page).getByRole('textbox', { name: 'Choices' }).fill('Pea\nFish');
      await dialog(page).getByRole('button', { name: 'Only ask it depending on' }).click();
      await page.getByRole('option', { name: 'What do you eat?' }).click();
      await dialog(page).getByRole('radiogroup', { name: 'What', exact: true }).getByText('Soup', { exact: true }).click();
      await dialog(page).getByRole('button', { name: 'Add', exact: true }).click();
      await dialog(page).waitFor({ state: 'detached' });
      await questions(page).getByText(/Only asked if “What do you eat\?” has Soup/).waitFor();
      const added = (await records(page, 'question')).find((one) => one.fields.label === 'Which soup?');
      same(added?.fields.show, { question: 'food', is: 'has', value: 'soup' }, 'the condition');
      // Up by one with the keys, and there it stays.
      await questions(page).getByRole('button', { name: 'Move Which soup?' }).focus();
      await page.keyboard.press('ArrowUp');
      await until('the server never heard of the new order', async () => {
        const all = (await records(page, 'question')).toSorted((a, b) => (String(a.fields.pos) < String(b.fields.pos) ? -1 : 1));
        return all.at(-2)?.fields.label === 'Which soup?';
      });
      await questions(page).locator('b', { hasText: 'Which soup?' }).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Remove' }).click();
      await questions(page).locator('b', { hasText: 'Which soup?' }).waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Undo' }).click();
      await questions(page).locator('b', { hasText: 'Which soup?' }).waitFor();
    },
  },
  ...[desktop, phone].map((on): Check => ({
    name: `form: it is filled in, changed, and what is not asked is not sent${on === phone ? ', on a phone' : ''}`, at: `${DAY}?show=fill`, on,
    async run(page) {
      const press = (name: string) => page.getByRole('button', { name, exact: true }).click();
      await press('Send');
      await page.getByText('Your name is needed').waitFor();
      await field(page, 'Your name').fill('Sam');
      same(await page.getByText('How many are you?').count(), 0, 'questions that depend on a yes');
      await page.getByText('Yes', { exact: true }).click();
      await field(page, 'How many are you?').fill('3');
      await page.getByText('Soup', { exact: true }).click();
      // Now they do not come after all.
      await page.getByText('No', { exact: true }).click();
      same(await page.getByText('How many are you?').count(), 0, 'questions after a no');
      await press('Send');
      await page.getByText('See you at the harbor.').waitFor();
      const mine = async () => (await records(page, 'answer')).filter((one) => one.fields.by === 'sam');
      same((await mine()).map((one) => one.fields.values), [{ name: 'Sam', coming: false }], 'what was sent');
      await press('Change it');
      same(await field(page, 'Your name').inputValue(), 'Sam', 'what stands there again');
      await field(page, 'Your name').fill('Sam and Lee');
      await press('Send the change');
      await page.getByText('See you at the harbor.').waitFor();
      same((await mine()).map((one) => (one.fields.values as { name: string }).name), ['Sam and Lee'], 'answers after changing it');
    },
  })),
  {
    name: 'form: an answer opens like a page, its file opens, and deleting it can be undone', at: DAY, on: desktop,
    async run(page) {
      await row(page, 'Rosa Blum').dblclick();
      await page.getByRole('heading', { name: 'Rosa Blum', level: 1 }).waitFor();
      await page.getByText('We bring a cake.').waitFor();
      await page.getByRole('link', { name: 'pier 2025.svg' }).first().click();
      await page.getByRole('heading', { name: 'pier 2025.svg', level: 1 }).waitFor();
      await page.goBack();
      await page.getByRole('heading', { name: 'Rosa Blum', level: 1 }).waitFor();
      await page.goBack();
      await row(page, 'Tom').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Delete' }).click();
      await row(page, 'Tom').waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Undo' }).click();
      await row(page, 'Tom').waitFor();
    },
  },
  {
    name: 'form: whoever only reads it sees the answers, and changes nothing', at: `${DAY}?me=lee`, on: desktop,
    async run(page) {
      await row(page, 'Rosa Blum').click({ button: 'right' });
      must(await page.getByRole('menuitem', { name: /^Delete/ }).isDisabled(), 'Delete can be pressed');
      await page.keyboard.press('Escape');
      same(await page.getByRole('tab', { name: 'Questions' }).count(), 0, 'the tab with the questions');
    },
  },
];
