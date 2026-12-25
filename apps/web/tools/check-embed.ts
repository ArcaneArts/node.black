// Things shown in the middle of a note, the way a person would use them. A part of
// `pnpm check embed`.

import { type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

type Wire = { run: (op: string, input: unknown) => Promise<unknown>; other: (who: string, op: string, input: unknown) => Promise<unknown> };
const run = (page: Page, op: string, input: unknown) => page.evaluate(([what, sent]) => (window as unknown as { wire: Wire }).wire.run(what as string, sent), [op, input] as const);
const other = (page: Page, who: string, op: string, input: unknown) => page.evaluate(([user, what, sent]) => (window as unknown as { wire: Wire }).wire.other(user as string, what as string, sent), [who, op, input] as const);

/** The page of the winter note, with these paragraphs in it. */
async function note(page: Page, ...parts: string[]) {
  await run(page, 'write', { ref: 'node:winter', text: `# Winter\n\n${parts.join('\n\n')}\n\nThe end.\n` });
  // The end of a long one is not drawn yet.
  await page.locator('.cm-line', { hasText: /^Winter$/ }).waitFor();
}
const shown = (page: Page, name: RegExp | string) => page.getByRole('region', { name });
const closed = (page: Page) => page.locator('.nb-embed[data-why=closed]');

export const EMBED: Check[] = [
  {
    name: 'embed: a folder, a heading of another note and a picture are there, and lead to themselves', at: '/node/winter', on: desktop,
    async run(page) {
      await note(page, '![Photos](node:summer)', '![Brief](node:brief#heading/Who%20it%20is%20for)', '![Harbor](node:hero)');
      await shown(page, 'summer 2026, 5 things').getByRole('link', { name: /^fog/ }).waitFor();
      await shown(page, 'launch brief, Who it is for').getByText('about 140 of them').waitFor();
      same(await shown(page, /^launch brief/).getByRole('heading').count(), 0, 'headings that are not under this one');
      await page.locator('.nb-embed-picture').waitFor();
      // It changes when the thing changes.
      await other(page, 'lee', 'create', { in: 'node:summer', name: 'one more.md', kind: 'note', text: 'New' });
      await shown(page, 'summer 2026, 6 things').waitFor();
      await shown(page, /^summer/).getByRole('link', { name: 'summer 2026' }).click();
      await page.getByRole('heading', { name: 'summer 2026', level: 1 }).waitFor();
    },
  },
  {
    name: 'embed: a film and a sound that do not play here say so', at: '/node/winter', on: desktop,
    async run(page) {
      const make = async (name: string) => (await run(page, 'create', { in: 'node:api', name, text: 'no film at all' }) as { entry: { ref: string } }).entry.ref;
      const [film, sound] = [await make('harbor.avi'), await make('bells.m4a')];
      await note(page, `![Film](${film})`, `![Sound](${sound})`);
      await shown(page, 'harbor.avi').getByText('This browser does not play AVI.').waitFor();
      await shown(page, 'bells.m4a').getByText('This browser does not play this sound.').waitFor();
    },
  },
  {
    name: 'embed: whoever has no access is not told what it is, and removed looks the same', at: '/node/winter', on: desktop,
    async run(page) {
      await note(page, '![The secret lease](node:legal)', '![A gone thing](node:nobody)', '![Typed wrong](node:)');
      await page.waitForFunction(() => document.querySelectorAll('.nb-embed[data-why=closed]').length === 3);
      const words = await closed(page).allInnerTexts();
      same(new Set(words).size, 1, 'ways to say it');
      must(!/lease|secret|gone thing|typed/i.test(await page.locator('.nb-canvas').first().innerText()), 'it says what it is');
      must(!/lease|secret|legal/i.test(await page.locator('.nb-canvas').first().innerHTML()), 'it is hidden somewhere in the page');
    },
  },
  {
    name: 'embed: access that ends takes it off the page', at: '/node/winter', on: desktop,
    async run(page) {
      await note(page, '![Boats](node:readme)');
      await shown(page, /^README/).waitFor();
      await other(page, 'dana', 'trash', { ref: 'node:readme' });
      await closed(page).waitFor();
      same(await shown(page, /^README/).count(), 0, 'what is left of it');
    },
  },
  {
    name: 'embed: a note inside itself, and two inside each other, come to an end', at: '/node/winter', on: desktop,
    async run(page) {
      await run(page, 'write', { ref: 'node:ropes', text: '# Ropes\n\n![Winter](node:winter)\n\n![Ropes](node:ropes)\n\n![Photos](node:summer)\n' });
      await note(page, '![Winter](node:winter)', '![Ropes](node:ropes)');
      const inside = shown(page, /^Ropes and what/).first();
      await inside.getByText('fog.jpg').waitFor();
      // Itself is a card, with a name and nothing below it.
      same(await inside.locator('.nb-embed').count(), 3, 'what is in the second note');
      same(await page.locator('.nb-embed').count(), 5, 'all of them');
      same(await page.locator('.nb-embed .nb-embed .nb-embed').count(), 0, 'and deeper');
    },
  },
  {
    name: 'embed: fifty in one page, and only those near the screen are asked for', at: '/node/winter', on: desktop,
    async run(page) {
      await note(page, ...Array.from({ length: 50 }, (_, i) => `Part ${i + 1}\n\n![Photos](node:summer${i % 2 ? '#x/1' : ''})`));
      await shown(page, /^summer/).first().waitFor();
      await page.waitForTimeout(400);
      const drawn = await page.locator('.nb-embed').count();
      must(drawn > 1 && drawn < 20, `${drawn} are drawn`);
      return `${drawn} of 50 drawn`;
    },
  },
  {
    name: 'embed: in a line it is a card, and nothing sticks out on a phone', at: '/node/winter', on: phone,
    async run(page) {
      await note(page, 'Look into ![Photos](node:summer) before spring.', '![README](node:readme)', '![Brief](node:brief)', '![Folder](node:boathouse)');
      await page.locator('.nb-embed[data-inline]', { hasText: 'summer 2026' }).waitFor();
      await shown(page, /^README/).waitFor();
      same(await page.evaluate(() => [...document.querySelectorAll('.nb-embed')].filter((one) => one.getBoundingClientRect().right > innerWidth).length), 0, 'embeds that stick out');
      same(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0, 'what sticks out');
    },
  },
];
