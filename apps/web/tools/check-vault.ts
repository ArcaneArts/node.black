// The page of a vault. `check-server-vault.ts` has the same on a real server, with
// several people and devices.

import { type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const still = { reducedMotion: 'reduce' } as const;
const TEAM = '/at/projects/Team';
const row = (page: Page, name: string) => page.locator('[role=row]', { hasText: name }).first();
const dialog = (page: Page) => page.getByRole('dialog');
const everything = async (page: Page) => (await page.locator('body').innerText()).replace(/\s+/g, ' ');

/** All checks share one clipboard, so each has its own here. */
const clipboard = (page: Page) => page.evaluate(() => {
  const taken: string[] = [];
  Object.assign(window, { taken });
  Object.defineProperty(navigator, 'clipboard', { value: { writeText: async (text: string) => { taken.push(text); } } });
});
const taken = (page: Page) => page.evaluate(() => (window as unknown as { taken: string[] }).taken);

const unlock = async (page: Page) => {
  await page.getByRole('button', { name: 'Open it' }).click();
  await dialog(page).getByRole('button', { name: 'Use a passkey' }).click();
  await dialog(page).waitFor({ state: 'detached' });
};
const SEEN = ['Harbor office', 'Bank of the bay', 'crew@tidewater.example', 'Boats', 'DATABASE_URL', 'Booking service', '3 variables'];
const SECRET = 'correct-horse-battery-staple';

export const VAULT: Check[] = [
  {
    name: 'vault: a locked one shows its name and nothing else, and changing one\'s mind leaves it locked', at: TEAM, on: { ...desktop, ...still },
    async run(page) {
      await page.getByText('Team is locked').waitFor();
      const says = await everything(page);
      for (const one of [...SEEN, SECRET]) must(!says.includes(one), `it says ${one}`);
      await page.getByRole('button', { name: 'Open it' }).click();
      await dialog(page).getByRole('button', { name: 'Close' }).click();
      await page.getByText('Team is locked').waitFor();
      // Nor does the menu offer anything that is inside.
      await page.getByRole('button', { name: 'More' }).first().click();
      const menu = (await page.getByRole('menu').innerText());
      for (const one of ['Export', 'Lock it now', 'How it asks']) must(!menu.includes(one), `the menu has ${one}`);
    },
  },
  {
    name: 'vault: opens, finds by what is seen, shows and copies what is hidden', at: TEAM, on: { ...desktop, ...still },
    async run(page) {
      await unlock(page);
      await row(page, 'Harbor office').waitFor();
      const before = await everything(page);
      for (const one of SEEN.filter((it) => it !== 'DATABASE_URL')) must(before.includes(one), `it does not say ${one}`);
      const find = page.getByRole('searchbox', { name: 'Find an entry' });
      await find.fill('crew@');
      same(await page.locator('[role=row]').count(), 1, 'found by the user name');
      await find.fill(SECRET);
      await page.getByText('Nothing fits').waitFor();
      await find.fill('');
      await row(page, 'Harbor office').click();
      await page.getByRole('button', { name: 'Show Password' }).waitFor();
      must(!(await everything(page)).includes(SECRET), 'the password is in sight');
      await page.getByRole('button', { name: 'Show Password' }).click();
      await page.getByText(SECRET).waitFor();
      await page.getByRole('button', { name: 'Show Code' }).click();
      await page.getByRole('timer').waitFor();
      await clipboard(page);
      await page.getByRole('button', { name: 'Copy User name', exact: true }).click();
      await page.getByRole('button', { name: 'Copy Gate', exact: true }).click();
      await page.getByText('Gate copied. The clipboard forgets it in a minute.').waitFor();
      same(await taken(page), ['crew@tidewater.example', '4071'], 'copied');
    },
  },
  {
    name: 'vault: locks by itself after its time, whatever is open', at: TEAM, on: { ...desktop, ...still },
    async run(page) {
      await page.clock.install();
      await unlock(page);
      await row(page, 'Harbor office').click();
      await page.getByRole('button', { name: 'Show Password' }).click();
      await page.getByText(SECRET).waitFor();
      await page.clock.runFor(31_000);
      await page.getByText(SECRET).waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Change', exact: true }).click();
      const title = dialog(page).getByRole('textbox', { name: 'Title' });
      await title.fill('Harbor office, new');
      await page.clock.runFor(31_000);
      await dialog(page).getByText('The vault is locked').waitFor();
      await page.clock.resume();
      const says = `${await everything(page)} ${await page.evaluate(() => [...document.querySelectorAll('input, textarea')].map((one) => (one as HTMLInputElement).value).join(' '))}`;
      for (const one of [...SEEN, SECRET, 'Harbor office, new']) must(!says.includes(one), `it still says ${one}`);
      // What was typed is still there afterwards, and can be saved.
      await dialog(page).getByRole('button', { name: 'Open it' }).click();
      await page.getByRole('button', { name: 'Use a passkey' }).click();
      same(await title.inputValue(), 'Harbor office, new', 'the title');
      await dialog(page).getByRole('button', { name: 'Save' }).click();
      await page.getByText('Harbor office, new changed').waitFor();
    },
  },
  {
    name: 'vault: covers itself when nobody looks, and is still open after', at: TEAM, on: { ...phone, ...still },
    async run(page) {
      await unlock(page);
      await row(page, 'Harbor office').waitFor();
      // A phone takes its picture of the app after this, and before it says that
      // the page is hidden.
      await page.evaluate(() => window.dispatchEvent(new Event('blur')));
      await row(page, 'Harbor office').waitFor({ state: 'detached' });
      const says = await everything(page);
      for (const one of SEEN) must(!says.includes(one), `the picture has ${one}`);
      await page.evaluate(() => window.dispatchEvent(new Event('focus')));
      await row(page, 'Harbor office').waitFor();
    },
  },
  {
    name: 'vault: adding, changing, an earlier version, and undo', at: TEAM, on: { ...desktop, ...still },
    async run(page) {
      await unlock(page);
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await page.getByRole('menuitem', { name: 'Sign-in' }).click();
      await dialog(page).getByRole('textbox', { name: 'Title' }).fill('Crane');
      await dialog(page).getByRole('textbox', { name: 'User name' }).fill('sam');
      await dialog(page).getByRole('button', { name: 'Make one' }).click();
      const first = await dialog(page).getByRole('textbox', { name: 'Password' }).inputValue();
      must(first.length === 20, `it made ${first.length} letters`);
      await dialog(page).getByRole('textbox', { name: 'Authenticator code' }).fill('not a secret!');
      await dialog(page).getByRole('button', { name: 'Add it' }).click();
      await dialog(page).getByText('only the letters A to Z').waitFor();
      await dialog(page).getByRole('textbox', { name: 'Authenticator code' }).fill('');
      await dialog(page).getByRole('button', { name: 'Add it' }).click();
      await page.getByText('Crane added').waitFor();
      await row(page, 'Crane').click();
      await page.getByRole('button', { name: 'Change', exact: true }).click();
      await dialog(page).getByRole('textbox', { name: 'Password' }).fill('another one');
      await dialog(page).getByRole('textbox', { name: 'Another field' }).fill('PIN');
      await dialog(page).getByRole('textbox', { name: 'What is in it' }).fill('9041');
      await dialog(page).getByRole('button', { name: 'Save' }).click();
      await page.getByText('Crane changed').waitFor();
      await page.getByRole('button', { name: '1 earlier version' }).click();
      await dialog(page).getByRole('button', { name: 'Show Password' }).click();
      await dialog(page).getByText(first).waitFor();
      await dialog(page).getByRole('button', { name: 'Bring back' }).click();
      await page.getByText('Crane is what it was').waitFor();
      await page.getByRole('button', { name: 'Show Password' }).click();
      await page.getByText(first).waitFor();
      same(await page.getByRole('button', { name: 'Show PIN' }).count(), 0, 'fields that came later');
      await page.getByRole('button', { name: 'Remove', exact: true }).click();
      await row(page, 'Crane').waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Undo' }).click();
      await row(page, 'Crane').waitFor();
    },
  },
  {
    name: 'vault: one with only variables opens without asking, until something else is put in', at: '/at/projects/Booking%20server', on: { ...desktop, ...still },
    async run(page) {
      await page.getByRole('button', { name: 'Copy DATABASE_URL', exact: true }).waitFor();
      await clipboard(page);
      await page.getByRole('checkbox', { name: 'Pick PORT' }).check();
      await page.getByRole('checkbox', { name: 'Pick LOG_LEVEL' }).check();
      await page.getByRole('button', { name: 'Copy 2' }).click();
      await page.getByText('2 variables copied').waitFor();
      same(await taken(page), ['LOG_LEVEL=info\nPORT=4747\n'], 'copied');
      const saved = page.waitForEvent('download');
      await page.getByRole('button', { name: 'Export 2' }).click();
      await dialog(page).getByRole('button', { name: 'Save the file' }).click();
      same((await saved).suggestedFilename(), 'Booking server.env', 'the file');
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await page.getByRole('menuitem', { name: 'Sign-in' }).click();
      await dialog(page).getByRole('textbox', { name: 'Title' }).fill('Harbor');
      await dialog(page).getByRole('button', { name: 'Add it' }).click();
      // Before it is saved.
      const asks = page.getByRole('button', { name: 'Use a passkey' });
      await asks.waitFor();
      const many = await page.evaluate(() => (window as unknown as { wire: { run: (op: string, input: unknown) => Promise<{ reply: { entries: unknown[] } }> } }).wire.run('call', { ref: 'node:server-vault', action: 'open', input: {} }).then((it) => it.reply.entries.length));
      same(many, 4, 'entries before they showed who they are');
      await asks.click();
      await page.getByText('Harbor added').waitFor();
      await page.getByRole('button', { name: 'Lock it now' }).click();
      await page.getByText('Booking server is locked').waitFor();
    },
  },
  {
    name: 'vault: brings in a file of another program, and says what it left out', at: '/at/projects/New%20vault', on: { ...desktop, ...still },
    async run(page) {
      await unlock(page);
      await page.getByText('Nothing in it yet').waitFor();
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await page.getByRole('menuitem', { name: 'From another program' }).click();
      await dialog(page).locator('input[type=file]').setInputFiles({ name: 'export.csv', mimeType: 'text/csv', buffer: Buffer.from('Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\nHarbor,https://harbor.example,sam,hunter2,,true,false,Work,\nCrane,,lee,x,,false,false,,\n') });
      await dialog(page).getByRole('button', { name: 'Look into it' }).click();
      await dialog(page).getByText('From 1Password: 2 sign-ins.').waitFor();
      await dialog(page).getByText('Left out: 1 marks such as favorite.').waitFor();
      await dialog(page).getByRole('button', { name: 'Bring in 2' }).click();
      await page.getByText('2 sign-ins added. export.csv still has all of it in the open').waitFor();
      await row(page, 'Harbor').click();
      await page.getByRole('button', { name: 'Show Password' }).click();
      await page.getByText('hunter2').waitFor();
    },
  },
  {
    name: 'vault: an encrypted one is made, offers its file, and gives the server nothing to read', at: '/at/projects', on: { ...desktop, ...still },
    async run(page) {
      await page.evaluate(() => {
        const wire = (window as unknown as { wire: { run: (...all: unknown[]) => Promise<unknown> } }).wire;
        const sent: string[] = [];
        const run = wire.run.bind(wire);
        Object.assign(window, { sent });
        wire.run = (...all) => { sent.push(JSON.stringify(all.slice(0, 2))); return run(...all); };
      });
      await page.getByRole('button', { name: 'Add', exact: true }).first().click();
      await page.getByRole('menuitem', { name: 'Vault', exact: true }).click();
      await dialog(page).getByRole('textbox', { name: 'Name' }).fill('Crown');
      await dialog(page).getByText('Encrypted end to end').click();
      await dialog(page).getByRole('button', { name: 'Make the vault' }).click();
      await page.getByText('Crown is locked').waitFor();
      await page.getByRole('button', { name: 'Open it' }).click();
      await dialog(page).getByRole('button', { name: 'Use a passkey' }).click();
      await dialog(page).getByText('it is lost, and nobody can bring it back').waitFor();
      const saved = page.waitForEvent('download');
      await dialog(page).getByRole('button', { name: 'Save the file' }).click();
      const file = await saved;
      same(file.suggestedFilename(), 'Crown key.txt', 'the file');
      await dialog(page).waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Add a sign-in' }).click();
      await dialog(page).getByRole('textbox', { name: 'Title' }).fill('Plover');
      await dialog(page).getByRole('textbox', { name: 'Password' }).fill('egg-basket');
      await dialog(page).getByRole('button', { name: 'Add it' }).click();
      await page.getByText('Plover added').waitFor();
      await page.getByRole('button', { name: 'Lock it now' }).click();
      await page.getByRole('button', { name: 'Open it' }).click();
      await row(page, 'Plover').click();
      await page.getByRole('button', { name: 'Show Password' }).click();
      await page.getByText('egg-basket').waitFor();
      const sent = await page.evaluate(() => (window as unknown as { sent: string[] }).sent.join('\n'));
      must(sent.includes('"action":"write"') && sent.includes('v1.1.'), 'nothing encrypted was sent');
      for (const one of ['Plover', 'egg-basket', 'AGE-SECRET-KEY']) must(!sent.includes(one), `the server gets ${one}`);
    },
  },
];
