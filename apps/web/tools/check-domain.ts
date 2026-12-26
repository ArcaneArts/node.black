// Uses the page of a domain the way a person would. A part of `pnpm check domain`.

import { type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const USED = '/at/tidewater.example';
const NEW = '/at/projects/plover.example';
const COPY = '/at/projects/harbor.example';
const row = (page: Page, name: string) => page.locator(`[role=row]:has(b:text-is("${name}"))`);
const dialog = (page: Page) => page.getByRole('dialog');
type Rec = { id: string; fields: Record<string, unknown> };
const kept = (page: Page, node: string, kind: string) => page.evaluate(([ref, type]) => (window as unknown as { wire: { run: (op: string, input: unknown) => Promise<{ items: Rec[] }> } }).wire.run('query', { ref, query: { kind: type, limit: 100 } }), [`node:${node}`, kind] as const).then((got) => got.items);

export const DOMAIN: Check[] = [
  {
    name: 'domain: a record is added, changed, switched off and taken back', at: USED, on: desktop,
    async run(page) {
      await row(page, 'mail').waitFor();
      await page.getByRole('button', { name: 'Add a record' }).click();
      await dialog(page).getByLabel('Name', { exact: true }).fill('shop');
      await dialog(page).getByLabel('Address').fill('nonsense');
      await dialog(page).getByRole('button', { name: 'Add the record' }).click();
      await dialog(page).getByText('Is not an address such as 192.0.2.1').waitFor();
      // Another type may take what this one did not.
      const type = async (name: string) => { await dialog(page).getByRole('button', { name: 'Type' }).click(); await page.getByRole('option', { name: new RegExp(`^${name}\\b`) }).click(); };
      await type('CNAME');
      await dialog(page).getByText('Is not an address such as 192.0.2.1').waitFor({ state: 'detached' });
      await type('A');
      await dialog(page).getByLabel('Address').fill('192.0.2.77');
      await dialog(page).getByText('shop.tidewater.example').waitFor();
      await dialog(page).getByRole('button', { name: 'Add the record' }).click();
      await row(page, 'shop').waitFor();
      same((await kept(page, 'domain', 'record')).find((one) => one.fields.name === 'shop')?.fields.value, '192.0.2.77', 'what is kept');
      await row(page, 'shop').click({ button: 'right' });
      await page.getByRole('menuitemcheckbox', { name: 'Switched on' }).click();
      await row(page, 'shop').getByText('Off').waitFor();
      await page.getByRole('button', { name: 'Undo' }).last().click();
      await row(page, 'shop').getByText('Off').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'domain: a hint comes before saving, and forbids nothing', at: USED, on: desktop,
    async run(page) {
      await row(page, 'mail').waitFor();
      await page.keyboard.press('n');
      await dialog(page).getByLabel('Name', { exact: true }).fill('cellar');
      await dialog(page).getByLabel('Address').fill('192.168.4.9');
      await dialog(page).getByText('only works inside one network').waitFor();
      await dialog(page).getByRole('button', { name: 'Add the record' }).click();
      await row(page, 'cellar').waitFor();
    },
  },
  {
    name: 'domain: a new one says what is left, step by step', at: '/at/projects', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await page.getByRole('menuitem', { name: 'Domain' }).click();
      await dialog(page).getByLabel('Domain').fill('lantern');
      await dialog(page).getByRole('button', { name: 'Add the domain' }).click();
      await dialog(page).getByText('Needs an ending').waitFor();
      await dialog(page).getByLabel('Domain').fill('lantern.example');
      await dialog(page).getByRole('button', { name: 'Add the domain' }).click();
      await page.getByRole('heading', { name: '1. Where this server is' }).waitFor();
      await page.getByRole('button', { name: 'Set the address' }).click();
      await dialog(page).getByLabel('IPv4 address').fill('192.0.2.10');
      await dialog(page).getByRole('button', { name: 'Save' }).click();
      const servers = page.getByRole('list', { name: 'For the registrar' });
      await servers.getByText('192.0.2.10').first().waitFor();
      same(await servers.getByText('192.0.2.10').count(), 2, 'names with this address');
      must(await page.getByText('nbk serve --dns 0.0.0.0:53').isVisible(), 'how to let it answer is not said');
      await page.getByRole('button', { name: 'Check now' }).click();
      await page.getByText('ns.old-registrar.example').waitFor();
      await page.getByRole('tab', { name: 'Records' }).click();
      await page.getByText('2 steps are left.').waitFor();
    },
  },
  {
    name: 'domain: an address leads to a new inbox, and one press adds what mail needs', at: `${NEW}?show=mail`, on: desktop,
    async run(page) {
      await page.getByText('No mail at plover.example yet').waitFor();
      await page.getByRole('button', { name: 'Add an address' }).click();
      await dialog(page).getByLabel('Address', { exact: true }).fill('a b');
      await dialog(page).getByRole('button', { name: 'Add the address' }).click();
      await dialog(page).getByText('Has only letters, digits, dots and dashes').waitFor();
      await dialog(page).getByLabel('Address', { exact: true }).fill('hello');
      await dialog(page).getByRole('button', { name: 'Add the address' }).click();
      await dialog(page).waitFor({ state: 'detached' });
      const addresses = page.getByRole('list', { name: 'Addresses' });
      await addresses.getByText('hello@plover.example').first().waitFor();
      must(await page.getByText('nbk serve --mail 0.0.0.0:25 --mail-name mail.plover.example').isVisible(), 'how to let it take mail is not said');
      // Nobody can know where the server is, so it asks for that and nothing else.
      await page.getByRole('button', { name: 'Add the 5 missing records' }).click();
      await dialog(page).getByLabel('IPv4 address').fill('192.0.2.25');
      await dialog(page).getByRole('button', { name: 'Add the records' }).click();
      await page.getByText('5 records added').waitFor();
      await page.getByText('Mail comes to this server').waitFor();
      same(await page.getByText('Missing', { exact: true }).count(), 0, 'missing records');
      await page.getByRole('button', { name: 'Undo' }).last().click();
      await page.getByRole('button', { name: 'Add the 5 missing records' }).waitFor();
      await page.getByRole('button', { name: 'Take everything else' }).click();
      await dialog(page).getByRole('button', { name: 'Lead it there' }).click();
      await addresses.getByText('Everything else').waitFor();
      same((await kept(page, 'new-domain', 'address')).map((one) => one.fields.address).sort(), ['*@plover.example', 'hello@plover.example'], 'addresses');
    },
  },
  {
    name: 'domain: how mail goes out is for admins, and a look says what the world sees', at: `${USED}?show=mail&me=dana`, on: phone,
    async run(page) {
      await page.getByText('Straight to the servers of whoever it is for').first().waitFor();
      await page.getByRole('button', { name: 'Check now' }).click();
      await page.getByText('reverse DNS').waitFor();
      await page.getByRole('button', { name: 'Change', exact: true }).last().click();
      await dialog(page).getByText('Through another mail server').click();
      await dialog(page).getByLabel('That server').fill('smtp.relay.example');
      await dialog(page).getByLabel('Password').fill('hush');
      await dialog(page).getByRole('button', { name: 'Save' }).click();
      await page.getByText('Through smtp.relay.example, signed as tidewater.example.').waitFor();
      must(!JSON.stringify(await kept(page, 'domain', 'domain')).includes('hush'), 'the password is in a record');
    },
  },
  {
    name: 'domain: a copy is only read here', at: COPY, on: phone,
    async run(page) {
      await page.getByText('It cannot be fetched.').waitFor();
      await page.getByText('Change it there, and it changes here.').waitFor();
      await row(page, 'harbor.example').first().click();
      await page.getByText('Fetched from 203.0.113.9').first().waitFor();
      same(await dialog(page).count(), 0, 'dialogs');
    },
  },
  {
    name: 'domain: the key for a second server is shown once', at: `${NEW}?show=setup`, on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Use a second server' }).click();
      await dialog(page).getByLabel('Address of the other server').fill('198.51.100.7');
      await dialog(page).getByRole('button', { name: 'Go on' }).click();
      await dialog(page).getByText('plover-example-second', { exact: true }).waitFor();
      must(await dialog(page).getByText('hmac-sha256').first().isVisible(), 'nothing for other name servers');
      await dialog(page).getByRole('button', { name: 'Done' }).click();
      await page.getByRole('list', { name: 'Servers that fetch it' }).getByText('198.51.100.7').waitFor();
      const all = JSON.stringify([await kept(page, 'new-domain', 'domain'), await kept(page, 'new-domain', 'reader')]);
      must(!all.includes('secret') && !/[A-Za-z0-9+/]{43}=/.test(all), 'the key is in a record');
    },
  },
];
