// Repositories and the Code app, used the way a person would.

import { type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const CODE = '/at/projects/api/code';
const row = (name: string) => `[role=row]:has(b:text-is("${name}"))`;
const heading = (page: Page, name: string) => page.getByRole('heading', { name, level: 1, exact: true }).waitFor();
const where = (page: Page) => page.evaluate(() => decodeURIComponent(location.pathname + location.search));
const tab = (page: Page, name: RegExp) => page.getByRole('tab', { name });
const text = (page: Page, words: string) => page.locator('.cm-content', { hasText: words }).first().waitFor();

export const CODE_CHECKS: readonly Check[] = [
  ...([desktop, phone].map((on, i): Check => ({
    name: `code: cloning over SSH shows the key of the server, and takes one of yours (${i ? 'phone' : 'desktop'})`, at: '/at/projects/api/code', on,
    async run(page) {
      const picture = async (name: string) => { if (process.env.SHOW) for (const colorScheme of ['light', 'dark'] as const) { await page.emulateMedia({ colorScheme }); await page.waitForTimeout(250); await page.screenshot({ path: `${process.env.SHOW}/ssh ${name} ${i ? 'phone' : 'desktop'} ${colorScheme}.png` }); } };
      await page.getByRole('main').getByRole('button', { name: 'More' }).first().click();
      await page.getByRole('menuitem', { name: 'Clone' }).click();
      const said = (await page.getByRole('dialog').innerText()).replace(/\s/g, '');
      must(/gitclonessh:\/\/git@[\w.]+:4722\/projects\/api\/code\.gitcode/.test(said), `no address for SSH: ${said}`);
      must(said.includes('SHA256:jT8GDMZybA61kbQadQhRvMy2iXW6rmYht1x7xMkqWDs'), 'the key of the server is not there');
      await picture('clone');
      await page.getByRole('button', { name: 'Add an SSH key' }).click();
      const dialog = page.getByRole('dialog', { name: 'Add an SSH key' });
      const key = dialog.getByRole('textbox', { name: 'Public key' });
      await key.fill('hello');
      await dialog.getByRole('button', { name: 'Add the key' }).click();
      await dialog.getByText('This is not a kind of key that works here').waitFor();
      await picture('a wrong key');
      await key.fill('ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIArpYcwiQykRbGP6U4W4mYTlxO7Ns1Glr6jhit85WZmJ sam@laptop');
      await dialog.getByRole('button', { name: 'Add the key' }).click();
      await page.getByText('sam@laptop can fetch and push now').waitFor();
      await dialog.waitFor({ state: 'detached' });
    },
  }))),
  {
    name: 'code: the files with what last changed them, and the README with its picture and links', at: CODE, on: desktop,
    async run(page) {
      await page.locator(row('Cargo.toml')).waitFor();
      same(await page.locator('[role=row] b').allInnerTexts(), ['src', 'docs', 'tools', 'README.md', 'Cargo.toml'], 'folders first');
      await page.locator(row('tools')).getByText('Add a script that makes bookings up').waitFor();
      await page.waitForFunction(() => (document.querySelector<HTMLImageElement>('.ed-picture img')?.naturalWidth ?? 0) > 0);
      await page.getByText('handbook', { exact: true }).click();
      await heading(page, 'handbook.md');
      same(await where(page), `${CODE}/main/docs/handbook.md`, 'where a link in it leads');
      await page.getByText('the beginning', { exact: true }).click();
      await heading(page, 'README.md');
    },
  },
  {
    name: 'code: another branch, whose name has a slash in it, also after loading the page again', at: `${CODE}/main/src`, on: desktop,
    async run(page) {
      await page.locator(row('tide.rs')).getByText('Put three boats in the harbor').waitFor();
      await page.getByRole('button', { name: 'Branch' }).click();
      await page.getByRole('option', { name: 'tide/real-water' }).click();
      await page.locator(row('tide.rs')).getByText('Let the water rise and fall').waitFor();
      same(await where(page), `${CODE}/tide/real-water/src`, 'the same folder on it');
      await page.locator(row('tide.rs')).dblclick();
      await text(page, 'const BETWEEN');
      await page.reload();
      await text(page, 'const BETWEEN');
      // Up in the path is the branch itself, which has an address that can be
      // loaded.
      await page.goto(new URL(`${CODE}?at=tide/real-water`, page.url()).href);
      await page.locator(row('tests')).waitFor();
      await page.getByRole('link', { name: 'The same on main' }).click();
      await page.locator(row('tests')).waitFor({ state: 'detached' });
    },
  },
  {
    name: 'code: a file in its colors, and links to lines and to one version', at: `${CODE}/main/src/harbor/mod.rs`, on: desktop,
    async run(page) {
      await page.locator('.tok-keyword', { hasText: 'pub' }).first().waitFor();
      same(await page.getByRole('textbox', { name: 'mod.rs' }).getAttribute('contenteditable'), 'false', 'can be typed in');
      await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
      const copied = () => page.evaluate(() => navigator.clipboard.readText());
      await page.locator('.cm-line', { hasText: 'pub struct Boat' }).click();
      await page.keyboard.down('Shift');
      await page.locator('.cm-line', { hasText: 'pub depth: u16' }).click();
      await page.keyboard.up('Shift');
      await page.locator('.nb-bar').getByRole('button', { name: /^More/ }).first().click();
      await page.getByRole('menuitem', { name: 'Copy link to these lines' }).click();
      await page.getByText('Link copied').first().waitFor();
      const lines = await copied();
      must(lines.endsWith('/node/code/main/src/harbor/mod.rs?line=8-12'), `the link is ${lines}`);
      await page.goto(lines);
      await page.locator('.cm-activeLineGutter', { hasText: '12' }).first().waitFor();
      await page.locator('.nb-bar').getByRole('button', { name: /^More/ }).first().click();
      await page.getByRole('menuitem', { name: 'Copy link to this version' }).click();
      await page.waitForFunction(async (old) => (await navigator.clipboard.readText()) !== old, lines);
      const fixed = await copied();
      must(/\/node\/code\/[0-9a-f]{40}\/src\/harbor\/mod\.rs$/.test(fixed), `the link is ${fixed}`);
      await page.goto(fixed);
      await text(page, 'pub struct Boat');
    },
  },
  {
    name: 'code: the history of a file, a commit with what it changed, and all files as they were', at: `${CODE}/main/src/harbor/mod.rs`, on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'History of this file' }).click();
      await page.locator(row('Put three boats in the harbor')).waitFor();
      same(await page.locator('[role=row] b').count(), 2, 'commits that changed it');
      await page.locator(row('Put three boats in the harbor')).dblclick();
      await page.getByRole('heading', { name: 'Put three boats in the harbor' }).waitFor();
      await page.getByText('Old Mary needs 140 centimeters.').waitFor();
      await page.getByRole('button', { name: /^mod\.rs/ }).click();
      await page.locator('.cm-deletedChunk', { hasText: 'Vec::new()' }).waitFor();
      await page.locator('.cm-changedLine', { hasText: 'Every boat that is not out right now.' }).waitFor();
      await page.getByRole('link', { name: 'All files at this commit' }).click();
      await page.locator(row('src')).waitFor();
      same(await page.locator(row('tools')).count(), 0, 'what came later');
      await page.goBack();
      await page.getByRole('heading', { name: 'Put three boats in the harbor' }).waitFor();
      await page.goBack();
      await page.locator(row('Begin with an empty harbor')).waitFor();
    },
  },
  {
    name: 'code: branches with how far they are, and tags', at: CODE, on: desktop,
    async run(page) {
      await tab(page, /Branches/).click();
      await page.locator(row('tide/real-water')).getByText('2 ahead, 1 behind').waitFor();
      await page.locator(row('paper')).getByText('1 ahead, 4 behind').waitFor();
      await page.getByRole('link', { name: /v0\.1\.0/ }).click();
      await page.locator(row('src')).waitFor();
      same(await page.locator(row('docs')).count(), 0, 'what came later');
      await tab(page, /History/).click();
      await page.locator(row('Begin with an empty harbor')).waitFor();
      same(await page.locator('[role=row] b').count(), 1, 'commits until then');
    },
  },
  {
    name: 'code: the menu has what people do, and not every question the screen asks', at: CODE, on: desktop,
    async run(page) {
      await page.locator(row('src')).waitFor();
      await page.locator('.nb-bar').getByRole('button', { name: /^More/ }).first().click();
      await page.getByRole('menuitem', { name: 'New branch' }).waitFor();
      same(await page.getByRole('menuitem', { name: /List branches|Search code|Changed lines/ }).count(), 0, 'questions');
      await page.getByRole('menuitem', { name: 'Clone' }).click();
      must((await page.getByRole('dialog').innerText()).replace(/\s/g, '').includes('/git/projects/api/code.gitcode'), 'no address to clone');
    },
  },
  {
    name: 'code: the app finds every repository, and goes back to its list', at: '/apps/code', on: desktop,
    async run(page) {
      await page.locator(row('code')).dblclick();
      await page.locator(row('Cargo.toml')).waitFor();
      same(await where(page), CODE, 'address');
    },
  },
  {
    name: 'code: an app that is only this one opens files, history and commits in it', at: '/apps/code?only=code', on: phone,
    async run(page) {
      await page.locator(row('code')).tap();
      await page.locator(row('src')).tap();
      await page.locator(row('main.rs')).waitFor();
      await tab(page, /History/).tap();
      await page.locator(row('Say which port to use')).tap();
      await page.getByRole('heading', { name: 'Say which port to use' }).waitFor();
      must((await where(page)).startsWith('/apps/code?open='), 'it left the app');
      await page.goBack();
      await page.goBack();
      await page.locator(row('main.rs')).waitFor();
    },
  },
  {
    name: 'pulls: approving, and merging as one commit, and the files are there', at: `${CODE}?show=pulls`, on: desktop,
    async run(page) {
      await page.locator(row('Let the water rise and fall')).dblclick();
      await heading(page, 'Let the water rise and fall');
      await page.getByText('Lee wants to merge 2 commits into main. It can go in.').waitFor();
      await page.getByRole('button', { name: 'Approve' }).click();
      await page.getByText(/^Sam approved it/).waitFor();
      await page.getByRole('button', { name: 'Merge' }).click();
      await page.getByRole('menuitem', { name: 'Merge as one commit' }).click();
      await page.getByText('is merged as one commit').waitFor();
      await page.getByText('Lee made this, and Sam merged it into main.').waitFor();
      same(await page.getByRole('button', { name: 'Merge' }).count(), 0, 'merge again');
      await page.goBack();
      await page.locator(row('Let the water rise and fall')).waitFor({ state: 'detached' });
      await tab(page, /Files/).click();
      await page.locator(row('tests')).waitFor();
    },
  },
  {
    name: 'pulls: a comment on a line stands beside it, and a file that was seen folds away', at: `${CODE}?on=pull/water&show=changes`, on: desktop,
    async run(page) {
      await page.locator('.ed-face', { hasText: 'D' }).first().waitFor();
      const line = page.locator('.rp-difference').first().locator('.cm-line', { hasText: 'let turn' });
      await line.hover();
      const box = await line.boundingBox();
      if (!box) throw new Error('no line');
      await page.mouse.click(box.x - 34, box.y + 8);
      await page.getByText('src/tide.rs, line 10').waitFor();
      await page.waitForFunction(() => document.activeElement?.closest('.nb-panel'));
      await page.keyboard.type('Why not a sine?');
      await page.keyboard.press('Enter');
      await page.locator('.rp-difference .ed-face', { hasText: 'S' }).first().waitFor();
      await page.locator('.nb-panel').getByText('Why not a sine?').waitFor();
      await page.getByRole('button', { name: 'Mark as seen' }).first().click();
      await page.getByText('2 files changed, 1 seen').waitFor();
      same(await page.locator('.rp-difference').count(), 1, 'files that are open');
      await page.getByRole('button', { name: 'Show it again' }).click();
      await page.locator('.rp-difference').nth(1).waitFor();
    },
  },
  {
    name: 'pulls: what stands in the way is said, and the button says it too', at: `${CODE}?on=pull/paper`, on: desktop,
    async run(page) {
      await page.getByText('It is not finished.').waitFor();
      await page.getByRole('list', { name: 'Before it goes in' }).getByText('Failed').waitFor();
      await page.getByRole('button', { name: 'Merge' }).click();
      must(await page.getByRole('menuitem', { name: 'Merge as one commit' }).getAttribute('aria-disabled') === 'true' || await page.getByRole('menuitem', { name: 'Merge as one commit' }).isDisabled(), 'it can be merged');
      await page.keyboard.press('Escape');
      await page.locator('.nb-bar').getByRole('button', { name: /^More/ }).first().click();
      await page.getByRole('menuitem', { name: 'Close without merging' }).click();
      await page.getByText('Dana wanted to merge this into main.').waitFor();
      await page.getByRole('button', { name: 'Undo' }).click();
      await page.getByText('It is not finished.').waitFor();
    },
  },
  {
    name: 'pulls: a new one, and a branch that is in one already', at: `${CODE}?show=pulls`, on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'New pull request' }).click();
      const dialog = page.getByRole('dialog');
      await dialog.getByRole('button', { name: 'Ask for a review' }).click();
      await dialog.getByText('is in pull request 2 already').waitFor();
      await page.keyboard.press('Escape');
    },
  },
  {
    name: 'code: searching finds names and lines, and Back finds the search again', at: CODE, on: desktop,
    async run(page) {
      await tab(page, /Search/).click();
      await page.keyboard.type('boats');
      const lines = page.getByLabel('Lines');
      await lines.getByText('println!("{} boats are free"').first().waitFor();
      await page.getByRole('searchbox').fill('tide.rs');
      await page.getByLabel('Files').getByRole('link', { name: /tide\.rs/ }).waitFor();
      await page.getByRole('searchbox').fill('retain');
      await lines.getByRole('link', { name: /mod\.rs/ }).click();
      await heading(page, 'mod.rs');
      await page.locator('.cm-activeLine', { hasText: 'all.retain' }).waitFor();
      await page.goBack();
      await lines.getByRole('link', { name: /mod\.rs/ }).waitFor();
      same(await page.getByRole('searchbox').inputValue(), 'retain', 'what was typed');
      // Also for whoever does not wait for the new results.
      await page.getByRole('searchbox').fill('retai');
      await lines.getByRole('link', { name: /mod\.rs/ }).first().click();
      await heading(page, 'mod.rs');
      await page.goBack();
      same(await page.getByRole('searchbox').inputValue(), 'retai', 'what was typed last');
    },
  },
  {
    name: 'code: pressing a line says who wrote it', at: `${CODE}/tide/real-water/src/main.rs`, on: desktop,
    async run(page) {
      await page.getByText('Press a line to see.').waitFor();
      await page.locator('.cm-line', { hasText: 'let boats' }).click();
      await page.getByText('Who wrote line 9').waitFor();
      await page.locator('.nb-panel').getByRole('list', { name: 'Last change' }).getByText('Begin with an empty harbor').waitFor();
      await page.locator('.cm-line', { hasText: 'harbor::serve' }).click();
      await page.locator('.nb-panel').getByRole('list', { name: 'Last change' }).getByText('Say which port to use').waitFor();
    },
  },
  {
    name: 'code: changing a file here makes a commit, and what was typed waits for whoever goes elsewhere', at: `${CODE}/main/src/tide.rs`, on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Change this file' }).click();
      const text = page.getByRole('textbox', { name: 'tide.rs' });
      await text.click();
      await page.keyboard.press('ControlOrMeta+A');
      await page.keyboard.type('// Ask Jo.');
      await page.getByRole('link', { name: 'src' }).first().click();
      await page.locator(row('main.rs')).waitFor();
      await page.goBack();
      await page.locator('.cm-line', { hasText: '// Ask Jo.' }).waitFor();
      await page.getByRole('button', { name: 'Save' }).click();
      await page.getByRole('dialog').getByRole('textbox', { name: 'What changed' }).fill('Leave it to Jo');
      await page.getByRole('dialog').getByRole('button', { name: 'Save' }).click();
      await page.getByText('Saved on main').waitFor();
      await page.locator('.nb-panel').getByText('Leave it to Jo').first().waitFor();
      same(await text.getAttribute('contenteditable'), 'false', 'still being changed');
    },
  },
  {
    name: 'code: a change on a new branch asks for a review, and a change of somebody else is not written over', at: `${CODE}/main/src/tide.rs`, on: desktop,
    async run(page) {
      const change = async (words: string) => {
        await page.getByRole('button', { name: 'Change this file' }).click();
        await page.getByRole('textbox', { name: 'tide.rs' }).click();
        await page.keyboard.press('ControlOrMeta+End');
        await page.keyboard.type(words);
        await page.getByRole('button', { name: 'Save' }).click();
      };
      const dialog = page.getByRole('dialog');
      await change('// Mine.');
      await page.evaluate(() => (window as unknown as { wire: { other: (...all: unknown[]) => Promise<unknown> } }).wire.other('dana', 'call', { ref: 'node:code/main/src/tide.rs', action: 'write_file', input: { text: '// Of Dana.\n' } }));
      await dialog.getByRole('button', { name: 'Save' }).click();
      await dialog.getByText('Somebody else changed this file meanwhile.').waitFor();
      await page.keyboard.press('Escape');
      await dialog.getByRole('button', { name: 'Cancel' }).click({ timeout: 1000 }).catch(() => {});
      await page.locator('.cm-line', { hasText: '// Mine.' }).waitFor();
      await page.getByRole('button', { name: 'Do not change it' }).click();
      await page.locator('.cm-line', { hasText: '// Of Dana.' }).waitFor();
      await change('// Mine again.');
      await dialog.getByRole('button', { name: 'Where' }).click();
      await page.getByRole('option', { name: /On a new branch/ }).click();
      await dialog.getByRole('button', { name: 'Save' }).click();
      await heading(page, 'Change src/tide.rs');
      await page.getByText('Sam wants to merge 1 commit into main.').waitFor();
      same(await where(page).then((at) => at.split('?')[0]), CODE, 'address');
    },
  },
];
