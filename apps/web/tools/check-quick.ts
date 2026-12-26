// A quick look at things in a list, the way a person would use it. A part of
// `pnpm check quick`.

import { boxOf, type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

type Wire = { run: (op: string, input: unknown) => Promise<unknown>; other: (who: string, op: string, input: unknown) => Promise<unknown> };
const run = (page: Page, op: string, input: unknown) => page.evaluate(([what, sent]) => (window as unknown as { wire: Wire }).wire.run(what as string, sent), [op, input] as const);
const row = (page: Page, name: string) => page.locator(`[role=row]:has(b:text-is("${name}"))`);
const quick = (page: Page) => page.locator('.nb-quick');
const gone = (page: Page) => quick(page).waitFor({ state: 'detached' });
const called = async (page: Page, name: string) => { await quick(page).locator('.nb-quick-name h2', { hasText: name }).waitFor(); };
const chosen = (page: Page) => page.locator('[role=row][aria-selected=true] b').innerText();
/** What has the keys. */
const focus = (page: Page) => page.evaluate(() => document.activeElement?.getAttribute('role') ?? document.activeElement?.className ?? '');
const steps = (page: Page) => page.evaluate(() => (history.state as { step?: number } | null)?.step ?? 0);
const at = (page: Page) => new URL(page.url()).pathname;

async function look(page: Page, name: string) {
  await row(page, name).click();
  await page.keyboard.press('Space');
  await called(page, name);
}
/** Everything the page asks for from now on. `looks` is an action that only looks. */
async function heard(page: Page): Promise<() => Promise<{ op: string; on: string; looks: boolean }[]>> {
  await page.evaluate(() => {
    const all: { op: string; on: string; looks: boolean }[] = [];
    const wire = (window as unknown as { wire: Wire & { run: (...all: unknown[]) => Promise<unknown> } }).wire;
    const real = wire.run.bind(wire) as (...all: unknown[]) => Promise<unknown>;
    wire.run = (...said: unknown[]) => {
      const [op, input] = said as [string, { ref?: string; action?: string }];
      all.push({ op, on: input.ref ?? '', looks: /^(look|hints|branches|commits|show|unfinished|history|last_changes)/.test(input.action ?? '') });
      return real(...said);
    };
    Object.assign(window, { heardOps: all });
  });
  return () => page.evaluate(() => (window as unknown as { heardOps: { op: string; on: string; looks: boolean }[] }).heardOps);
}
async function refOf(page: Page, kind: string, name: string): Promise<string> {
  const { items } = (await run(page, 'find', { kind, limit: 50 })) as { items: { ref: string; name: string }[] };
  const ref = items.find((one) => one.name === name)?.ref;
  must(ref !== undefined, `there is no ${kind} called ${name}`);
  return ref;
}
const API = '/tidewater/projects/api';

export const QUICK: Check[] = [
  {
    name: 'quick: Space opens it and closes it, and so do Escape, a press beside it, the button and Back', at: API, on: desktop,
    async run(page) {
      const ways: [string, () => Promise<unknown>][] = [
        ['Space', () => page.keyboard.press('Space')], ['Escape', () => page.keyboard.press('Escape')], ['a press beside it', () => page.mouse.click(6, 6)],
        ['the button', () => quick(page).getByRole('button', { name: 'Close' }).click()], ['Back', () => page.evaluate(() => history.back())],
      ];
      await row(page, 'contracts').click();
      const before = await steps(page);
      for (const [way, does] of ways) {
        await page.keyboard.press('Space');
        await called(page, 'contracts');
        same(await focus(page), 'dialog', `what has the keys, before ${way}`);
        same(at(page), API, `the address, before ${way}`);
        await does();
        await gone(page);
        await page.waitForFunction((want) => ((history.state as { step?: number } | null)?.step ?? 0) === want, before);
        same(await focus(page), 'treegrid', `what has the keys after ${way}`);
        same(await chosen(page), 'contracts', `what is chosen after ${way}`);
        same(at(page), API, `the address after ${way}`);
      }
      same(await page.locator('.nb-shell[inert]').count(), 0, 'pages that cannot be reached');
    },
  },
  {
    name: 'quick: the arrow keys go through the list behind it, into folders and out', at: '/at', on: desktop,
    async run(page) {
      await look(page, 'photos');
      await page.keyboard.press('ArrowRight');
      await row(page, 'archive').waitFor();
      await page.keyboard.press('ArrowRight');
      await called(page, 'archive');
      same(await chosen(page), 'archive', 'chosen behind it');
      await page.keyboard.press('ArrowDown');
      await called(page, 'summer 2026');
      await page.keyboard.press('ArrowLeft');
      await called(page, 'photos');
      await page.keyboard.press('ArrowLeft');
      same(await row(page, 'photos').getAttribute('aria-expanded'), 'false', 'closed again');
      await quick(page).getByRole('button', { name: 'Previous' }).click();
      await called(page, 'avatars');
      must(await quick(page).getByRole('button', { name: 'Previous' }).isDisabled(), 'there is something before the first');
      // The button that had the keys cannot be pressed any more.
      await page.keyboard.press('ArrowDown');
      await called(page, 'photos');
    },
  },
  {
    name: 'quick: several that were chosen are gone through, and stay chosen', at: API, on: desktop,
    async run(page) {
      await row(page, 'contracts').click();
      await row(page, 'launch brief.md').click({ modifiers: ['ControlOrMeta'] });
      await row(page, 'README.md').click({ modifiers: ['ControlOrMeta'] });
      await page.keyboard.press('Space');
      await called(page, 'README.md');
      await quick(page).getByText('3 of 3').waitFor();
      await page.keyboard.press('ArrowUp');
      await called(page, 'launch brief.md');
      await page.keyboard.press('ArrowLeft');
      await called(page, 'contracts');
      await page.keyboard.press('ArrowUp');
      await called(page, 'contracts');
      same(await page.locator('[role=row][data-marked]').count(), 3, 'chosen');
    },
  },
  {
    name: 'quick: what somebody types in a note is saved, a space is a space, and the last letters are there', at: API, on: desktop,
    async run(page) {
      await look(page, 'README.md');
      await quick(page).locator('.cm-line', { hasText: 'The booking service' }).click();
      await page.keyboard.press('End');
      await page.keyboard.type(' It floats too.');
      await quick(page).getByRole('toolbar', { name: 'Formatting' }).waitFor();
      // Arrows stay in the text.
      await page.keyboard.press('ArrowUp');
      await called(page, 'README.md');
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('End');
      await page.keyboard.type('!');
      await page.keyboard.press('Escape');
      await gone(page);
      const text = async () => ((await run(page, 'read', { ref: 'node:readme' })) as { text: string }).text;
      const end = Date.now() + 3000;
      while (!(await text()).includes('nowhere else. It floats too.!') && Date.now() < end) await page.waitForTimeout(50);
      must((await text()).includes('nowhere else. It floats too.!'), `it says ${await text()}`);
      // And it is there again.
      await page.keyboard.press('Space');
      await quick(page).getByText('It floats too.!').waitFor();
    },
  },
  {
    name: 'quick: what is done with a link is done with the link, and not with what it leads to', at: '/at/projects', on: desktop,
    async run(page) {
      const { ref } = (await run(page, 'link', { to: 'node:readme', in: 'node:projects', name: 'the readme' })) as { ref: string };
      await row(page, 'the readme').waitFor();
      await look(page, 'the readme');
      await quick(page).getByText('The booking service').waitFor();
      await quick(page).press('Backspace');
      await gone(page);
      await row(page, 'the readme').waitFor({ state: 'detached' });
      const { trashed } = (await run(page, 'get', { ref: 'node:readme' })) as { trashed: unknown };
      same(trashed, null, 'what it leads to');
      must(((await run(page, 'get', { ref })) as { trashed: unknown }).trashed !== null, 'the link is still there');
    },
  },
  {
    name: 'quick: the last words in a rich text are on their way as soon as it closes', at: API, on: desktop,
    async run(page) {
      await run(page, 'create', { in: 'node:api', name: 'winter.rtf', text: '{\\rtf1\\ansi The slip is closed.}' });
      await look(page, 'winter.rtf');
      const text = quick(page).locator('.cm-content');
      await text.getByText('The slip is closed.').click();
      await page.keyboard.press('End');
      const said = await heard(page);
      await page.keyboard.type(' Until May.');
      await page.keyboard.press('Escape');
      await gone(page);
      must((await said()).some((one) => one.op === 'write'), 'it waits for a second after nobody is there');
    },
  },
  {
    name: 'quick: a name is typed on the page of what a search found', at: '/search?q=contracts', on: desktop,
    async run(page) {
      await page.locator('.nb-found-main', { hasText: 'contracts' }).first().focus();
      await page.keyboard.press('Space');
      await called(page, 'contracts');
      await page.keyboard.press('F2');
      await gone(page);
      await page.getByRole('textbox', { name: 'Name' }).waitFor();
      must(at(page).endsWith('/contracts'), `it is at ${at(page)}`);
    },
  },
  {
    name: 'quick: a finger finds it where nothing else can be done', at: '/shared?me=claude', on: phone,
    async run(page) {
      const first = page.locator('.nb-main [role=listitem]').first();
      const box = await first.boundingBox();
      must(box !== null, 'nothing is shared');
      await first.getByRole('button', { name: /More/ }).click();
      await page.getByRole('menuitem', { name: 'Quick look' }).click();
      await quick(page).waitFor();
    },
  },
  {
    name: 'quick: whoever may only read cannot write in it', at: `${API}?me=lee`, on: desktop,
    async run(page) {
      await page.goto(new URL('/at/projects/boathouse?me=lee', page.url()).href);
      await look(page, 'budget.md');
      await quick(page).locator('.cm-content').waitFor();
      same(await quick(page).locator('.cm-content').getAttribute('contenteditable'), 'false', 'to be written in');
      await quick(page).locator('.cm-content').click();
      await page.keyboard.press('Space');
      await gone(page);
    },
  },
  {
    name: 'quick: no Space is taken from a name that is typed, a field or a button', at: API, on: desktop,
    async run(page) {
      await row(page, 'contracts').click();
      await page.keyboard.type('launch b');
      same(await chosen(page), 'launch brief.md', 'the name that was typed');
      same(await quick(page).count(), 0, 'quick looks');
      await page.keyboard.press('F2');
      await page.getByRole('textbox', { name: 'Name' }).waitFor();
      await page.keyboard.type('harbor plan');
      same(await page.getByRole('textbox', { name: 'Name' }).inputValue(), 'harbor plan.md', 'the new name');
      await page.keyboard.press('Escape');
      await page.getByRole('button', { name: 'Add', exact: true }).focus();
      await page.keyboard.press('Space');
      await page.getByRole('menu').waitFor();
      await page.keyboard.press('Escape');
      await page.locator('button:focus').waitFor();
      await page.keyboard.press('/');
      await page.keyboard.type('a b');
      same(await page.locator('.nb-command input, .nb-path input').first().inputValue().then((one) => one.endsWith('a b')), true, 'a space in the command bar');
      same(await quick(page).count(), 0, 'quick looks after all of that');
    },
  },
  {
    name: 'quick: the menu has it with its key, and its own menu and dialogs stand above it', at: API, on: desktop,
    async run(page) {
      await row(page, 'README.md').click({ button: 'right' });
      const entry = page.getByRole('menuitem', { name: 'Quick look' });
      must((await entry.innerText()).includes('Space'), 'the key is not beside it');
      await entry.click();
      await called(page, 'README.md');
      await quick(page).getByRole('button', { name: 'More for README.md' }).click();
      await page.getByRole('menuitem', { name: 'Move', exact: true }).click();
      const dialog = page.locator('.nb-dialog');
      await dialog.waitFor();
      await page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'detached' });
      await called(page, 'README.md');
      await quick(page).getByRole('button', { name: 'Share' }).click();
      await dialog.waitFor();
      await page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'detached' });
      await called(page, 'README.md');
      await page.keyboard.press('Escape');
      await gone(page);
      await page.waitForTimeout(200);
      same([at(page), new URL(page.url()).search], [API, ''], 'the address');
      await page.getByRole('heading', { name: 'api', level: 1 }).first().waitFor();
    },
  },
  {
    name: 'quick: Open and a link in it go there, and Back leads to the list', at: API, on: desktop,
    async run(page) {
      await look(page, 'README.md');
      await quick(page).getByRole('button', { name: 'Open' }).click();
      await page.waitForURL(/README\.md$/);
      await gone(page);
      await page.evaluate(() => history.back());
      await page.waitForURL(/\/projects\/api$/);
      await look(page, 'contracts');
      await quick(page).getByRole('link', { name: /^insurance/ }).click();
      await page.waitForURL(/insurance\.pdf$/);
      await gone(page);
      await page.evaluate(() => history.back());
      await page.waitForURL(/\/projects\/api$/);
      await look(page, 'contracts');
      // Enter goes there too, right after it was closed as well.
      await page.keyboard.press('Escape');
      await page.keyboard.press('Enter');
      await page.waitForURL(/\/contracts$/);
      await page.evaluate(() => history.back());
      await page.waitForURL(/\/projects\/api$/);
    },
  },
  {
    name: 'quick: renaming from it happens in the list, and what is thrown away closes it', at: API, on: desktop,
    async run(page) {
      await look(page, 'README.md');
      await page.keyboard.press('F2');
      await gone(page);
      await page.getByRole('textbox', { name: 'Name' }).waitFor();
      await page.keyboard.type('rules');
      await page.keyboard.press('Enter');
      await look(page, 'rules.md');
      await page.keyboard.press('Backspace');
      await gone(page);
      await row(page, 'rules.md').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'quick: the keys stay inside of it', at: API, on: desktop,
    async run(page) {
      await look(page, 'contracts');
      for (let i = 0; i < 14; i += 1) {
        await page.keyboard.press('Tab');
        must(await page.evaluate(() => document.querySelector('.nb-quick')?.contains(document.activeElement) ?? false), `Tab ${i + 1} left it`);
      }
      for (let i = 0; i < 9; i += 1) await page.keyboard.press('Shift+Tab');
      must(await page.evaluate(() => document.querySelector('.nb-quick')?.contains(document.activeElement) ?? false), 'Shift+Tab left it');
    },
  },
  {
    name: 'quick: going through ten things quickly ends at the last one, and shows that one', at: '/at/photos/archive?as=rows', on: desktop,
    async run(page) {
      await page.locator('[role=rowgroup] [role=row]').first().click();
      await page.keyboard.press('Space');
      await quick(page).waitFor();
      for (let i = 0; i < 12; i += 1) await page.keyboard.press('ArrowDown');
      const name = await chosen(page);
      await called(page, name);
      await quick(page).getByRole('img', { name }).waitFor();
      same(await quick(page).locator('.nb-picture').count(), 1, 'pictures');
    },
  },
  {
    name: 'quick: each kind shows what is in it', at: '/at', on: desktop,
    async run(page) {
      const all: [folder: string, name: string, shows: RegExp][] = [
        ['projects/api', 'code', /Open pull requests[^]*Last commits on main[^]*Books boats/], ['projects/api', 'launch', /Launch call|Try it on the water/], ['projects/api', 'contracts', /2 files[^]*insurance\.pdf/],
        ['projects/boathouse', 'launch tasks', /Paint the hull/], ['projects/boathouse', 'harbor day', /8 questions, 5 answers/], ['projects/boathouse', 'letters to tasks', /On, and acts for Sam[^]*Last runs/],
        ['projects/crew', 'general', /I moved the launch call/], ['projects', 'harbor.example', /Records[^]*ns1\.harbor\.example/], ['projects', 'Booking server', /only shown on its page/], ['avatars', 'dana', /@dana/], ['avatars/sam?files', 'mail', /Dinner on Saturday[^]*Two books are due/],
      ];
      for (const [folder, name, shows] of all) {
        await page.evaluate((to) => (window as unknown as { go: (to: string) => void }).go(to), `/at/${folder}`);
        await look(page, name);
        await page.waitForFunction((want) => new RegExp(want).test(document.querySelector<HTMLElement>('.nb-quick-page')?.innerText ?? ''), shows.source).catch(async () => { throw new Error(`${name} says ${(await quick(page).locator('.nb-quick-page').innerText()).slice(0, 300)}`); });
        await page.keyboard.press('Space');
        await gone(page);
      }
    },
  },
  {
    name: 'quick: a vault says its name and nothing about what is in it', at: '/at/projects?proven', on: desktop,
    async run(page) {
      const vault = await refOf(page, 'vault', 'Booking server');
      const ops = await heard(page);
      await look(page, 'Booking server');
      await quick(page).getByText('only shown on its page').waitFor();
      await page.waitForTimeout(300);
      same((await ops()).filter((one) => ['call', 'query', 'tally', 'read', 'activity'].includes(one.op) && one.on === vault).length, 0, 'questions about what is in it');
      same(await quick(page).locator('.nb-quick-name').innerText().then((one) => one.replace(/\s+/g, ' ')), 'Booking server Vault', 'what it says');
    },
  },
  {
    name: 'quick: looking marks nothing as read, and only what is shown whole counts as opened', at: '/at/avatars/sam?files', on: desktop,
    async run(page) {
      const ops = await heard(page);
      const said = (ref: string) => run(page, 'get_status', { ref });
      const [mail, talk] = [await refOf(page, 'inbox', 'mail'), await refOf(page, 'channel', 'general')];
      const before = [await said(mail), await said(talk)];
      const go = (to: string) => page.evaluate((where) => (window as unknown as { go: (to: string) => void }).go(where), to);
      await look(page, 'mail');
      await quick(page).getByText('Dinner on Saturday').waitFor();
      await page.waitForTimeout(2300);
      await page.keyboard.press('Escape');
      await go('/at/projects/crew');
      await look(page, 'general');
      await quick(page).getByText('I moved the launch call').waitFor();
      await page.waitForTimeout(2300);
      await page.keyboard.press('Escape');
      same([await said(mail), await said(talk)], before, 'what is unread');
      const visits = async () => (await ops()).filter((one) => one.op === 'visit').map((one) => one.on);
      must(!(await visits()).some((one) => one === mail || one === talk), 'a look at an inbox or a channel counts as opening it');
      await go('/at/projects/api');
      await look(page, 'README.md');
      await quick(page).getByText('The booking service').waitFor();
      must(!(await visits()).includes('node:readme'), 'it counts at once');
      await page.waitForTimeout(2300);
      must((await visits()).includes('node:readme'), 'reading a note does not count as opening it');
      const changes = (await ops()).filter((one) => ['call', 'set_choices', 'see_notices', 'write'].includes(one.op) && !one.looks).map((one) => one.op);
      same(changes, [], 'what was changed by looking');
    },
  },
  {
    name: 'quick: what comes late does not take the place of what is newer', at: API, on: desktop,
    async run(page) {
      await page.evaluate(() => {
        const wire = (window as unknown as { wire: { run: (...all: unknown[]) => Promise<unknown> } }).wire;
        const real = wire.run.bind(wire);
        wire.run = async (op, input, ...more) => {
          if (op === 'read' && (input as { ref: string }).ref === 'node:brief') await new Promise((done) => setTimeout(done, 1200));
          return real(op, input, ...more);
        };
      });
      await look(page, 'launch brief.md');
      await page.keyboard.press('ArrowDown');
      await called(page, 'README.md');
      await quick(page).getByText('The booking service').waitFor();
      await page.waitForTimeout(1500);
      await called(page, 'README.md');
      same(await quick(page).locator('.cm-content').count(), 1, 'texts');
      must((await quick(page).locator('.cm-content').innerText()).includes('The booking service'), 'it is another text');
    },
  },
  {
    name: 'quick: a sound begins, has its controls at the top, and stops when somebody goes on', at: API, on: desktop,
    async run(page) {
      // Ten seconds of nearly nothing, which every browser plays.
      await page.evaluate(() => {
        const wire = (window as unknown as { wire: { address: (input: { ref: string }, ...more: unknown[]) => string } }).wire;
        const [rate, long] = [8000, 80_000];
        const bytes = new DataView(new ArrayBuffer(44 + long));
        [...'RIFF'].forEach((one, i) => bytes.setUint8(i, one.charCodeAt(0)));
        bytes.setUint32(4, 36 + long, true);
        [...'WAVEfmt '].forEach((one, i) => bytes.setUint8(8 + i, one.charCodeAt(0)));
        for (const [at, value, two] of [[16, 16, false], [20, 1, true], [22, 1, true], [24, rate, false], [28, rate, false], [32, 1, true], [34, 8, true], [40, long, false]] as const) if (two) bytes.setUint16(at, value, true); else bytes.setUint32(at, value, true);
        [...'data'].forEach((one, i) => bytes.setUint8(36 + i, one.charCodeAt(0)));
        for (let i = 44; i < 44 + long; i += 1) bytes.setUint8(i, 128 + (i % 2));
        const source = URL.createObjectURL(new Blob([bytes], { type: 'audio/wav' }));
        const real = wire.address.bind(wire);
        wire.address = (input, ...more) => (input.ref === 'node:bells' ? source : real(input, ...more));
      });
      await run(page, 'create', { id: 'bells', in: 'node:api', name: 'zz bells.wav', text: 'x' });
      await look(page, 'zz bells.wav');
      await page.waitForFunction(() => { const it = document.querySelector('audio'); Object.assign(window, { sound: it }); return it !== null && it.readyState >= 1; });
      await page.evaluate(() => document.querySelector('audio')?.play());
      await quick(page).getByRole('button', { name: 'Pause' }).click();
      await quick(page).getByRole('button', { name: 'Play' }).click();
      await quick(page).getByRole('button', { name: 'Pause' }).waitFor();
      await quick(page).getByText(/^0:0\d of 0:10$/).waitFor();
      await page.locator('.nb-quick').evaluate((el) => (el as HTMLElement).focus());
      await page.keyboard.press('ArrowUp');
      await called(page, 'README.md');
      same(await page.evaluate(() => { const it = (window as unknown as { sound: HTMLAudioElement }).sound; return [it.paused, it.hasAttribute('src')]; }), [true, false], 'still playing, and still loading');
    },
  },
  {
    name: 'quick: search, Shared with me, the trash and the files in a message have it too', at: '/search?q=booking', on: desktop,
    async run(page) {
      const go = (to: string) => page.evaluate((where) => (window as unknown as { go: (to: string) => void }).go(where), to);
      const first = page.locator('.nb-found-main').first();
      await first.focus();
      await page.keyboard.press('Space');
      await quick(page).waitFor();
      const one = await quick(page).locator('h2').first().innerText();
      await page.keyboard.press('ArrowDown');
      await page.waitForFunction((was) => document.querySelector('.nb-quick h2')?.textContent !== was, one);
      await page.keyboard.press('Space');
      await gone(page);
      must(await page.evaluate(() => document.activeElement === document.querySelectorAll('.nb-found-main')[1]), 'the second result does not have the keys');
      await go('/shared');
      await page.getByRole('list', { name: 'Shared with me' }).locator('.nb-row-main').first().focus();
      await page.keyboard.press('Space');
      await quick(page).waitFor();
      await page.keyboard.press('Escape');
      await gone(page);
      await run(page, 'trash', { ref: 'node:readme' });
      await go('/trash');
      // A press opens it there, so the keys choose.
      await row(page, 'README.md').waitFor();
      await page.getByRole('treegrid', { name: 'Trash' }).focus();
      await page.keyboard.type('readme');
      await page.keyboard.press('Space');
      await called(page, 'README.md');
      await quick(page).getByText('The booking service').waitFor();
      same(await quick(page).locator('.cm-content').getAttribute('contenteditable'), 'false', 'to be written in, in the trash');
      await page.keyboard.press('Escape');
      await gone(page);
      await go('/at/projects/crew/general');
      await page.getByRole('list', { name: 'Things in this message' }).locator('.nb-row-main').first().focus();
      await page.keyboard.press('Space');
      await called(page, 'launch brief.md');
    },
  },
  {
    name: 'quick: a picture has its zoom, Escape first shows all of it, and moving can be off', at: API, on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      await look(page, 'harbor at dusk.png');
      const picture = quick(page).locator('.nb-picture');
      await quick(page).getByRole('img', { name: 'harbor at dusk.png' }).waitFor();
      await page.waitForFunction(() => document.querySelector('.nb-quick .nb-picture')?.hasAttribute('data-waiting') === false);
      await page.keyboard.press('+');
      await page.waitForFunction(() => document.querySelector('.nb-quick .nb-picture')?.hasAttribute('data-zoomed'));
      // Zoomed in, the arrows move the picture.
      await page.keyboard.press('ArrowDown');
      await called(page, 'harbor at dusk.png');
      await page.keyboard.press('Escape');
      await page.waitForFunction(() => document.querySelector('.nb-quick .nb-picture')?.hasAttribute('data-zoomed') === false);
      same(await picture.count(), 1, 'pictures');
      await page.keyboard.press('Escape');
      same(await quick(page).count(), 0, 'left right after it closed');
    },
  },
  {
    name: 'quick: a click in a web page does not take the keys away', at: API, on: desktop,
    async run(page) {
      await run(page, 'create', { in: 'node:api', name: 'zz page.html', text: '<h1>Tide</h1>' });
      await look(page, 'zz page.html');
      await quick(page).locator('iframe').waitFor();
      await page.waitForTimeout(500);
      await quick(page).locator('iframe').click({ position: { x: 300, y: 200 } });
      await page.waitForFunction(() => document.activeElement?.getAttribute('role') === 'dialog');
      await page.keyboard.press('Space');
      await gone(page);
    },
  },
  {
    name: 'quick: access that ends while somebody looks takes it away', at: API, on: desktop,
    async run(page) {
      await look(page, 'README.md');
      await quick(page).getByText('The booking service').waitFor();
      await page.evaluate(() => (window as unknown as { wire: Wire }).wire.other('dana', 'trash', { ref: 'node:readme' }));
      await page.waitForFunction(() => !document.querySelector('.nb-quick')?.textContent?.includes('The booking service'));
    },
  },
  {
    name: 'quick: on a phone it fills the screen, and a finger pulls it down', at: API, on: phone,
    async run(page) {
      await row(page, 'contracts').getByRole('button', { name: 'More for contracts' }).tap();
      await page.getByRole('menuitem', { name: 'Quick look' }).tap();
      await called(page, 'contracts');
      await page.waitForTimeout(500);
      const box = await boxOf(page, '.nb-quick');
      same([box.x, box.y, box.width, box.height], [0, 0, 390, 844], 'where it is');
      const client = await page.context().newCDPSession(page);
      const send = (type: 'touchStart' | 'touchMove' | 'touchEnd', y?: number) => client.send('Input.dispatchTouchEvent', { type, touchPoints: y === undefined ? [] : [{ x: 180, y }] });
      await send('touchStart', 200);
      for (let y = 220; y <= 480; y += 40) await send('touchMove', y);
      await send('touchEnd');
      await gone(page);
      same(at(page), API, 'the address');
      await row(page, 'README.md').waitFor();
    },
  },
];
