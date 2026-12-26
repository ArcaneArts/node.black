// Uses the app the way a person would, and says what does not work.
//   pnpm check            everything
//   pnpm check sharing    only checks with this in their name

import { boxOf, type Check, desktop, menu, must, phone, runChecks, same, scrollFrames, start, touch } from '@node-black/ui/testing';
import type { Page } from 'playwright';
import { ALONE } from './check-alone.ts';
import { BROKEN } from './check-broken.ts';
import { CALENDAR } from './check-calendar.ts';
import { CALLS } from './check-calls.ts';
import { CHAT } from './check-chat.ts';
import { CODE_CHECKS } from './check-code.ts';
import { COLORS } from './check-colors.ts';
import { CUSTOMIZE } from './check-customize.ts';
import { DOMAIN } from './check-domain.ts';
import { ENTER } from './check-enter.ts';
import { EMBED } from './check-embed.ts';
import { ENV } from './check-env.ts';
import { FILE } from './check-file.ts';
import { LOG } from './check-log.ts';
import { MAIL } from './check-mail.ts';
import { NOTES } from './check-notes.ts';
import { QUICK } from './check-quick.ts';
import { SEARCH } from './check-search.ts';
import { SETTINGS } from './check-settings.ts';
import { SIDE } from './check-side.ts';
import { SIGN_IN } from './check-sign-in.ts';
import { AUTOMATION } from './check-automation.ts';
import { TABLE } from './check-table.ts';
import { FORM } from './check-form.ts';
import { FRAME } from './check-frame.ts';
import { USER } from './check-user.ts';
import { VAULT } from './check-vault.ts';
import { WAY_BACK } from './check-way-back.ts';

const row = (name: string) => `[role=row]:has(b:text-is("${name}"))`;
const FOLDER = ['Open', 'Quick look', 'Search inside', 'Share', 'Pin to sidebar', 'Customize', 'Always sync', 'Sync a folder here', 'Remove from this Mac', 'Copy link', 'Rename', 'Move', 'Copy to', 'Move to trash'];
/** The made-up server, to pull its plug or act as somebody else. */
const other = (page: Page, user: string, op: string, input: unknown) => page.evaluate(([who, what, sent]) => (window as unknown as { wire: { other: (...all: unknown[]) => Promise<unknown> } }).wire.other(who, what, sent), [user, op, input] as const);
const plug = (page: Page, on: boolean) => page.evaluate((to) => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(to), on);
const heading = (page: Page, name: string) => page.getByRole('heading', { name, level: 1, exact: true }).waitFor();
const dialog = (page: Page) => page.getByRole('dialog');

