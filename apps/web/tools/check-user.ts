// The page of an avatar, whether a person comes in to it, an AI, or both.

import { type Check, desktop, menu, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const wire = <T>(page: Page, op: string, input: unknown) => page.evaluate(([what, sent]) => (window as unknown as { wire: { run: (op: string, input: unknown) => Promise<never> } }).wire.run(String(what), sent), [op, input] as const) as Promise<T>;
/** The map is there for whoever wants it. */
const showMap = (page: Page) => page.getByRole('button', { name: 'Open or close folders on a map' }).click();
const map = (page: Page, of: string) => page.getByRole('tree', { name: `What ${of} can reach` });
const lit = (page: Page, of: string) => map(page, of).locator('[data-lit]').evaluateAll((all) => all.map((one) => one.getAttribute('data-id')).toSorted());
type Connection = { id: string; name: string; on: boolean; limits: { level: string; only: string[] | null } };
const connection = async (page: Page, name: string) => (await wire<Connection[]>(page, 'connections', {})).find((one) => one.name === name);

export const USER: Check[] = [
  {
    name: 'user: Open in the account folder follows the selected conversation', at: '/node/dana?me=dana', on: desktop,
    async run(page) {
      // Starting by ref leaves both the account and its path in the cache.
      await page.getByText('Open folder', { exact: true }).click();
      const messages = page.getByRole('row').filter({ hasText: 'Messages' });
      await messages.click();
      await page.keyboard.press('ArrowRight');
      await page.getByRole('row').filter({ hasText: 'Sam, Lee' }).click();
      await page.locator('.nb-panel').getByRole('button', { name: 'Open', exact: true }).click();
      await page.getByText('What do we give Milo when he retires?').waitFor();
      await page.goBack();
      await messages.waitFor();
      await page.goBack();
      await page.getByText('Open folder', { exact: true }).waitFor();
    },
  },
  {
    name: 'user: the page begins with what you can open, in words, and unfolds', at: '/at/avatars/dana?me=dana', on: phone,
    async run(page) {
      const list = page.getByRole('list', { name: 'What you can open' });
      await list.waitFor();
      const lines = async () => (await list.locator(':scope > [role=listitem]').allInnerTexts()).map((one) => one.replace(/\s*\n\s*/g, ' | '));
      same(await lines(), ['Your own folder | It belongs to you | Admin', 'Tidewater | Everything in it | Admin', 'claude | in avatars | Shared with you here | Admin'], 'the list');
      same(await page.locator('.usr-map').count(), 0, 'maps');
      await list.getByRole('button', { name: /^Tidewater/ }).tap();
      const inside = list.getByRole('list', { name: 'In Tidewater' });
      await inside.getByRole('button', { name: /^legal/ }).waitFor();
      must((await inside.getByRole('button', { name: /^projects/ }).innerText()).includes('From Tidewater'), 'it does not say where it comes from');
      // Its own arrow turned, and not those of the folders in it.
      await page.waitForFunction(() => { const [first] = document.querySelectorAll('.nb-row[data-open] > .nb-row-line > .nb-row-turn'); return first && getComputedStyle(first).rotate === '180deg'; });
      same(await inside.locator('.nb-row-turn').evaluateAll((all) => all.filter((one) => getComputedStyle(one).rotate !== 'none').length), 0, 'arrows of folders that are closed');
      // And further, however deep.
      await inside.getByRole('button', { name: /^projects/ }).tap();
      await inside.getByRole('list', { name: 'In projects' }).getByRole('button', { name: /^api/ }).waitFor();
      await page.getByRole('button', { name: 'Connect an AI' }).tap();
      await page.getByRole('dialog').waitFor();
    },
  },
  {
    name: 'user: the list says what an avatar cannot open, and leads to who decides', at: '/at/avatars/claude?me=dana', on: desktop,
    async run(page) {
      const list = page.getByRole('list', { name: 'What Claude can open' });
      const api = list.getByRole('button', { name: /^api/ });
      must(/in projects.*Shared with Claude here, until 31 Dec/s.test(await api.innerText()), await api.innerText());
      await api.click();
      const inside = list.getByRole('list', { name: 'In api' });
      must(/From api, until 31 Dec/.test(await inside.getByText('README.md').locator('xpath=ancestor::*[@role="listitem"][1]').innerText()), 'README.md does not say where it comes from');
      await page.getByText('Everything else is closed to it.').waitFor();
      // Taken away somewhere else, and gone here.
      await wire(page, 'unshare', { ref: 'node:crew', user: 'claude' });
      await list.getByRole('button', { name: /^crew/ }).waitFor({ state: 'detached' });
      await list.getByRole('button', { name: 'More for api' }).first().click();
      await page.getByRole('menuitem', { name: 'Who can open it' }).click();
      await page.getByRole('dialog').getByText('Claude').first().waitFor();
    },
  },
  {
    name: 'user: an AI can do what you can, a key less, and the address remembers which', at: '/at/avatars/sam', on: desktop,
    async run(page) {
      await page.getByText('Claude on my laptop can do everything you can').waitFor();
      same(await page.getByRole('list', { name: 'What Claude on my laptop can open' }).count(), 0, 'lists of its own');
      same(await page.getByRole('button', { name: 'Open or close folders on a map' }).count(), 0, 'maps');
      await page.getByRole('button', { name: /Editor at work/ }).first().click();
      await page.getByText('Editor at work can open and change projects/api').waitFor();
      same((await page.getByRole('list', { name: 'What Editor at work can open' }).innerText()).replace(/\s*\n\s*/g, ' | ').trim(), 'api | Chosen for Editor at work | Write', 'the list');
      await showMap(page);
      same(await lit(page, 'Editor at work'), ['api', 'code', 'contracts', 'interviews', 'launch'], 'lit');
      await page.reload();
      await showMap(page);
      await map(page, 'Editor at work').waitFor();
      // The map is one stop, and the arrow keys walk through it.
      await map(page, 'Editor at work').getByRole('treeitem').first().focus();
      for (const key of ['ArrowRight', 'ArrowDown', 'ArrowLeft']) await page.keyboard.press(key);
      same(await page.evaluate(() => document.activeElement?.getAttribute('data-id')), 'sam', 'after three arrows');
    },
  },
  {
    name: 'user: a folder is closed to one key on the map, and undo opens it again', at: '/at/avatars/sam?through=frame', on: desktop,
    async run(page) {
      await showMap(page);
      const tree = map(page, 'photo frame');
      await tree.getByRole('treeitem', { name: /^taxes/ }).click();
      same(await menu(page), ['Open', 'Close it to photo frame', 'Who can open it'], 'menu');
      await tree.getByRole('treeitem', { name: /^taxes/ }).click();
      await page.getByRole('menuitem', { name: 'Close it to photo frame' }).click();
      await tree.locator('[data-id=taxes]:not([data-lit])').waitFor();
      must((await lit(page, 'photo frame')).includes('scans'), 'the folder beside it is closed too');
      const only = (await connection(page, 'photo frame'))?.limits.only ?? [];
      must(!only.includes('taxes') && !only.includes('sam') && !only.includes('top') && only.includes('scans') && only.includes('photos'), `it may use ${only.join(', ')}`);
      await page.getByRole('button', { name: 'Undo', exact: true }).click();
      await tree.locator('[data-id=taxes][data-lit]').waitFor();
    },
  },
  {
    name: 'user: a key for one folder is opened to everything, and undo closes it again', at: '/at/avatars/sam?through=editor', on: desktop,
    async run(page) {
      const says = (what: string) => page.locator('.nb-main').getByText(`Editor at work can open and change ${what}`).first().waitFor();
      await says('projects/api');
      await page.locator('.nb-main').getByRole('button', { name: 'Change', exact: true }).click();
      const dialog = page.getByRole('dialog', { name: 'What it can reach' });
      await dialog.getByRole('treeitem', { name: /^Tidewater/ }).click();
      await dialog.getByRole('button', { name: 'Save' }).click();
      await says('everything you can');
      same((await connection(page, 'Editor at work'))?.limits.only, null, 'what the server keeps');
      await page.getByRole('button', { name: 'Undo', exact: true }).click();
      await says('projects/api');
    },
  },
  {
    name: 'user: an AI is cut off, and comes back', at: '/at/avatars/sam?through=laptop', on: desktop,
    async run(page) {
      await page.locator('.nb-main').getByRole('button', { name: 'Cut off', exact: true }).first().click();
      await page.getByText('is cut off, and can reach nothing').waitFor();
      await page.locator('.nb-main').getByRole('button', { name: 'Let it back in' }).click();
      await page.getByText('Claude on my laptop can do everything you can').waitFor();
    },
  },
  {
    name: 'user: an AI moves to another avatar, and the one it left has none', at: '/at/avatars/sam', on: desktop,
    async run(page) {
      const ways = page.getByRole('list', { name: 'Ways in' });
      await ways.getByText('You sign in here').waitFor();
      await ways.getByText(/^Claude on my laptop/).waitFor();
      await page.getByRole('button', { name: 'More for An AI, over MCP' }).click();
      same(await menu(page), ['Connect another AI', 'Move to another avatar', 'Take off'], 'menu');
      await page.getByRole('button', { name: 'More for An AI, over MCP' }).click();
      await page.getByRole('menuitem', { name: 'Move to another avatar' }).click();
      const move = page.getByRole('dialog', { name: 'Move Claude on my laptop' });
      await move.getByText('Make one first.').waitFor();
      await move.getByRole('button', { name: 'Make an avatar' }).click();
      await page.getByRole('dialog', { name: 'Make an avatar' }).getByRole('textbox', { name: 'Name' }).fill('Helper');
      await page.getByRole('dialog', { name: 'Make an avatar' }).getByRole('button', { name: 'Make it' }).click();
      await move.getByText('it works as Helper').waitFor();
      await move.getByRole('button', { name: 'Move it' }).click();
      await page.getByText('Claude on my laptop is Helper now').waitFor();
      await ways.getByText('Nothing is connected').waitFor();
    },
  },
  {
    name: 'user: taking yourself off says what it means, and does nothing before that', at: '/at/avatars/sam', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'More for A person' }).click();
      await page.getByRole('menuitem', { name: 'Take off' }).click();
      const dialog = page.getByRole('dialog', { name: 'Take yourself off Sam' });
      await dialog.getByText('only an Admin can let somebody in again').waitFor();
      await dialog.getByText('this one as well').waitFor();
      await dialog.getByRole('button', { name: 'Cancel' }).click();
      await page.getByRole('list', { name: 'Ways in' }).getByText('You sign in here').waitFor();
    },
  },
  {
    name: 'user: a morning is undone from a moment on, and put back', at: '/at/avatars/sam?through=laptop', on: desktop,
    async run(page) {
      await page.getByRole('slider', { name: 'Undo back to' }).focus();
      await page.getByRole('button', { name: 'Undo all since 8:52' }).waitFor();
      // An hour later, so what came first stays.
      for (let i = 0; i < 61; i++) await page.keyboard.press('ArrowRight');
      await page.getByRole('button', { name: 'Undo all since 9:53' }).click();
      await page.getByText('10 changes undone, back to 9:53').waitFor();
      await page.getByRole('button', { name: 'Put it all back' }).click();
      await page.getByText('21 changes today').waitFor();
      await page.keyboard.press('Home');
    },
  },
  {
    name: 'user: a key for one folder is shown once, and reaches nothing else', at: '/at/avatars/sam', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Connect an AI' }).click();
      const dialog = page.getByRole('dialog');
      await dialog.getByText(/\/mcp$/).waitFor();
      await dialog.getByText('Claude on my laptop is connected now.').waitFor();
      await dialog.getByRole('button', { name: 'A key for a script' }).click();
      await dialog.getByRole('textbox', { name: 'Name' }).fill('backup script');
      await dialog.getByRole('button', { name: 'Make the key' }).click();
      await dialog.getByText('Choose at least one folder below').waitFor();
      await dialog.getByRole('treeitem', { name: /^photos/ }).click();
      await dialog.getByText('It can open photos.').waitFor();
      await dialog.getByRole('button', { name: 'Make the key' }).click();
      await dialog.getByText(/^nbk_/).waitFor();
      await dialog.getByRole('button', { name: 'Done' }).click();
      await page.getByRole('button', { name: /^Key backup script/ }).click();
      await showMap(page);
      same(await lit(page, 'backup script'), ['archive', 'photos', 'summer'], 'lit');
      await page.getByText('It has not opened anything yet.').waitFor();
    },
  },
  {
    name: 'user: an avatar says who gets into a folder through it, and can be turned off', at: '/at/avatars/claude?me=dana', on: desktop,
    async run(page) {
      await page.getByText('Lee is kept out of contracts, and can get in through Claude.').waitFor();
      await page.getByText('You and Lee look after it, and can see what it sees.').waitFor();
      await page.getByRole('button', { name: 'Turn Claude off' }).click();
      await page.getByText('Claude is turned off, and can reach nothing').waitFor();
      same(await page.getByRole('list', { name: 'What Claude can open' }).count(), 0, 'lists of what it can open');
      await page.getByRole('button', { name: 'Turn Claude on' }).click();
      await page.getByRole('list', { name: 'What Claude can open' }).getByRole('button', { name: /^api/ }).waitFor();
    },
  },
  {
    name: 'user: who looks after an avatar cuts it off without managing them all, and can take it back', at: '/at/avatars/claude?me=lee', on: desktop,
    async run(page) {
      const cut = page.getByRole('button', { name: 'Cut off Claude' });
      await cut.waitFor();
      same(await page.getByRole('button', { name: 'Turn Claude off' }).count(), 0, 'a button the server would refuse');
      await cut.click();
      await page.getByText('Nothing works as Claude any more').waitFor();
      await cut.waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Undo', exact: true }).click();
      await cut.waitFor();
    },
  },
  {
    name: 'user: removing somebody says first what will happen, and can be taken back', at: '/at/avatars/lee?me=dana', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Remove Lee' }).click();
      const dialog = page.getByRole('dialog', { name: 'Remove Lee' });
      const go = dialog.getByRole('button', { name: 'Remove Lee' });
      must(await go.isDisabled(), 'it can be done before anybody was picked');
      await dialog.getByRole('button', { name: 'Who gets their things' }).click();
      await page.getByRole('option', { name: /Sam/ }).waitFor();
      same(await page.getByRole('option', { name: /Lee/ }).count(), 0, 'who it cannot go to');
      await page.getByRole('option', { name: /Sam/ }).click();
      await dialog.getByText('Sam gets', { exact: true }).waitFor();
      await dialog.getByText('Cut off', { exact: true }).waitFor();
      await go.click();
      await page.getByText('Lee is gone', { exact: true }).waitFor();
      await page.getByRole('heading', { name: 'avatars', level: 1, exact: true }).waitFor();
      await page.locator('[role=row]:has(b:text-is("sam"))').waitFor();
      same(await page.locator('[role=row]:has(b:text-is("lee"))').count(), 0, 'Lee in the list');
      await page.getByRole('button', { name: 'Undo' }).click();
      await page.locator('[role=row]:has(b:text-is("lee"))').waitFor();
    },
  },
  {
    name: 'user: the time zone follows the device until somebody chooses one, and goes back to it', at: '/at/avatars/sam', on: { ...desktop, timezoneId: 'Europe/Berlin' },
    async run(page) {
      const field = page.getByRole('button', { name: /^Like your device|^Time zone/ });
      same(await field.innerText(), 'Like your device: Berlin, Europe', 'at first');
      await field.click();
      await page.keyboard.type('new york');
      await page.getByRole('option', { name: 'New York, America' }).click();
      await page.getByText('Your time zone is New York, America').waitFor();
      await page.waitForFunction(() => [...document.querySelectorAll('button')].some((one) => one.textContent?.trim() === 'New York, America'));
      await page.getByRole('button', { name: 'Undo', exact: true }).click();
      await page.getByText('Like your device: Berlin, Europe').waitFor();
    },
  },
  {
    name: 'user: on a phone, nothing of where access comes from is cut off', at: '/at/avatars/claude?me=dana', on: phone,
    async run(page) {
      const list = page.getByRole('list', { name: 'What Claude can open' });
      await list.getByText('Shared with Claude here, until 31 Dec').waitFor();
      same(await list.locator('.nb-row-words small').evaluateAll((all) => all.filter((one) => one.scrollWidth > one.clientWidth + 1).map((one) => one.textContent)), [], 'what is cut off');
    },
  },
  {
    name: 'user: who manages avatars sees the page and not the files', at: '/at/avatars/lee?me=dana', on: desktop,
    async run(page) {
      await page.getByText('You see this because you manage avatars.').waitFor();
      await page.getByRole('list', { name: 'What Lee can open' }).getByText('Everything in it, except projects/api/contracts and legal').waitFor();
      same(await page.getByRole('link', { name: 'Open folder' }).count(), 0, 'links to the files');
      await page.getByRole('button', { name: 'Remove Lee' }).click();
      must(await page.getByRole('dialog').getByRole('button', { name: 'Remove Lee' }).isDisabled(), 'Lee can be removed without saying who gets the folder');
    },
  },
  {
    name: 'user: anyone else sees who Lee is and what they share, and no more', at: '/at/avatars/lee', on: desktop,
    async run(page) {
      await page.getByRole('heading', { name: 'What you both have' }).waitFor();
      await page.getByText('Lee can change it').first().waitFor();
      const text = await page.locator('.nb-main').innerText();
      must(!/Mail helper|Studio PC|Undo all/.test(text), 'it tells about their AIs or devices');
      await page.getByRole('link', { name: /^photos/ }).click();
      await page.getByRole('heading', { name: 'photos', level: 1 }).waitFor();
    },
  },
  {
    name: 'user: nothing can be cut off without a connection, and the page says so', at: '/at/avatars/sam?through=laptop', on: desktop,
    async run(page) {
      await page.getByText('Claude on my laptop can do everything you can').waitFor();
      await page.evaluate(() => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(false));
      await page.getByText('No connection.').waitFor();
      must(await page.getByRole('button', { name: /Cut off|Needs a connection/ }).first().isDisabled(), 'it can be pressed');
    },
  },
  {
    name: 'user: on a phone the round button still says what it does', at: '/at/avatars/sam', on: phone,
    async run(page) {
      await page.getByRole('button', { name: 'Connect an AI', exact: true }).tap();
      await page.getByRole('dialog').getByRole('button', { name: 'A key for a script' }).tap();
      await page.getByRole('dialog').getByRole('treeitem', { name: /^photos/ }).tap();
      await page.getByText('It can open photos.').waitFor();
    },
  },
  ...['/at/avatars/sam', '/at/avatars/claude?me=dana', '/at/avatars/lee?me=dana', '/at/avatars/lee', '/at/avatars/sam?through=laptop&opened'].map((at): Check => ({
    name: `fits a small phone: ${at}`, at, on: { ...phone, viewport: { width: 320, height: 568 } },
    async run(page) {
      await page.waitForTimeout(400);
      same(await page.evaluate(() => document.documentElement.scrollWidth), 320, 'width');
    },
  })),
];
