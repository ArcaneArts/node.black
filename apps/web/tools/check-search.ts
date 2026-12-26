// Finding things: the way in, the command bar, and the page with everything.

import { type Check, desktop, menu, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const wire = <T>(page: Page, run: string) => page.evaluate(run) as Promise<T>;
const field = (page: Page) => page.getByRole('searchbox');
const results = (page: Page) => page.getByRole('list', { name: 'Results' }).locator('b');
const bar = (page: Page) => page.getByRole('combobox', { name: 'Search, or do something' });
/** Waits until these are there and those are not. Others may be there as well,
 * because more is made up all the time. Older results stay until the answer
 * comes, so this cannot look only once. */
const shows = (page: Page, those: { with: readonly string[]; without?: readonly string[] }) => page.waitForFunction(([yes, no]) => {
  const names = [...document.querySelectorAll('[aria-label=Results] b')].map((one) => one.textContent);
  return yes.every((one) => names.includes(one)) && !no.some((one) => names.includes(one));
}, [those.with, those.without ?? []] as const);
const query = (page: Page) => Object.fromEntries(new URL(page.url()).searchParams);
const choose = async (page: Page, ...names: string[]) => {
  await page.getByRole('button', { name: 'Filter' }).click();
  for (const name of names) await page.getByRole('menuitem', { name, exact: true }).click();
};

export const SEARCH: Check[] = [
  {
    name: 'search: everybody can see that one can', at: '/at', on: desktop,
    async run(page) {
      const way = page.locator('.nb-side').getByRole('button', { name: /^Search/ });
      must(/K$/.test((await way.innerText()).trim()), 'its key is not shown');
      await way.click();
      await bar(page).waitFor();
      // What was used last is there before anything is typed.
      await page.getByText('Lately', { exact: true }).last().waitFor();
      await page.keyboard.press('Escape');
      // Focus goes back to where it was, a moment after the bar is gone. In Safari a
      // button that was pressed never had it.
      if (page.context().browser()?.browserType().name() !== 'webkit') await page.waitForFunction(() => document.activeElement?.textContent?.startsWith('Search'));
    },
  },
  {
    name: 'search: on a phone it is in the bar at the bottom', at: '/at', on: phone,
    async run(page) {
      await page.locator('.nb-tabbar').getByRole('link', { name: 'Search' }).tap();
      await field(page).waitFor();
      same(new URL(page.url()).pathname, '/search', 'address');
      await page.getByRole('list', { name: 'Lately' }).waitFor();
      await field(page).focus();
      const tabs = page.locator('.nb-tabbar');
      await tabs.waitFor();
      await page.setViewportSize({ width: 390, height: 500 });
      await tabs.waitFor({ state: 'hidden' });
      await page.setViewportSize({ width: 390, height: 844 });
      await tabs.waitFor();
      must(await field(page).evaluate((el) => el === document.activeElement), 'search lost focus');
      // Shared things moved to the page with the apps.
      await page.goto(new URL('/apps', page.url()).href);
      await page.getByRole('link', { name: 'Shared with me' }).tap();
      await page.getByRole('heading', { name: 'Shared with me' }).waitFor();
    },
  },
  {
    name: 'search: the bar has names, people, what is inside, and all of it', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator('[role=row] b').first().waitFor();
      await page.keyboard.press(process.platform === 'darwin' ? 'Meta+K' : 'Control+K');
      await bar(page).fill('dan');
      await page.getByRole('option', { name: /Dana.*Avatar/ }).waitFor();
      await bar(page).fill('slipway');
      const inside = page.getByRole('option', { name: /lease 2026\.pdf/ });
      await inside.waitFor();
      must((await inside.innerText()).includes('Page 3'), 'the page is not named');
      await page.keyboard.press(process.platform === 'darwin' ? 'Meta+Enter' : 'Control+Enter');
      await results(page).getByText('lease 2026.pdf').waitFor();
      same(query(page), { q: 'slipway' }, 'address');
    },
  },
  {
    name: 'search: what is typed and what is chosen are the same', at: '/search', on: desktop,
    async run(page) {
      const says = (text: string) => page.waitForFunction((want) => new URLSearchParams(location.search).get('q') === want, text);
      await field(page).pressSequentially('boats from:dana ');
      await page.getByRole('button', { name: 'From Dana' }).waitFor();
      same(await field(page).inputValue(), 'boats ', 'field');
      await shows(page, { with: ['handbook.md', 'lease 2026.pdf'], without: ['Comment on harbor at dusk.png'] });
      await choose(page, 'Kind', 'File');
      await says('boats kind:file from:dana');
      // A page of Markdown is a note.
      await shows(page, { with: ['lease 2026.pdf'], without: ['handbook.md'] });
      // The address is all of it.
      await page.goto(page.url());
      await page.getByRole('button', { name: 'Kind File' }).waitFor();
      await shows(page, { with: ['lease 2026.pdf'], without: ['handbook.md'] });
      // Another of the same takes its place.
      await page.getByRole('button', { name: 'Kind File' }).click();
      await page.getByRole('menuitem', { name: 'Note', exact: true }).click();
      await says('boats kind:note from:dana');
      await shows(page, { with: ['handbook.md'], without: ['lease 2026.pdf'] });
      await page.getByRole('button', { name: 'Any from' }).click();
      await page.getByRole('button', { name: 'Any kind' }).click();
      await says('boats');
      await shows(page, { with: ['handbook.md', 'lease 2026.pdf', 'Comment on harbor at dusk.png'] });
    },
  },
  {
    name: 'search: inside a folder, and everywhere instead', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator('[role=row] b').first().waitFor();
      await page.keyboard.press(process.platform === 'darwin' ? 'Meta+Shift+F' : 'Control+Shift+F');
      await field(page).fill('budget');
      await page.getByText('Nothing found in api').waitFor();
      same(query(page), { q: 'budget', in: 'node:api' }, 'address');
      await page.getByRole('button', { name: 'Search everywhere' }).click();
      await results(page).getByText('budget.md').waitFor();
      same(query(page), { q: 'budget' }, 'address, everywhere');
      // Another folder is picked from the tree.
      await choose(page, 'In', 'Pick a folder');
      await page.getByRole('dialog').getByRole('button', { name: /^projects/ }).click();
      await page.getByRole('dialog').getByRole('button', { name: 'Search here' }).click();
      await page.getByRole('button', { name: 'In projects' }).waitFor();
      same(query(page), { q: 'budget', in: 'node:projects' }, 'address, picked');
    },
  },
  {
    name: 'search: the keyboard opens a result, and Back returns to it', at: '/search?q=harbor', on: desktop,
    async run(page) {
      await results(page).first().waitFor();
      await field(page).focus();
      for (const key of ['Enter', 'ArrowDown', 'ArrowDown', 'ArrowDown']) await page.keyboard.press(key);
      const name = await page.evaluate(() => document.activeElement?.querySelector('b')?.textContent ?? '');
      await page.keyboard.press('Enter');
      await page.waitForFunction(() => !location.pathname.startsWith('/search'));
      await page.goBack();
      await page.locator('[data-chosen] b').waitFor();
      same(await page.locator('[data-chosen] b').innerText(), name, 'where it was');
      await page.locator('[data-chosen]').click({ button: 'right' });
      same(await menu(page), ['Open', 'Quick look', 'Show in folder', 'Copy link'], 'menu');
    },
  },
  {
    name: 'search: says that something was not read yet, and looks again', at: '/search', on: desktop,
    async run(page) {
      await wire(page, 'wire.behind(true)');
      await field(page).fill('lighthouse');
      await page.getByText('Nothing found so far').waitFor();
      await wire(page, "wire.other('dana', 'create', { in: 'node:api', name: 'tides.md', text: 'The lighthouse is on again.' })");
      await wire(page, 'wire.behind(false)');
      await results(page).getByText('tides.md').waitFor();
      await page.getByText('so more may turn up').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'search: a folder somebody cannot open tells them nothing', at: '/search?q=lease&in=node:legal', on: desktop,
    async run(page) {
      await page.getByText('You cannot search in there').waitFor();
      same(await results(page).count(), 0, 'results');
    },
  },
  {
    name: 'search: a result opens at the words, and at the page of a PDF', at: '/search?q=slipway', on: desktop,
    async run(page) {
      // The browser of this check has no viewer for PDFs, and those of people do.
      // Without one we would draw the pages ourselves.
      await page.evaluate(() => Object.defineProperty(navigator, 'pdfViewerEnabled', { value: true, configurable: true }));
      await results(page).getByText('lease 2026.pdf').click();
      await page.waitForFunction(() => document.querySelector('iframe')?.src.endsWith('#page=3'));
      await page.goto(new URL('/search?q=%22spare+key%22', page.url()).href);
      await results(page).getByText('handbook.md').click();
      const words = page.locator('.ed-talk-words[data-on]');
      await words.waitFor();
      same((await words.allInnerTexts()).join(''), 'spare key', 'marked');
      // The page scrolls there by itself.
      await page.waitForFunction(() => { const top = document.querySelector('.ed-talk-words[data-on]')?.getBoundingClientRect().top ?? 0; return top > 40 && top < innerHeight - 40; });
      same(await page.locator('.ed-talk-face[aria-label="Comment by "]').count(), 0, 'faces for words nobody said something about');
      // Pressing them lets go of them, and the address with them.
      await words.first().click();
      await words.waitFor({ state: 'detached' });
      same(new URL(page.url()).search, '', 'address');
    },
  },
  {
    name: 'search: a comment opens beside what it is about', at: '/search?q=log+is%3Acomment', on: desktop,
    async run(page) {
      await field(page).fill('Three people forgot');
      await results(page).first().click();
      await page.waitForFunction(() => location.pathname === '/tidewater/handbook.md' && new URLSearchParams(location.search).get('comment') === 'log');
      await page.getByText('One of them was me.').waitFor();
      // The same from a notice, and for something without a screen of its own.
      await page.goto(new URL('/node/lease%23_talk/signed', page.url()).href);
      await page.getByText('This is the signed one.').waitFor();
    },
  },
  {
    // As tall as a phone is while the browser shows its own bars.
    name: 'search: on a phone a message, a comment and a text open at the right place', at: '/search?q=pontoons', on: { ...phone, viewport: { width: 390, height: 660 } },
    async run(page) {
      await results(page).first().click();
      await page.getByText('They want the two old pontoons gone').first().waitFor();
      // Far down, so the page has to go there by itself.
      await page.goto(new URL('/search?q=receipt', page.url()).href);
      await results(page).getByText('handbook.md').waitFor();
      // On a real server the history comes after the text, and takes some of its room.
      await page.evaluate(() => {
        const { wire } = window as unknown as { wire: { run: (op: string, ...rest: unknown[]) => Promise<unknown> } };
        const run = wire.run.bind(wire);
        wire.run = async (op, ...rest) => { if (op === 'history') await new Promise((go) => { setTimeout(go, 700); }); return run(op, ...rest); };
      });
      await results(page).getByText('handbook.md').tap();
      await page.locator('.nb-foot').getByRole('slider').waitFor();
      await page.waitForFunction(() => { const top = document.querySelector('.ed-talk-words[data-on]')?.getBoundingClientRect().top; const foot = document.querySelector('.nb-foot')?.getBoundingClientRect().top ?? innerHeight; return top !== undefined && top > 64 && top < foot - 20 && (document.querySelector('.nb-scroll')?.scrollTop ?? 0) > 100; });
      await page.goto(new URL('/node/handbook%23_talk/log', page.url()).href);
      await page.getByRole('dialog', { name: 'Comments' }).getByText('One of them was me.').waitFor();
    },
  },
  {
    name: 'search: a channel and a table lead to a search of only what is in them', at: '/at/projects/crew/harbor', on: phone,
    async run(page) {
      await page.locator('.nb-bar').getByRole('button', { name: 'Search', exact: true }).tap();
      await page.getByRole('button', { name: 'In harbor' }).waitFor();
      await field(page).fill('from:dana pontoons');
      await results(page).first().waitFor();
      same(query(page), { q: 'pontoons from:dana', in: 'node:harbor' }, 'address');
      await results(page).first().click();
      await page.getByText('They want the two old pontoons gone').first().waitFor();
      await page.goto(new URL('/at/projects/boathouse/launch%20tasks', page.url()).href);
      await page.locator('.nb-bar').getByRole('button', { name: 'More' }).tap();
      await page.getByRole('menuitem', { name: 'Search inside' }).tap();
      await page.getByRole('button', { name: 'In launch tasks' }).waitFor();
    },
  },
];
