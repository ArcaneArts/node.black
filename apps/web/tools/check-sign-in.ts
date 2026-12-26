// Before the app: signing in, invitations, and changing how somebody gets in.

import { type Check, desktop, must, phone, same } from '@node-black/ui/testing';

export const SIGN_IN: Check[] = [
  {
    name: 'sign in: a wrong code is said, the right one opens the page that was asked for', at: '/at/projects/api?out&number', on: desktop,
    async run(page) {
      await page.getByRole('heading', { name: 'Sign in' }).waitFor();
      const [name, digits] = [page.getByRole('textbox', { name: 'Name' }), page.getByRole('textbox', { name: 'Code', exact: true })];
      same(await name.getAttribute('autocomplete'), 'username', 'name');
      same([await digits.getAttribute('autocomplete'), await digits.getAttribute('inputmode')], ['one-time-code', 'numeric'], 'code');
      same(await page.locator('input[type=password]').count(), 0, 'fields for a password');
      same(await page.getByRole('button', { name: 'Use a passkey' }).count(), 0, 'passkeys at an address of numbers');
      await name.fill('dana');
      await digits.fill('000 000');
      await page.keyboard.press('Enter');
      await page.getByText('the name or the code is wrong').waitFor();
      // Now there is room for the one after it, and what was typed is still there.
      await page.getByRole('textbox', { name: 'The code after that' }).waitFor();
      same(await name.inputValue(), 'dana', 'the name after a wrong code');
      await digits.fill('123 456');
      await page.keyboard.press('Enter');
      await page.getByRole('heading', { name: 'api', level: 1, exact: true }).waitFor();
      await page.locator('.nb-side').getByRole('link', { name: 'Dana' }).waitFor();
    },
  },
  {
    name: 'sign in: passkeys come first, and there are other ways', at: '/?out', on: phone,
    async run(page) {
      await page.getByRole('button', { name: 'Use a passkey' }).waitFor();
      await page.getByRole('button', { name: 'Use a phone that is signed in' }).tap();
      await page.getByRole('img', { name: 'Signs this device in' }).waitFor();
      await page.getByText('K7QF-93MD', { exact: true }).waitFor();
      await page.getByRole('button', { name: 'Use a code I kept' }).tap();
      await page.getByRole('textbox', { name: 'Code' }).fill('nonsense');
      await page.getByRole('button', { name: 'Sign in', exact: true }).tap();
      await page.getByText('this code is wrong, or was used already').waitFor();
      await page.getByRole('textbox', { name: 'Code' }).fill('harbor');
      await page.getByRole('button', { name: 'Sign in', exact: true }).tap();
      await page.getByRole('heading', { name: 'Tidewater', level: 1 }).waitFor();
    },
  },
  {
    name: 'sign in: an invitation leads into the app past the codes to keep, and an old one says so', at: '/invite/welcome', on: phone,
    async run(page) {
      await page.getByRole('heading', { name: 'Welcome, Lee' }).waitFor();
      await page.getByRole('button', { name: 'Make a passkey' }).waitFor();
      await page.getByRole('button', { name: 'Use an authenticator app instead' }).tap();
      // Nobody scans the screen of the phone they hold.
      await page.getByRole('button', { name: 'Open my authenticator app' }).waitFor();
      const digits = page.getByRole('textbox', { name: 'What the app shows now' });
      await digits.fill('111111');
      await page.getByRole('button', { name: 'Continue' }).tap();
      await page.getByText('the name or the code is wrong').waitFor();
      await digits.fill('123456');
      await page.getByRole('button', { name: 'Continue' }).tap();
      await page.getByRole('heading', { name: 'Keep these codes' }).waitFor();
      same(await page.locator('.nb-codes li').count(), 10, 'codes');
      const saved = page.waitForEvent('download');
      await page.getByRole('button', { name: 'Save as a file' }).tap();
      same((await saved).suggestedFilename(), 'node.black codes of lee.txt', 'the file');
      await page.getByRole('button', { name: 'I have them' }).tap();
      await page.getByRole('heading', { name: 'Tidewater', level: 1 }).waitFor();
      must(!page.url().includes('invite'), 'the code is still in the address');
      await page.goto(new URL('/invite/old', page.url()).href);
      await page.getByText('It was used already, or it is too old.').waitFor();
      await page.getByRole('button', { name: 'Back' }).waitFor();
    },
  },
  {
    name: 'sign in: nobody has come yet, and whoever has the code makes the organization', at: '/?first', on: desktop,
    async run(page) {
      await page.getByRole('heading', { name: 'Set up node.black' }).waitFor();
      same(await page.getByRole('button', { name: /passkey/ }).count(), 0, 'ways in without the code');
      await page.getByRole('textbox', { name: 'Code from the terminal' }).fill('WELCOME');
      await page.keyboard.press('Enter');
      await page.getByRole('heading', { name: 'Make your organization' }).waitFor();
      await page.getByRole('textbox', { name: 'What is it called?' }).fill('Tidewater');
      await page.getByRole('textbox', { name: 'What are you called?' }).fill('Lee Marsh');
      await page.keyboard.press('Enter');
      await page.getByRole('heading', { name: 'Welcome, Lee Marsh' }).waitFor();
      await page.getByRole('button', { name: 'Make a passkey' }).click();
      await page.getByRole('heading', { name: 'Keep these codes' }).waitFor();
      await page.getByRole('button', { name: 'I have them' }).click();
      await page.getByRole('heading', { name: 'Tidewater', level: 1 }).waitFor();
    },
  },
  {
    name: 'sign in: a link of the demo is enough, and elsewhere somebody has to press a button', at: '/in/sam-k7qf93?out&made-up', on: desktop,
    async run(page) {
      await page.getByRole('heading', { name: 'Tidewater', level: 1 }).waitFor();
      must(!page.url().includes('/in/'), 'the code is still in the address');
      await page.goto(new URL('/in/sam-k7qf93?out', page.url()).href);
      await page.getByRole('heading', { name: 'Sign in with this code?' }).waitFor();
      await page.waitForTimeout(300);
      same(await page.locator('.nb-shell').count(), 0, 'signed in without asking');
      await page.getByRole('button', { name: 'Sign in' }).click();
      await page.getByRole('heading', { name: 'Tidewater', level: 1 }).waitFor();
    },
  },
  {
    name: 'sign in: whoever is signed out while something is open gets the page for signing in', at: '/at/avatars/sam', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Sign out', exact: true }).waitFor();
      await page.getByRole('button', { name: 'Connect an AI' }).click();
      await page.getByRole('dialog').waitFor();
      // As if somebody had cut it off elsewhere, with the dialog still there.
      await page.evaluate(() => [...document.querySelectorAll('button')].find((one) => one.textContent?.trim() === 'Sign out')?.click());
      await page.getByRole('heading', { name: 'Sign in' }).waitFor();
      same(await page.getByRole('dialog').count(), 0, 'dialogs over the page for signing in');
      await page.getByRole('button', { name: 'Use a passkey' }).click();
      await page.locator('.nb-shell').waitFor();
      same(await page.getByRole('dialog').count(), 0, 'dialogs of whoever was here before');
    },
  },
  {
    name: 'sign in: an app leaves a server that is gone, and a browser waits for it', at: '/at/avatars/sam', on: desktop,
    async run(page) {
      const plug = (on: boolean) => page.evaluate((to) => (window as unknown as { wire: { plug: (on: boolean) => void } }).wire.plug(to), on);
      const out = page.getByRole('button', { name: 'Sign out', exact: true });
      await out.waitFor();
      await plug(false);
      await page.getByText('No connection').first().waitFor();
      must(await out.isDisabled(), 'a browser offers what only the server can do');
      await page.goto(new URL('/at/avatars/sam?app', page.url()).href);
      await out.waitFor();
      await plug(false);
      await page.getByText('No connection').first().waitFor();
      await out.click();
      await page.getByRole('heading', { name: 'Sign in' }).waitFor();
      await page.getByRole('button', { name: 'Use another address' }).click();
      await page.getByText('Where is your node.black?').waitFor();
    },
  },
  {
    name: 'sign in: whoever is still signed in goes on by themselves once the server answers', at: '/at/projects/api?gone', on: phone,
    async run(page) {
      await page.getByText('The server cannot be reached right now.').waitFor();
      await page.getByRole('heading', { name: 'api', level: 1, exact: true }).waitFor();
    },
  },
  {
    name: 'sign in: changing the way in asks who it is first, once', at: '/at/avatars/sam', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'More for Phone' }).last().click();
      await page.getByRole('menuitem', { name: 'Remove' }).click();
      const dialog = page.getByRole('dialog', { name: 'Is it still you?' });
      await dialog.getByRole('button', { name: 'Use a passkey' }).waitFor();
      await dialog.getByRole('button', { name: 'Use my authenticator app' }).click();
      await dialog.getByRole('textbox', { name: 'Code from your authenticator app' }).fill('123456');
      await dialog.getByRole('button', { name: 'It is me' }).click();
      await page.getByText('Phone does not let you in any more').waitFor();
      await page.getByRole('button', { name: 'More for MacBook' }).last().click();
      await page.getByRole('menuitem', { name: 'Remove' }).click();
      await page.getByText('MacBook does not let you in any more').waitFor();
      // The app is the last one, and codes run out.
      await page.getByRole('button', { name: 'More for Authenticator app' }).last().click();
      const remove = page.getByRole('menuitem', { name: 'Remove' });
      same(await remove.getAttribute('aria-disabled'), 'true', 'removing the only way in');
      await page.keyboard.press('Escape');
      await page.getByRole('button', { name: 'More for Codes to keep' }).last().click();
      await page.getByRole('menuitem', { name: 'Make new ones' }).click();
      const codes = page.getByRole('dialog', { name: 'Your new codes' });
      await codes.locator('li').first().waitFor();
      same(await codes.locator('li').count(), 10, 'new codes');
      await codes.getByRole('button', { name: 'I have them' }).click();
      await page.getByRole('button', { name: 'Sign out', exact: true }).click();
      await page.getByRole('heading', { name: 'Sign in' }).waitFor();
    },
  },
  {
    name: 'let in: a device beside this one says what and where it is before anybody says yes', at: '/let-in?code=K7QF-93MD', on: phone,
    async run(page) {
      await page.getByRole('heading', { name: 'Sign in Safari on a Mac?' }).waitFor();
      await page.getByText('The same network as this device (192.168.1.20)').waitFor();
      await page.getByRole('button', { name: 'Sign it in' }).tap();
      const dialog = page.getByRole('dialog', { name: 'Is it still you?' });
      await dialog.getByRole('button', { name: 'Use a passkey' }).tap();
      await page.getByRole('heading', { name: 'Done' }).waitFor();
      await page.goto(new URL('/let-in?code=far', page.url()).href);
      await page.getByText('Another network (203.0.113.9)').waitFor();
      await page.getByRole('button', { name: 'No', exact: true }).tap();
      await page.getByRole('heading', { name: 'It stays out' }).waitFor();
      await page.goto(new URL('/let-in?code=old', page.url()).href);
      await page.getByText('this code was used, or is too old.').waitFor();
    },
  },
  {
    name: 'sign in: an avatar is made first, and then a person gets a link', at: '/at/avatars?me=dana', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await page.getByRole('menuitem', { name: 'Avatar' }).click();
      const dialog = page.getByRole('dialog');
      await dialog.getByRole('textbox', { name: 'Name' }).fill('Mika Holm');
      await dialog.getByRole('button', { name: 'Make it' }).click();
      await dialog.getByText(/\/mcp$/).waitFor();
      await dialog.getByRole('button', { name: 'Make a link' }).click();
      await dialog.getByText(/\/invite\/[a-z0-9-]+$/).waitFor();
      await dialog.getByRole('button', { name: 'Done' }).click();
      await page.getByRole('heading', { name: 'mika-holm', level: 1 }).waitFor();
      await page.getByText('Nobody comes in as Mika Holm yet.').waitFor();
    },
  },
  {
    name: 'sign in: anybody makes an avatar, and only somebody who manages them lets a person in', at: '/at/avatars?me=lee', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Add', exact: true }).click();
      await page.getByRole('menuitem', { name: 'Avatar' }).click();
      const dialog = page.getByRole('dialog');
      await dialog.getByRole('textbox', { name: 'Name' }).fill('Helper');
      await dialog.getByRole('button', { name: 'Make it' }).click();
      await dialog.getByText(/\/mcp$/).waitFor();
      must(await dialog.getByRole('button', { name: 'Make a link' }).isDisabled(), 'Lee can ask for what the server would refuse');
    },
  },
  {
    name: 'let in: an AI becomes the avatar somebody picks, after they showed that it is them', at: '/connect?request=claude&out', on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      await page.getByText('A program wants to be let in.').waitFor();
      await page.getByRole('button', { name: 'Use a passkey' }).click();
      await page.getByRole('heading', { name: 'Let Claude in?' }).waitFor();
      await page.getByText('ai.example', { exact: true }).waitFor();
      same(await page.getByRole('navigation').count(), 0, 'ways to somewhere else');
      const go = page.getByRole('button', { name: 'Let it in' });
      const [yes, not, height] = [await go.boundingBox(), await page.getByRole('button', { name: 'No', exact: true }).boundingBox(), page.viewportSize()?.height ?? 0];
      must(yes !== null && not !== null && yes.y + yes.height <= height && not.y === yes.y && not.x + not.width <= yes.x && not.x > 200, `the answers are at ${JSON.stringify([not, yes])} of ${height}`);
      // Nothing is picked for them, because it can do everything the avatar can.
      await go.click();
      await page.getByText('This needs an answer').waitFor();
      await page.getByRole('radio', { name: /Sam, which is you/ }).click();
      await page.getByText('History shows what it does as yours.').waitFor();
      await page.getByText('Something is connected to Sam now.').waitFor();
      await page.getByRole('button', { name: 'Make a new avatar for it' }).click();
      await page.getByRole('dialog').getByRole('textbox', { name: 'Name' }).fill('Helper');
      await page.getByRole('dialog').getByRole('button', { name: 'Make it' }).click();
      await page.getByRole('radio', { name: /Helper/, checked: true }).waitFor();
      same(await page.getByText('Something is connected to').count(), 0, 'a warning about an avatar with nothing connected');
      await go.click();
      await page.getByRole('dialog', { name: 'Is it still you?' }).getByRole('button', { name: 'Use a passkey' }).click();
      await page.waitForURL((url) => url.pathname === '/icon.svg');
      const { avatar, ...got } = Object.fromEntries(new URL(page.url()).searchParams);
      same(got, { code: 'made-up', name: 'Claude' }, 'what it gets');
      must(avatar !== undefined && avatar !== 'sam', `it became ${avatar}`);
    },
  },
  {
    name: 'let in: an app of ours is the person, and no is an answer', at: '/connect?request=phone', on: phone,
    async run(page) {
      await page.getByRole('heading', { name: 'Let Phone of Sam in?' }).waitFor();
      await page.getByText('can do everything you can').waitFor();
      await page.getByRole('button', { name: 'No', exact: true }).click();
      await page.waitForURL((url) => url.pathname === '/icon.svg');
      same(new URL(page.url()).searchParams.get('error'), 'access_denied', 'what the program hears');
    },
  },
  {
    name: 'let in: only avatars that somebody looks after are offered, and an old request says so', at: '/connect?request=claude&me=dana', on: desktop,
    async run(page) {
      await page.getByRole('radio', { name: /Claude/ }).waitFor();
      same(await page.getByRole('radio').count(), 2, 'Dana and Claude');
      await page.goto(page.url().replace('request=claude&me=dana', 'request=claude&me=sam'));
      await page.getByRole('radio', { name: /Sam/ }).waitFor();
      same(await page.getByRole('radio').count(), 1, 'only Sam');
      await page.goto(page.url().replace('request=claude', 'request=long-gone'));
      await page.getByText('This request is too old.').waitFor();
    },
  },
];