const CHECKS: Check[] = [
  {
    name: 'tree: back is not undone by the page it leaves', at: '/at/projects', on: desktop,
    async run(page) {
      await page.locator(row('crew')).dblclick();
      await heading(page, 'crew');
      // The moment between the new address and the new page, made long enough to
      // have something happen in it.
      await page.evaluate(() => Object.assign(document, { startViewTransition: (change: () => void) => { setTimeout(change, 700); return { ready: Promise.resolve() }; } }));
      await page.evaluate(() => history.back());
      await page.waitForURL(/\/tidewater\/projects$/);
      await other(page, 'dana', 'move', { ref: 'node:crew', name: 'rowers' });
      await heading(page, 'projects');
      await page.waitForTimeout(200);
      same(new URL(page.url()).pathname, '/tidewater/projects', 'the address');
    },
  },
  {
    name: 'tree: right-click, the button and the keyboard open the same menu', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('contracts')).click({ button: 'right' });
      same(await menu(page), FOLDER, 'right-click');
      await page.locator(row('contracts')).getByRole('button', { name: 'More' }).click();
      same(await menu(page), FOLDER, 'button');
      await page.getByRole('treegrid').focus();
      await page.keyboard.press('Shift+F10');
      same(await menu(page), FOLDER, 'keyboard');
    },
  },
  {
    name: 'tree: touch and hold opens the menu, and a tap the folder', at: '/at/projects/api', on: phone,
    async run(page) {
      const box = await boxOf(page, row('contracts'));
      await touch(page, box.x + 120, box.y + 20, { hold: 700 });
      same(await menu(page), FOLDER.filter((one) => !['Sync a folder here', 'Pin to sidebar'].includes(one)).map((one) => one.replace('Mac', 'phone')), 'hold');
      must(page.url().endsWith('/projects/api'), 'holding opened the folder');
      // In one step: on a busy machine a slow tap would count as a hold.
      await page.touchscreen.tap(box.x + 120, box.y + 20);
      await heading(page, 'contracts');
    },
  },
  {
    name: 'touch: a finger on words chooses them, and on what has a menu opens only that', at: '/at/projects/api/README.md', on: phone,
    async run(page) {
      const holdsWords = async (which: string) => {
        const words = await boxOf(page, '.cm-line:nth-child(3)');
        await touch(page, words.x + 40, words.y + 12, { hold: 700 });
        must((await page.getByRole('menu').count()) === 0, `the menu of the page is over the words of a text ${which}`);
      };
      await holdsWords('to write in');
      const chosen = (what: string) => page.locator(what).first().evaluate((el) => getComputedStyle(el).userSelect);
      const title = await boxOf(page, '.nb-bar h1');
      await touch(page, title.x + 20, title.y + title.height / 2, { hold: 700 });
      await page.getByRole('menuitem', { name: 'Copy link' }).waitFor();
      same(await chosen('.nb-bar h1'), 'none', 'the title');
      await page.goto(new URL('/at/handbook.md?me=lee', page.url()).href);
      await holdsWords('to read');
      await page.goto(new URL('/at/projects/crew/harbor', page.url()).href);
      await page.locator('.nb-said').first().waitFor();
      for (const one of ['.nb-said', '.nb-tabbar a']) same(await chosen(one), 'none', one);
    },
  },
  {
    name: 'tree: the keyboard reaches everything', at: '/at', on: desktop,
    async run(page) {
      const list = page.getByRole('treegrid');
      for (let i = 0; i < 40 && !(await list.evaluate((el) => el === document.activeElement)); i++) await page.keyboard.press('Tab');
      must(await list.evaluate((el) => el === document.activeElement), 'Tab never reached the list');
      const at = () => page.locator('[role=row][aria-selected=true] b').innerText();
      same(await at(), 'avatars', 'first row');
      await page.keyboard.press('ArrowDown');
      same(await at(), 'photos', 'second row');
      await page.keyboard.press('ArrowRight');
      await page.locator(row('archive')).waitFor();
      await page.keyboard.press('ArrowRight');
      same(await at(), 'archive', 'inside photos');
      await page.keyboard.press('ArrowLeft');
      await page.keyboard.press('ArrowLeft');
      same(await page.locator(row('photos')).getAttribute('aria-expanded'), 'false', 'closed again');
      await page.keyboard.press('/');
      await page.keyboard.type('projects/bo');
      await page.getByRole('option', { name: 'boathouse/' }).waitFor();
      await page.keyboard.press('Tab');
      await page.keyboard.press('Enter');
      await heading(page, 'boathouse');
    },
  },
  {
    name: 'tree: renaming in place, and undoing it', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('README.md')).click();
      await page.getByRole('treegrid').focus();
      await page.keyboard.press('F2');
      await page.keyboard.type('rules');
      await page.keyboard.press('Enter');
      await page.locator(row('rules.md')).waitFor();
      await page.getByRole('button', { name: 'Undo' }).click();
      await page.locator(row('README.md')).waitFor();
    },
  },
  {
    name: 'tree: a name that is taken is refused, and the old one comes back', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('README.md')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Rename' }).click();
      await page.getByRole('textbox', { name: 'Name' }).fill('launch brief.md');
      await page.keyboard.press('Enter');
      await page.getByText('There is something called launch brief.md here already').waitFor();
      await page.locator(row('README.md')).waitFor();
    },
  },
  {
    name: 'tree: what cannot be moved comes back, and nothing says that it moved', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.evaluate(() => {
        const wire = (window as unknown as { wire: { run: (op: string, ...all: unknown[]) => Promise<unknown> } }).wire;
        const run = wire.run.bind(wire);
        wire.run = (op, ...all) => (op === 'move' ? run('move', { ref: 'node:api', to: 'node:api' }) : run(op, ...all));
      });
      const box = async (name: string) => boxOf(page, row(name));
      const [from, to] = [await box('README.md'), await box('interviews')];
      await page.mouse.move(from.x + 90, from.y + 12);
      await page.mouse.down();
      await page.mouse.move(to.x + 90, to.y + 12, { steps: 6 });
      await page.mouse.up();
      await page.getByText('A folder cannot go inside itself').waitFor();
      await page.locator(row('README.md')).waitFor();
      same(await page.getByText(/ moved to /).count(), 0, 'says that it moved');
    },
  },
  {
    name: 'tree: something new is named first and made after, and Escape leaves nothing', at: '/at/projects/api', on: desktop,
    async run(page) {
      const name = page.getByRole('treegrid').getByRole('textbox', { name: 'Name' });
      const add = async () => { await page.getByRole('button', { name: 'Add', exact: true }).click(); await page.getByRole('menuitem', { name: 'Folder', exact: true }).click(); await name.waitFor(); };
      await add();
      await page.keyboard.type('oars');
      await page.keyboard.press('Enter');
      await page.locator(row('oars')).waitFor();
      await page.locator('.nb-panel').getByText('Sam added it').waitFor();
      same(await page.locator('.nb-panel').getByText(/renamed/).count(), 0, 'renamed');
      same(await page.locator('[role=row][aria-selected=true] b').innerText(), 'oars', 'chosen row');
      const before = await page.locator('[role=row]').count();
      await add();
      await page.keyboard.type('sails');
      await page.keyboard.press('Escape');
      await name.waitFor({ state: 'detached' });
      same(await page.locator('[role=row]').count(), before, 'rows after Escape');
      // The name it starts with is fine too.
      await add();
      await page.keyboard.press('Enter');
      await page.locator(row('new folder')).waitFor();
      // None of it needs the server before there is a name.
      await plug(page, false);
      await add();
      await page.keyboard.type('ropes');
      await page.keyboard.press('Enter');
      await page.locator(row('ropes')).getByText('Waiting to send').waitFor();
      await plug(page, true);
      await page.locator(row('ropes')).getByText('Waiting to send').waitFor({ state: 'detached' });
      await page.locator(row('ropes')).waitFor();
    },
  },
  {
    name: 'tree: a picture that is damaged has the mark of its kind, in the list, beside it and as a picture', at: '/at/projects/api', on: desktop,
    async run(page) {
      const data = await page.evaluateHandle(() => { const all = new DataTransfer(); all.items.add(new File(['not a picture'], 'damaged.png', { type: 'image/png' })); return all; });
      await page.dispatchEvent('.nb-screen', 'dragenter', { dataTransfer: data });
      await page.dispatchEvent('.nb-screen', 'drop', { dataTransfer: data });
      await page.locator(row('damaged.png')).locator('.nb-thumb svg').waitFor();
      await page.locator(row('damaged.png')).click();
      await page.locator('.nb-panel .nb-look[data-as=mark] svg').waitFor();
      await page.getByRole('button', { name: 'Show as pictures' }).click();
      await page.getByRole('option', { name: 'damaged.png' }).locator('.nb-tile-cover svg').waitFor();
      same(await page.evaluate(() => [...document.querySelectorAll('img')].filter((one) => one.complete && one.naturalWidth === 0).length), 0, 'broken pictures');
    },
  },
  {
    name: 'tree: enter opens, back returns to the same row', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('contracts')).dblclick();
      await heading(page, 'contracts');
      await page.goBack();
      await heading(page, 'api');
      same(await page.locator('[role=row][aria-selected=true] b').innerText(), 'contracts', 'chosen row');
    },
  },
  {
    name: 'tree: the address follows a folder that is renamed while it is open', at: '/at/projects/api/contracts', on: desktop,
    async run(page) {
      await heading(page, 'contracts');
      await other(page, 'dana', 'move', { ref: 'node:contracts', name: 'papers' });
      await heading(page, 'papers');
      await page.waitForFunction(() => location.pathname === '/tidewater/projects/api/papers');
      await page.locator(row('lease 2026.pdf')).waitFor();
    },
  },
  {
    name: 'tree: what somebody else adds appears by itself', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('README.md')).waitFor();
      await other(page, 'dana', 'create', { in: 'node:api', name: 'tide table.md', text: 'low' });
      await page.locator(row('tide table.md')).waitFor();
    },
  },
  {
    name: 'tree: always sync covers what is inside, and can be undone', at: '/at/projects/api', on: desktop,
    async run(page) {
      const marks = () => page.locator('[role=rowgroup] .nb-sync').evaluateAll((all) => all.map((one) => one.getAttribute('aria-label')));
      await page.locator(row('contracts')).getByRole('button', { name: 'Look inside' }).click();
      await page.locator(row('lease 2026.pdf')).waitFor();
      const before = await marks();
      await page.locator(row('contracts')).click({ button: 'right' });
      await page.getByRole('menuitemcheckbox', { name: 'Always sync' }).click();
      await page.keyboard.press('Escape');
      same((await marks()).slice(1, 4), ['Always synced', 'Always synced', 'Always synced'], 'after');
      await page.getByRole('button', { name: 'Undo' }).click();
      same((await marks())[1], before[1], 'after undo');
    },
  },
  {
    name: 'tree: a folder of this computer goes where it is asked for', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('contracts')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Sync a folder here' }).click();
      await page.getByText('tide pictures is syncing').waitFor();
      await page.locator(row('contracts')).getByRole('button', { name: 'Look inside' }).click();
      await page.locator(row('tide pictures')).waitFor();
      // A file has nothing in it.
      await page.locator(row('README.md')).click({ button: 'right' });
      must(!(await menu(page)).includes('Sync a folder here'), 'a file offers it');
    },
  },
  {
    name: 'tree: dropping a file on a folder sends it there', at: '/at/projects', on: desktop,
    async run(page) {
      await page.locator(row('boathouse')).waitFor();
      const data = await page.evaluateHandle(() => {
        const all = new DataTransfer();
        all.items.add(new File(['x'.repeat(2000)], 'tide table.txt'));
        return all;
      });
      await page.dispatchEvent(row('boathouse'), 'dragenter', { dataTransfer: data });
      await page.getByText('Drop to add to boathouse').waitFor();
      await page.dispatchEvent(row('boathouse'), 'drop', { dataTransfer: data });
      await page.locator(row('tide table.txt')).waitFor();
    },
  },
  {
    name: 'tree: moving shows places that do not fit, with the reason', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('README.md')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Move', exact: true }).click();
      await dialog(page).getByText('It is here now').waitFor();
      await dialog(page).getByRole('button', { name: 'Tidewater' }).click();
      await dialog(page).getByText('No access').waitFor();
      await dialog(page).getByRole('button', { name: 'photos' }).click();
      await dialog(page).getByRole('button', { name: 'Move here' }).click();
      await page.locator(row('README.md')).waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Undo' }).click();
      await page.locator(row('README.md')).waitFor();
    },
  },
  {
    name: 'tree: several can go in the trash at once', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('README.md')).click();
      await page.locator(row('harbor at dusk.png')).click({ modifiers: ['ControlOrMeta'] });
      await page.locator(row('README.md')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Move to trash' }).click();
      await page.getByText('2 things are in the trash').waitFor();
      same(await page.locator(`${row('README.md')}, ${row('harbor at dusk.png')}`).count(), 0, 'left');
      await page.getByRole('button', { name: 'Undo' }).click();
      await page.locator(row('README.md')).waitFor();
    },
  },
  {
    name: 'offline: a change waits, and goes out once there is a connection', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('README.md')).waitFor();
      await plug(page, false);
      await page.getByText('No connection.').waitFor();
      await page.locator(row('README.md')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Move to trash' }).click();
      await page.getByText('One change goes out when you are back.').waitFor();
      same(await page.locator(row('README.md')).count(), 0, 'it shows at once');
      await plug(page, true);
      await page.getByText('No connection.').waitFor({ state: 'detached' });
      const left = await page.evaluate(async () => ((await (window as unknown as { wire: { run: (op: string, input: unknown) => Promise<{ items: { name: string }[] }> } }).wire.run('list', { ref: 'node:api' })).items.map((one) => one.name)));
      must(!left.includes('README.md'), 'the server never heard of it');
    },
  },
  {
    name: 'links: a ref leads to the path, and what is shared alone has none', at: '/node/brief', on: desktop,
    async run(page) {
      await heading(page, 'launch brief.md');
      await page.waitForFunction(() => decodeURIComponent(location.pathname) === '/tidewater/projects/api/launch brief.md');
      await page.goto(new URL('/node/brief?me=claude', page.url()).href);
      await heading(page, 'launch brief.md');
      must(page.url().includes('/node/brief'), 'it made up a path');
      await page.goto(new URL('/shared?me=claude', page.url()).href);
      await page.getByRole('main').getByRole('link', { name: /^api/ }).click();
      await page.locator(row('README.md')).waitFor();
    },
  },
  {
    name: 'tree: a folder says what is wrong right inside it', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.getByText('code: 1 of 2 pull requests is failing').waitFor();
    },
  },
  {
    name: 'places: a file in a repository opens in its screen, and Back goes back', at: '/at/projects/api/code/main/src', on: desktop,
    async run(page) {
      await page.locator(row('main.rs')).waitFor();
      // Whatever belongs to the screen stays when only the place changes.
      await page.evaluate(() => document.querySelector('.nb-screen')?.setAttribute('data-same', ''));
      await page.locator(row('main.rs')).dblclick();
      await heading(page, 'main.rs');
      await page.getByText('let boats = harbor::boats()').waitFor();
      same(new URL(page.url()).pathname, '/tidewater/projects/api/code/main/src/main.rs', 'address');
      same(await page.locator('.nb-screen[data-same]').count(), 1, 'the same screen');
      await page.goBack();
      await page.locator(row('harbor')).waitFor();
      // A link to a line shows how a page is written, with that line marked.
      await page.goto(new URL('/node/code/main/docs/tide%20table%2C%202027%20%26%20later.md?line=3', page.url()).href);
      await heading(page, 'tide table, 2027 & later.md');
      await page.locator('.cm-activeLine', { hasText: 'Low at six.' }).waitFor();
      await page.waitForFunction(() => location.pathname.startsWith('/tidewater/projects/api/code/main/docs/') && location.search === '?line=3');
      await page.goto(new URL('/node/code%23pull/water', page.url()).href);
      await heading(page, 'Let the water rise and fall');
      await page.waitForFunction(() => location.pathname === '/tidewater/projects/api/code' && location.search === '?on=pull/water');
      await page.reload();
      await heading(page, 'Let the water rise and fall');
    },
  },
  {
    name: 'organization: a server in the own network is let in, and taken back', at: '/at?me=dana', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'More for Tidewater', exact: true }).click();
      await page.getByRole('menuitem', { name: 'Settings', exact: true }).click();
      await page.getByRole('heading', { name: 'What it takes up' }).waitFor();
      await page.getByRole('list', { name: 'Who decides about everything' }).getByText('Dana').waitFor();
      await page.getByRole('button', { name: 'Add a server' }).click();
      await dialog(page).getByRole('textbox', { name: 'Name or address' }).fill('nas.home.arpa');
      await page.keyboard.press('Enter');
      const list = page.getByRole('list', { name: 'Servers in your own network' });
      await list.getByText('nas.home.arpa').waitFor();
      await page.getByRole('button', { name: 'Undo', exact: true }).last().click();
      await list.waitFor({ state: 'detached' });
    },
  },
  {
    name: 'organization: passing files directly is turned off for everybody, and back on', at: '/settings?me=dana', on: desktop,
    async run(page) {
      const direct = page.getByRole('switch', { name: 'Pass files directly' });
      await direct.waitFor();
      same(await direct.isChecked(), true, 'on at first');
      await direct.click();
      await page.getByText('All files come from the server now').waitFor();
      same(await direct.isChecked(), false, 'on after that');
      await page.getByRole('button', { name: 'Undo', exact: true }).last().click();
      await page.waitForFunction(() => document.querySelector<HTMLInputElement>('input[role=switch]')?.checked);
    },
  },
  {
    name: 'organization: backups and the key are explained, and one is made now', at: '/settings?me=dana', on: desktop,
    async run(page) {
      const places = page.getByRole('list', { name: 'Where backups go' });
      await places.getByText('Every hour, 41 moments to go back to').waitFor();
      await page.getByText('the server does not answer').waitFor();
      await places.getByText('This key may not remove anything there, so old moments stay').waitFor();
      await page.getByText('It is only on the server.').waitFor();
      await page.getByRole('list', { name: 'The key', exact: true }).getByText('/srv/tidewater/key').waitFor();
      await page.getByText('Whoever gets this disk or the whole computer has the key as well.').waitFor();
      await page.getByText('Not encrypted are names, messages').waitFor();
      await page.getByRole('button', { name: 'Make one now' }).click();
      await page.getByText('A backup is being made').waitFor();
    },
  },
  {
    name: 'organization: backups go to a bucket, and what is wrong stands beside its field', at: '/settings?me=dana', on: desktop,
    async run(page) {
      const places = page.getByRole('list', { name: 'Where backups go' });
      await page.getByRole('button', { name: 'Add a place' }).click();
      const form = dialog(page);
      await form.getByText('Everything is encrypted before it leaves this server').waitFor();
      await form.getByRole('textbox', { name: 'Address' }).fill('https://s3.boats.example');
      await form.getByRole('textbox', { name: 'Bucket' }).fill('harbor/backup');
      await form.getByRole('textbox', { name: 'Access key' }).fill('KEY1');
      await form.getByLabel('Secret key').fill('wrong');
      await form.getByRole('button', { name: 'Add', exact: true }).click();
      await form.getByText('The secret does not belong to this key').waitFor();
      await form.getByLabel('Secret key').fill('right');
      await form.getByRole('button', { name: 'Add', exact: true }).click();
      await page.getByText('The first backup is being made').waitFor();
      await places.getByText('On s3.boats.example, every hour').waitFor();
      same(await page.getByText('right', { exact: true }).count(), 0, 'the secret on the screen');
      // Another time between two backups, and the secret stays as it was.
      await page.getByRole('button', { name: 'More for harbor/backup' }).click();
      await page.getByRole('menuitem', { name: 'Change' }).click();
      same(await form.getByRole('textbox', { name: 'Bucket' }).count(), 0, 'the bucket in the form');
      await form.getByText('Leave it empty to keep the one from before.').waitFor();
      await form.getByRole('button', { name: 'Save' }).click();
      await page.getByText('Saved. A backup is being made').waitFor();
      // Not using it any more is taken back without the secret.
      await page.getByRole('button', { name: 'More for harbor/backup' }).click();
      await page.getByRole('menuitem', { name: 'Stop using it' }).click();
      await page.getByText('No more backups go to harbor/backup. What is there stays').waitFor();
      await places.getByText('On s3.boats.example').waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Undo', exact: true }).last().click();
      await places.getByText('On s3.boats.example, every hour').waitFor();
    },
  },
  {
    name: 'organization: whoever is no Admin of everything finds no settings', at: '/settings?me=lee', on: desktop,
    async run(page) {
      await page.getByText('Only an Admin of everything can open this').waitFor();
      await page.goto(new URL('/at?me=lee', page.url()).href);
      await page.getByRole('button', { name: 'More for Tidewater', exact: true }).click();
      await page.getByRole('menuitem').first().waitFor();
      same(await page.getByRole('menuitem', { name: 'Settings', exact: true }).count(), 0, 'Settings in the menu');
    },
  },
  {
    name: 'sharing: adding, changing and removing somebody, and one undo for all', at: '/at/projects/boathouse?share=node:boathouse', on: desktop,
    async run(page) {
      await page.getByRole('searchbox', { name: 'Add or find someone' }).fill('cl');
      await dialog(page).getByRole('button', { name: /Claude/ }).waitFor();
      // On the word itself, which is where most people press.
      const add = (await dialog(page).getByText('Add', { exact: true }).boundingBox())!;
      await page.mouse.click(add.x + add.width / 2, add.y + add.height / 2);
      await dialog(page).getByText('Dana and Lee look after Claude, and can see whatever it sees.').waitFor();
      await dialog(page).getByRole('radio', { name: /Write/ }).click();
      await dialog(page).getByText('nbk share /projects/boathouse claude --as write').waitFor();
      await dialog(page).getByRole('button', { name: 'Share', exact: true }).click();
      await dialog(page).getByRole('button', { name: /Claude/ }).click();
      await dialog(page).getByRole('radio', { name: /Read/ }).click();
      await page.keyboard.press('Escape');
      await dialog(page).waitFor({ state: 'detached' });
      await page.getByText('2 changes to who has access').waitFor();
      must(!page.url().includes('share'), 'the address still says share');
      await page.getByRole('button', { name: 'Undo' }).click();
      await page.waitForFunction(async () => {
        const { users } = await (window as unknown as { wire: { run: (op: string, input: unknown) => Promise<{ users: { user: { id: string } }[] }> } }).wire.run('get_access', { ref: 'node:boathouse' });
        return !users.some((one) => one.user.id === 'claude');
      });
    },
  },
  {
    name: 'sharing: a link for anybody is made, shown once, listed and ended', at: '/at/projects/boathouse?share=node:boathouse', on: desktop,
    async run(page) {
      await dialog(page).getByRole('button', { name: 'Make a link' }).click();
      await dialog(page).getByText('nbk link /projects/boathouse').waitFor();
      await dialog(page).getByRole('textbox', { name: 'What it is for' }).fill('For the press');
      await dialog(page).getByRole('button', { name: 'Make the link' }).click();
      await dialog(page).getByText(/\/open\/link_/).waitFor();
      await dialog(page).getByRole('button', { name: 'Done' }).click();
      const mine = dialog(page).getByText('For the press', { exact: true });
      await mine.waitFor();
      same(await dialog(page).getByText(/link_/).count(), 0, 'the key, a second time');
      await mine.click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'End it' }).click();
      await mine.waitFor({ state: 'detached' });
    },
  },
  {
    name: 'sharing: a folder that is closed while it is open says so, and does not look empty', at: '/at/projects/boathouse?me=lee', on: desktop,
    async run(page) {
      await heading(page, 'boathouse');
      await page.locator('[role=row]').nth(1).waitFor();
      await other(page, 'dana', 'limit', { ref: 'node:boathouse', on: true });
      await page.getByText('You cannot open boathouse').waitFor();
      same(await page.getByText(/^Nothing in/).count(), 0, 'words that say it is empty');
      await other(page, 'dana', 'limit', { ref: 'node:boathouse', on: false });
      await page.locator('[role=row]').nth(1).waitFor();
    },
  },
  {
    name: 'sharing: cannot be changed without a connection, or without Admin', at: '/at/projects/boathouse?share=node:boathouse', on: desktop,
    async run(page) {
      await page.getByRole('searchbox', { name: 'Add or find someone' }).waitFor();
      await plug(page, false);
      await page.getByRole('searchbox', { name: 'Add or find someone' }).waitFor({ state: 'detached' });
      await page.goto(new URL('/at/projects/boathouse?share=node:boathouse&me=lee', page.url()).href);
      await dialog(page).getByText('Who can open boathouse').waitFor();
      await dialog(page).getByRole('button', { name: 'Ask for Write' }).click();
      const asked = await other(page, 'dana', 'get_access', { ref: 'node:boathouse' }) as { asked: { user: { id: string }; level: string }[] };
      same(asked.asked.map((one) => [one.user.id, one.level]), [['lee', 'write']], 'who asked');
    },
  },
  {
    name: 'sharing: editing on a phone stays in one sheet and Back keeps the filter', at: '/at/projects/api?share=node:api', on: phone,
    async run(page) {
      const find = dialog(page).getByRole('searchbox');
      await find.fill('Le');
      await dialog(page).getByText('Lee', { exact: true }).click();
      same(await dialog(page).count(), 1, 'sheets');
      await find.waitFor({ state: 'hidden' });
      await dialog(page).getByRole('radio', { name: /Write/ }).waitFor();
      await dialog(page).getByRole('button', { name: 'Back', exact: true }).click();
      same(await find.inputValue(), 'Le', 'filter');
      await dialog(page).getByText('Lee', { exact: true }).waitFor();
    },
  },
  {
    name: 'sharing: on a phone it closes with a swipe', at: '/at/projects/api?share=node:api', on: phone,
    async run(page) {
      await dialog(page).waitFor();
      await page.waitForTimeout(450);
      const box = await boxOf(page, '[role=dialog]');
      await touch(page, 195, box.y + 30, { dy: 220 });
      await dialog(page).waitFor({ state: 'detached' });
    },
  },
  {
    name: 'actions: one from a manifest gets a form, and says what is missing', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('launch')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Add event' }).click();
      await dialog(page).getByRole('button', { name: 'Add event' }).click();
      await dialog(page).getByText('Title is needed').waitFor();
      await dialog(page).getByRole('textbox', { name: 'Title' }).fill('Regatta');
      await dialog(page).getByRole('textbox', { name: /^Starts/ }).fill('2026-12-31');
      await dialog(page).getByRole('button', { name: 'Add event' }).click();
      await page.getByText('Add event: Regatta').waitFor();
      await page.goto(new URL('/apps/calendar', page.url()).href);
      await page.getByRole('button', { name: /^Launch call/ }).first().waitFor();
    },
  },
  {
    name: 'links: from an app they lead to the server, and the sheet of the phone gets them', at: '/at/projects/api?app', on: desktop,
    async run(page) {
      // All checks share one clipboard, so this has its own.
      await page.evaluate(() => Object.defineProperty(navigator, 'clipboard', { value: { writeText: async (text: string) => { Object.assign(window, { copied: text }); } } }));
      const pick = async (item: string) => { await page.locator(row('README.md')).click({ button: 'right' }); await page.getByRole('menuitem', { name: item }).click(); };
      await pick('Copy link');
      await page.getByText(/^Link copied/).waitFor();
      same(await page.evaluate(() => (window as unknown as { copied: string }).copied), 'https://files.example.org/node/readme', 'copied');
      await pick('Send link');
      await page.waitForFunction(() => 'sent' in window);
      same(await page.evaluate(() => (window as unknown as { sent: unknown }).sent), { text: 'README.md', url: 'https://files.example.org/node/readme' }, 'sent');
    },
  },
  {
    name: 'links: are copied where a browser has no clipboard, as without encryption', at: '/at/projects/api', on: desktop, alone: true,
    async run(page) {
      const address = new URL('/node/readme', page.url()).href;
      await page.evaluate(() => Object.defineProperty(navigator, 'clipboard', { value: undefined }));
      await page.locator(row('README.md')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Copy link' }).click();
      await page.getByText(/^Link copied/).waitFor();
      await page.keyboard.press('ControlOrMeta+k');
      await page.keyboard.press('ControlOrMeta+v');
      same(await page.getByRole('dialog').getByRole('combobox').inputValue(), address, 'pasted');
      await page.keyboard.press('Escape');
      // If that does not work either, it says so.
      await page.evaluate(() => { document.execCommand = () => false; });
      await page.locator(row('README.md')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Copy link' }).click();
      await page.getByText('This browser does not let us copy it').waitFor();
    },
  },
  {
    name: 'back: a finger from the edge of a phone goes back, and pulls no row', at: '/at/projects/api', on: phone,
    async run(page) {
      const { y } = await boxOf(page, row('contracts'));
      await touch(page, 8, y + 20, { dx: 180 });
      await page.waitForTimeout(150);
      same(await dialog(page).count(), 0, 'dialogs');
      await touch(page, 60, y + 20, { dx: 180 });
      await dialog(page).waitFor();
    },
  },
  {
    name: 'back: nothing moves a second time after a finger has moved the page', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.evaluate(() => {
        const real = document.startViewTransition.bind(document);
        Object.assign(window, { moves: 0 });
        // A page may crossfade, but rows and pictures must not move into the title.
        document.startViewTransition = ((change: () => void) => {
          if (document.querySelector('[style*="view-transition-name"]')) throw new Error('shared transition on navigation');
          (window as unknown as { moves: number }).moves += 1;
          return real(change);
        }) as typeof document.startViewTransition;
      });
      const moves = () => page.evaluate(() => (window as unknown as { moves: number }).moves);
      const into = async () => { await page.locator(row('contracts')).dblclick(); await heading(page, 'contracts'); };
      await into();
      same(await moves(), 1, 'going in');
      await page.goBack();
      await heading(page, 'api');
      same(await moves(), 2, 'the browser going back');
      await into();
      await page.evaluate(() => (window as unknown as { backStill: () => Promise<void> }).backStill());
      same([await page.getByRole('heading', { name: 'api', level: 1, exact: true }).count(), await moves()], [1, 3], 'going back still');
      // What Safari does after its own swipe.
      await into();
      await page.evaluate(() => { history.replaceState(null, '', '/at/projects/api'); dispatchEvent(new PopStateEvent('popstate', { hasUAVisualTransition: true })); });
      await heading(page, 'api');
      same(await moves(), 4, 'after the swipe of a browser');
    },
  },
  {
    name: 'command bar: finds a file, and what can be done here', at: '/at/projects/api', on: desktop,
    async run(page) {
      await page.locator(row('README.md')).waitFor();
      await page.keyboard.press(process.platform === 'darwin' ? 'Meta+K' : 'Control+K');
      await page.keyboard.type('budget');
      await page.getByRole('option', { name: /budget\.md/ }).waitFor();
      await page.keyboard.press('Enter');
      await heading(page, 'budget.md');
      // Enter right after the last letter opens what was meant, and not what
      // was found one letter earlier.
      await page.keyboard.press(process.platform === 'darwin' ? 'Meta+K' : 'Control+K');
      await page.getByRole('combobox', { name: 'Search, or do something' }).evaluate((el: HTMLInputElement) => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(el, 'handbook');
        el.dispatchEvent(new InputEvent('input', { bubbles: true }));
        el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
      });
      await heading(page, 'handbook.md');
    },
  },
  {
    name: 'notices: say who, lead there, and stop counting once seen', at: '/notices', on: desktop,
    async run(page) {
      const place = page.locator('.nb-you').getByRole('link', { name: /^Notices/ });
      same(await place.getAttribute('aria-label'), 'Notices, 3 new', 'count');
      await page.getByText('wants access to boathouse, 10 times').dblclick();
      // Whoever is asked wants to answer, so sharing opens.
      await dialog(page).getByText('Share boathouse').waitFor();
      await page.keyboard.press('Escape');
      await page.goBack();
      await page.waitForFunction(() => document.querySelector('.nb-you-bell .nb-count')?.textContent === '2');
      await page.getByRole('button', { name: 'Mark all as seen' }).click();
      await page.getByRole('button', { name: 'Mark all as seen' }).waitFor({ state: 'detached' });
      await page.locator('[role=option], [role=row]').filter({ hasText: 'mentioned you' }).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Nothing from launch brief.md' }).click();
      await page.getByRole('button', { name: 'What you hear about' }).click();
      await dialog(page).getByText('launch brief.md').waitFor();
      await dialog(page).getByRole('button', { name: 'For an hour' }).click();
      await page.getByText('Quiet until 11:40. New ones wait here.').waitFor();
    },
  },
  {
    name: 'nothing moves with reduced motion', at: '/at', on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      await page.locator(row('projects')).dblclick();
      await heading(page, 'projects');
      same(await page.evaluate(() => document.getAnimations().length), 0, 'animations');
    },
  },
  ...['/at/projects/api', '/at/projects/api?share=node:api', '/shared?me=claude', '/apps/calendar'].map((at): Check => ({
    name: `fits a small phone: ${at}`, at, on: { ...phone, viewport: { width: 320, height: 568 } },
    async run(page) {
      await page.waitForTimeout(200);
      same(await page.evaluate(() => document.documentElement.scrollWidth), 320, 'width');
    },
  })),
  {
    name: 'installed: opens without any connection, on a page that was never open', at: '/at/projects', on: desktop, alone: true,
    async run(page) {
      await page.evaluate(() => navigator.serviceWorker.ready);
      await page.waitForFunction(() => navigator.serviceWorker.controller !== null);
      await page.context().setOffline(true);
      await page.goto(new URL('/apps/calendar', page.url()).href);
      await page.getByRole('button', { name: /^Launch call/ }).first().waitFor();
      await page.context().setOffline(false);
    },
  },
  {
    name: '50,000 files as rows, scrolling', at: '/at/photos/archive?as=rows', on: { ...desktop, deviceScaleFactor: 2 }, alone: true,
    async run(page) {
      await page.locator('[role=rowgroup] [role=row]').first().waitFor();
      await page.mouse.move(700, 500);
      const { typical, slow, frames } = await scrollFrames(page);
      const far = await page.locator('.nb-scroll').evaluate((el) => el.scrollTop);
      must(far > 5000, `it only scrolled ${far} pixels`);
      const drawn = await page.locator('[role=rowgroup] [role=row]').count();
      must(drawn > 0 && drawn < 120, `${drawn} rows are drawn`);
      return `${drawn} drawn, ${frames} frames, ${typical} ms typical, ${slow} ms slowest 1%`;
    },
  },
];

// One in a line, so that two people who add one do not meet here.
const ALL = [
  CHECKS,
  ENTER,
  ALONE,
  WAY_BACK,
  QUICK,
  SEARCH,
  CALENDAR,
  FILE,
  ENV,
  LOG,
  SETTINGS,
  EMBED,
  MAIL,
  NOTES,
  CHAT,
  CALLS,
  CODE_CHECKS,
  TABLE,
  FORM,
  DOMAIN,
  AUTOMATION,
  VAULT,
  USER,
  SIGN_IN,
  COLORS,
  CUSTOMIZE,
  SIDE,
  BROKEN,
  FRAME,
];
await runChecks(ALL.flat(), await start((to) => to.slice(1), { mode: 'made-up' }));
