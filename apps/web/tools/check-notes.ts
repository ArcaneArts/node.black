// Uses the Notes app the way a person would. A part of `pnpm check notes`.

import { type Check, desktop, must, phone, same, scrollFrames } from '@node-black/ui/testing';
import { readFile } from 'node:fs/promises';
import type { Page } from 'playwright';

type Wire = { run: (op: string, input: unknown) => Promise<never>; other: (who: string, op: string, input: unknown) => Promise<unknown>; plug: (on: boolean) => void };
const run = <T>(page: Page, op: string, input: unknown) => page.evaluate(([what, sent]) => (window as unknown as { wire: Wire }).wire.run(what, sent), [op, input] as const) as Promise<T>;
const plug = (page: Page, on: boolean) => page.evaluate((to) => (window as unknown as { wire: Wire }).wire.plug(to), on);
const until = async (page: Page, what: string, test: () => Promise<boolean>) => {
  for (let i = 0; i < 100; i++) { if (await test()) return; await page.waitForTimeout(100); }
  must(false, what);
};
const row = (page: Page, name: string) => page.locator(`[role=row]:has(b:text-is("${name}"))`);
const title = (page: Page, name: string) => page.locator('.nb-bar').getByRole('heading', { name, exact: true }).waitFor();
const text = (page: Page) => page.locator('.nb-canvas .cm-content').first();
const here = (page: Page) => new URL(page.url()).pathname.split('/').at(-1) ?? '';
const says = async (page: Page, ref: string) => (await run<{ text: string }>(page, 'read', { ref })).text;
const named = async (page: Page, ref: string) => (await run<{ name: string }>(page, 'get', { ref })).name;
const byName = async (page: Page, name: string) => (await run<{ items: { ref: string; name: string }[] }>(page, 'find', { kind: 'note', limit: 1000 })).items.find((one) => one.name === name)?.ref;

