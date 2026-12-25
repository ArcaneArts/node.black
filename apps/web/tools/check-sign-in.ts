// Before the app: signing in, invitations, and changing how somebody gets in.

import { type Check, desktop, must, phone, same } from '@node-black/ui/testing';

export const SIGN_IN: Check[] = [
  {
    name: 'sign in: a wrong password is said, the right one opens the page that was asked for', at: '/at/projects/api?out', on: desktop,
    async run(page) {
      await page.getByRole('heading', { name: 'Sign in' }).waitFor();
      same(await page.getByRole('textbox', { name: 'Name' }).getAttribute('autocomplete'), 'username', 'name');
      same(await page.locator('input[type=password]').getAttribute('autocomplete'), 'current-password', 'password');
      await page.getByRole('textbox', { name: 'Name' }).fill('dana');
      await page.locator('input[type=password]').fill('wrong');
      await page.keyboard.press('Enter');
      await page.getByText('the name or the password is wrong').waitFor();
      await page.locator('input[type=password]').fill('harbor');
      await page.keyboard.press('Enter');
      await page.getByRole('heading', { name: 'api', level: 1, exact: true }).waitFor();
      await page.getByRole('link', { name: 'Dana' }).waitFor();
    },
  },
  {
    name: 'sign in: an invitation leads into the app, and an old one says so', at: '/invite/welcome', on: phone,
    async run(page) {
      await page.getByRole('heading', { name: 'Welcome, Lee' }).waitFor();
      await page.getByRole('button', { name: 'Use a password instead' }).tap();
      await page.locator('input[type=password]').fill('short');
      await page.getByRole('button', { name: 'Start' }).tap();
      await page.getByText(/at least 10/).first().waitFor();
      await page.locator('input[type=password]').fill('ropes and tide tables');
      await page.getByRole('button', { name: 'Start' }).tap();
      await page.getByRole('heading', { name: 'Tidewater', level: 1 }).waitFor();
      must(!page.url().includes('invite'), 'the code is still in the address');
      await page.goto(new URL('/invite/old', page.url()).href);
      await page.getByText('This invitation was used already, or it is too old.').waitFor();
    },
  },
  {
    name: 'sign in: changing the way in asks who it is first, once', at: '/at/users/sam', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'More for Phone' }).last().click();
      await page.getByRole('menuitem', { name: 'Remove' }).click();
      const dialog = page.getByRole('dialog', { name: 'Is it still you?' });
      await dialog.locator('input[type=password]').fill('harbor');
      await dialog.getByRole('button', { name: 'It is me' }).click();
      await page.getByText('Phone no longer opens your account').waitFor();
      await page.getByRole('button', { name: 'More for MacBook' }).last().click();
      await page.getByRole('menuitem', { name: 'Remove' }).click();
      await page.getByText('MacBook no longer opens your account').waitFor();
      await page.getByText('The only way in so far').waitFor();
      await page.getByRole('button', { name: 'Sign out' }).click();
      await page.getByRole('heading', { name: 'Sign in' }).waitFor();
    },
  },
  {
    name: 'sign in: who manages users makes a person a link, and an AI an address', at: '/at/users?me=dana', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await page.getByRole('menuitem', { name: 'Person or AI' }).click();
      const dialog = page.getByRole('dialog');
      await dialog.getByRole('textbox', { name: 'Name' }).fill('Mika Holm');
      await dialog.getByRole('button', { name: 'Make a link' }).click();
      await dialog.getByText(/\/invite\/[a-z0-9-]+$/).waitFor();
      await dialog.getByRole('button', { name: 'Done' }).click();
      await page.getByRole('heading', { name: 'mika-holm', level: 1 }).waitFor();
    },
  },
];