export const NOTES: Check[] = [
  {
    name: 'notes: the latest is open, another opens with one press, and Back returns on a phone', at: '/apps/notes', on: desktop,
    async run(page) {
      await title(page, 'launch brief');
      await row(page, 'Winter storage').click();
      await title(page, 'Winter storage');
      same(here(page), 'winter', 'what is open');
      same(await row(page, 'Thursday 24 December').count(), 0, 'pages of the journal among the notes');
      await page.getByRole('tab', { name: 'Journal' }).click();
      await row(page, 'Thursday 24 December').click();
      await text(page).getByText('Ice on the jetty').waitFor();
      await title(page, 'Thursday 24 December');
      same(await page.locator('[role=row] b').allInnerTexts().then((all) => all.slice(0, 3)), ['Thursday 24 December', 'Wednesday 23 December', 'Monday 30 November'], 'the journal');
    },
  },
  {
    name: 'notes: on a phone it is the list or the page', at: '/apps/notes', on: phone,
    async run(page) {
      await row(page, 'Winter storage').tap();
      await title(page, 'Winter storage');
      await page.goBack();
      await row(page, 'Ropes and what they cost').waitFor();
      await row(page, 'Ropes and what they cost').tap();
      await page.locator('.nb-bar').getByRole('link', { name: 'Notes' }).first().tap();
      await row(page, 'Winter storage').waitFor();
    },
  },
  {
    name: 'notes: a new one is called what its title says', at: '/apps/notes', on: desktop,
    async run(page) {
      await title(page, 'launch brief');
      await page.keyboard.press('n');
      await page.waitForURL(/\?new$/);
      await page.locator('.cm-content:focus').waitFor();
      const ref = `node:${here(page)}`;
      // Whatever can be done to the text is there from the start.
      await page.getByRole('toolbar', { name: 'Formatting' }).waitFor();
      await page.keyboard.type('Lamps: which, where?');
      await page.keyboard.press('Enter');
      await page.keyboard.type('Two on the jetty.');
      await until(page, 'it was not saved', async () => (await says(page, ref)) === '# Lamps: which, where?\n\nTwo on the jetty.');
      await until(page, 'the file has another name', async () => (await named(page, ref)) === 'Lamps which, where.md');
      await row(page, 'Lamps which, where').waitFor();
      // The words behind the title have nothing to do with the name.
      await page.keyboard.type(' And one at the door.');
      await until(page, 'it was not saved again', async () => (await says(page, ref)).endsWith('at the door.'));
      same(await named(page, ref), 'Lamps which, where.md', 'its name');
      // Somebody gives it a name of its own, and it keeps that.
      await run(page, 'move', { ref, name: 'light.md' });
      await title(page, 'light');
      await page.locator('.cm-line', { hasText: 'Lamps: which' }).click();
      await page.keyboard.press('End');
      await page.keyboard.type(' Really');
      await until(page, 'the title was not saved', async () => (await says(page, ref)).startsWith('# Lamps: which, where? Really'));
      await page.waitForTimeout(1800);
      same(await named(page, ref), 'light.md', 'its own name');
    },
  },
  {
    name: 'notes: in the tree the address follows the title, and only the one who writes it renames', at: '/at/projects/api/launch brief.md', on: desktop,
    async run(page) {
      const said = await says(page, 'node:brief');
      await page.evaluate((to) => (window as unknown as { wire: Wire }).wire.other('dana', 'write', { ref: 'node:brief', text: to }), said.replace('one season', 'two seasons').replace('# Launch brief', '# Launch  brief'));
      await text(page).getByText('two seasons').waitFor();
      await page.locator('.cm-line').first().click();
      await page.keyboard.press('End');
      await page.keyboard.type(' two');
      await page.waitForURL(/Launch%20brief%20two\.md$/);
      await page.waitForTimeout(500);
      must(page.url().endsWith('two.md'), 'the address went back');
      await page.evaluate((to) => (window as unknown as { wire: Wire }).wire.other('dana', 'write', { ref: 'node:brief', text: to }), '# Something else\n\nDana was here.\n');
      await text(page).getByText('Dana was here.').waitFor();
      await page.getByText('Dana was here.').click();
      await page.keyboard.press('End');
      await page.keyboard.type(' So was Sam.');
      await until(page, 'it was not saved', async () => (await says(page, 'node:brief')).includes('So was Sam.'));
      await page.waitForTimeout(1700);
      same(await named(page, 'node:brief'), 'Launch brief two.md', 'its name');
    },
  },
  {
    name: 'notes: a thought goes on today\'s page, and can be taken back', at: '/apps/notes', on: phone,
    async run(page) {
      await page.getByRole('button', { name: 'Write something down' }).tap();
      await page.getByRole('dialog').getByRole('textbox').fill('The lamp is out');
      await page.keyboard.press('Enter');
      await until(page, 'it is not there', async () => (await says(page, 'node:day')).includes('- The lamp is out') || /- \d\d:\d\d The lamp is out\n$/.test(await says(page, 'node:day')));
      must((await says(page, 'node:day')).includes('by on Friday\n- '), 'it is not in the list');
      await page.getByRole('button', { name: 'Undo' }).tap();
      await until(page, 'it is still there', async () => !(await says(page, 'node:day')).includes('The lamp is out'));
    },
  },
  {
    name: 'notes: the keys work from the list, and a thought is typed right away', at: '/apps/notes', on: desktop,
    async run(page) {
      // Whoever pressed a note is in the list, where letters also look for a name.
      await page.locator('.nb-browse-row').first().click();
      await page.locator('.nb-browse:focus').waitFor();
      await page.keyboard.press('Shift+N');
      await page.getByRole('dialog').locator('[contenteditable=true]:focus, textarea:focus').waitFor();
      await page.keyboard.type('The rope is wet');
      await page.keyboard.press('Enter');
      await until(page, 'it is not there', async () => (await says(page, 'node:day')).includes('The rope is wet'));
      await page.locator('.nb-browse-row').first().click();
      await page.locator('.nb-browse:focus').waitFor();
      await page.keyboard.press('t');
      await page.getByRole('tab', { name: 'Journal', selected: true }).waitFor();
    },
  },
  {
    name: 'notes: a link by typing a name, to a note that is made for it, and back from there', at: '/apps/notes/signs', on: desktop,
    async run(page) {
      const line = page.locator('.cm-line', { hasText: 'Too stern?' });
      await line.click();
      await page.keyboard.press('End');
      await page.keyboard.type(' Like in [[wint');
      await page.locator('.ed-offers li', { hasText: 'Winter storage' }).first().waitFor();
      await page.keyboard.press('Enter');
      await page.keyboard.type('or in [[Rules for guests');
      await page.locator('.ed-offers li', { hasText: 'New note' }).click();
      await until(page, 'the links are not in the file', async () => /\[Winter storage\]\(node:winter\) or in \[Rules for guests\]\(node:[0-9a-f]{32}\)/.test(await says(page, 'node:signs')));
      const made = /Rules for guests\]\((node:[0-9a-f]{32})\)/.exec(await says(page, 'node:signs'))?.[1] ?? '';
      same(await named(page, made), 'Rules for guests.md', 'the new note');
      await page.locator('.ed-link', { hasText: 'Rules for guests' }).click();
      await page.getByRole('button', { name: 'Open', exact: true }).click();
      await title(page, 'Rules for guests');
      must(page.url().includes('/apps/notes'), 'it left the notes');
      await page.locator('.nb-panel').getByText('Linked from').waitFor();
      await page.locator('.nb-panel').getByRole('link', { name: /Words for the sign/ }).click();
      await title(page, 'Words for the sign');
      must(page.url().includes('/apps/notes'), 'the way back left the notes');
    },
  },
  {
    name: 'notes: an address of ours that is pasted becomes a link with its name', at: '/apps/notes/signs', on: desktop,
    async run(page) {
      const paste = (what: string) => page.evaluate((path) => {
        const data = new DataTransfer();
        data.setData('text/plain', path.startsWith('/') ? `${location.origin}${path}` : path);
        document.querySelector('.cm-content')?.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
      }, what);
      const { items } = await run<{ items: { ref: string }[] }>(page, 'find', { kind: 'channel', limit: 50 });
      let said: { ref: string; text: string } | undefined;
      for (const { ref } of items) {
        const found = await run<{ items: { id: string; fields: { text?: string } }[] }>(page, 'query', { ref, query: { kind: 'message', limit: 50 } });
        const one = found.items.find(({ fields }) => /^[\w ,.']{12,55}$/.test(fields.text ?? ''));
        if (one) { said = { ref: `${ref}#message/${one.id}`, text: one.fields.text ?? '' }; break; }
      }
      must(said !== undefined, 'nobody said anything short');
      await page.locator('.cm-line', { hasText: 'Too stern?' }).click();
      await page.keyboard.press('End');
      await page.keyboard.type(' See ');
      await paste('/node/brief');
      await page.keyboard.type('and ');
      await until(page, 'the first has no name', async () => (await says(page, 'node:signs')).includes('See [launch brief](node:brief) and'));
      await paste(`/node/${said.ref.slice(5).replace('#', '%23')}`);
      await until(page, 'the message has no name', async () => (await says(page, 'node:signs')).includes(`[${said.text}](${said.ref})`));
      // Somebody else's address stays what it is, and so does one that leads nowhere.
      await paste('https://example.org/node/brief');
      await page.keyboard.type(' ');
      await paste('/node/nothing');
      await until(page, 'the others', async () => /https:\/\/example\.org\/node\/brief.*\/node\/nothing/.test(await says(page, 'node:signs')));
    },
  },
  {
    name: 'notes: search looks into the text, also without a connection', at: '/apps/notes', on: desktop,
    async run(page) {
      await title(page, 'launch brief');
      const names = () => page.locator('[role=row] b').allInnerTexts();
      await page.getByRole('searchbox', { name: 'Search notes' }).fill('jetty');
      await until(page, 'it does not find the words', async () => (await names()).includes('Ropes and what they cost') && !(await names()).includes('Winter storage'));
      await page.getByRole('searchbox', { name: 'Search notes' }).fill('');
      await row(page, 'Winter storage').waitFor();
      await plug(page, false);
      await page.getByRole('searchbox', { name: 'Search notes' }).fill('twelve boats');
      await until(page, 'it finds nothing without a connection', async () => (await names()).join() === 'Winter storage');
    },
  },
  {
    name: 'notes: one written without a connection arrives whole', at: '/apps/notes', on: desktop,
    async run(page) {
      await title(page, 'launch brief');
      await page.getByRole('searchbox', { name: 'Search notes' }).waitFor();
      await plug(page, false);
      await page.keyboard.press('n');
      await page.waitForURL(/\?new$/);
      await page.locator('.cm-content:focus').waitFor();
      const ref = `node:${here(page)}`;
      await page.keyboard.type('On the train');
      await page.keyboard.press('Enter');
      await page.keyboard.type('No signal here.');
      await row(page, 'On the train').waitFor();
      // Going away and coming back shows it as it was left.
      await row(page, 'launch brief').click();
      await title(page, 'launch brief');
      await row(page, 'On the train').click();
      await text(page).getByText('No signal here.').waitFor();
      await plug(page, true);
      await until(page, 'it did not arrive', async () => (await run<{ text: string }>(page, 'read', { ref }).catch(() => ({ text: '' }))).text === '# On the train\n\nNo signal here.');
      await until(page, 'its name did not', async () => (await named(page, ref)) === 'On the train.md');
    },
  },
  {
    name: 'notes: from a template, with the day filled in', at: '/apps/notes', on: desktop,
    async run(page) {
      await title(page, 'launch brief');
      await page.getByRole('tab', { name: 'Templates' }).click();
      await row(page, 'Meeting').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'New note from this' }).click();
      await page.waitForURL(/\?new$/);
      await text(page).getByText('Meeting, Thursday 24 December').waitFor();
      must((await byName(page, 'Meeting.md')) !== undefined, 'the template is gone');
    },
  },
  {
    name: 'notes: thrown away, the next one opens, and undo brings it back', at: '/apps/notes', on: desktop,
    async run(page) {
      await title(page, 'launch brief');
      await row(page, 'Winter storage').click();
      await title(page, 'Winter storage');
      await row(page, 'Winter storage').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Move to trash' }).click();
      await row(page, 'Winter storage').waitFor({ state: 'detached' });
      await title(page, 'launch brief');
      await page.getByRole('button', { name: 'Undo' }).click();
      await row(page, 'Winter storage').waitFor();
    },
  },
  {
    name: 'notes: saved as a web page, it needs nothing else and runs nothing', at: '/apps/notes/ropes', on: desktop,
    async run(page) {
      await run(page, 'write', { ref: 'node:ropes', text: '# Ropes\n\nSee [the brief](node:brief) and ![the harbor](node:hero).\n\n<script>alert(1)</script>\n\n| a | b |\n| - | - |\n| 1 | 2 |\n' });
      await text(page).getByText('See the brief').waitFor();
      // A picture is the picture, and no card with its name.
      await page.waitForFunction(() => (document.querySelector<HTMLImageElement>('.ed-picture img')?.clientWidth ?? 0) > 200);
      // A press chooses it as a whole.
      await page.locator('.ed-picture img').click();
      await page.waitForFunction(() => /^!\[[^\]]*\]\(node:[^)]*\)$/.test(getSelection()?.toString() ?? '') || document.querySelector('.cm-selectionBackground') !== null);
      await page.locator('.nb-bar').getByRole('button', { name: 'More' }).last().click();
      const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('menuitem', { name: 'Save as a web page' }).click()]);
      same(file.suggestedFilename(), 'Ropes and what they cost.html', 'the name of the file');
      const saved = await readFile(await file.path(), 'utf8');
      must(saved.includes('<h1>Ropes</h1>') && saved.includes('<td>2</td>') && /<a href="http[^"]*\/node\/brief">the brief<\/a>/.test(saved), saved.slice(0, 1500));
      must(/<img src="data:image\//.test(saved), 'the picture is not in it');
      must(!/<script|node:brief/.test(saved), 'something in it runs, or leads nowhere');
    },
  },
  {
    name: 'notes: as a program of its own, every note opens beside the list', at: '/?only=notes', on: desktop,
    async run(page) {
      await title(page, 'launch brief');
      await page.getByRole('link', { name: 'Notices' }).click();
      await page.getByRole('heading', { name: 'Notices', level: 1 }).waitFor();
      await page.goBack();
      await title(page, 'launch brief');
      // From the command bar, and by the address somebody sent.
      await page.keyboard.press('ControlOrMeta+k');
      await page.keyboard.type('Winter storage');
      await page.getByRole('option', { name: /^Winter storage/ }).first().click();
      await title(page, 'Winter storage');
      await row(page, 'Ropes and what they cost').waitFor();
    },
  },
  {
    name: 'notes: a new one from the icon of the app', at: '/apps/notes?new', on: phone,
    async run(page) {
      await page.locator('.cm-content:focus').waitFor();
      await page.keyboard.type('From the icon');
      await until(page, 'it was not saved', async () => (await byName(page, 'From the icon.md')) !== undefined);
      // Back leads to the list, and does not make another.
      await page.goBack();
      await row(page, 'From the icon').waitFor();
      same(await page.locator('[role=row] b', { hasText: /new note|From the icon/i }).count(), 1, 'new notes');
    },
  },
  {
    name: 'notes: as a program of its own on a phone, it begins with the list', at: '/?only=notes', on: phone,
    async run(page) {
      await row(page, 'Winter storage').tap();
      await title(page, 'Winter storage');
      await page.goBack();
      await row(page, 'Ropes and what they cost').waitFor();
      same(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0, 'what sticks out');
    },
  },
  {
    name: 'notes: 5,000 of them, scrolling', at: '/apps/notes?notes=5000', on: { ...desktop, deviceScaleFactor: 2 }, alone: true,
    async run(page) {
      await row(page, 'Note 1').waitFor();
      await page.mouse.move(480, 500);
      const { typical, slow, frames } = await scrollFrames(page);
      const drawn = await page.locator('[role=row]').count();
      must(drawn > 0 && drawn < 120, `${drawn} rows are drawn`);
      return `${drawn} drawn, ${frames} frames, ${typical} ms typical, ${slow} ms slowest 1%`;
    },
  },
];
