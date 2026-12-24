import type { Page } from 'playwright';
import { desktop, phone } from '../../../tools/site.ts';
import { type Check, menu, must, same, scrollFrames, touch } from '../../../tools/try.ts';

const ON_A_CONNECTION = ['See what it opened', 'Change what it can reach', 'Undo all since 8:52', 'Cut off'];
const tile = (page: Page, name: string) => page.locator('.usr-tile', { hasText: name });
const cell = (page: Page, id: string) => page.locator(`.usr-heart [data-id="${id}"]`);
const lit = (page: Page) => page.locator('.usr-heart [data-lit]').evaluateAll((all) => all.map((one) => one.getAttribute('data-id')).toSorted());
const said = (page: Page) => page.locator('.usr-say').innerText();
const tabTo = async (page: Page, what: string) => {
  for (let i = 0; i < 60; i++) {
    await page.keyboard.press('Tab');
    if (await page.evaluate((selector) => document.activeElement?.matches(selector), what)) return;
  }
  throw new Error(`Tab never reached ${what}`);
};

export const USER_CHECKS: Check[] = [
  {
    name: 'right-click, the button and the keyboard open the same menu', at: '/users/sam', on: desktop,
    async run(page) {
      await tile(page, 'Claude on my laptop').click({ button: 'right' });
      same(await menu(page), ON_A_CONNECTION, 'right-click');
      await tile(page, 'Claude on my laptop').getByRole('button', { name: 'More' }).click();
      same(await menu(page), ON_A_CONNECTION, 'button');
      await tile(page, 'Claude on my laptop').locator('.usr-tile-main').focus();
      await page.keyboard.press('Shift+F10');
      same(await menu(page), ON_A_CONNECTION, 'keyboard');
      await page.locator('.usr-held', { hasText: 'Old laptop' }).click({ button: 'right' });
      same(await menu(page), ['Sign out'], 'a device');
    },
  },
  {
    name: 'touch and hold opens the menu, and does not choose', at: '/users/sam', on: phone,
    async run(page) {
      const box = await tile(page, 'Editor at work').boundingBox();
      must(box !== null, 'no tile');
      await touch(page, box.x + 60, box.y + 40, { hold: 700 });
      same((await menu(page)).at(-1), 'Cut off', 'last choice');
      must((await said(page)).startsWith('Claude on my laptop'), 'holding chose the tile');
      await touch(page, box.x + 60, box.y + 40);
      await page.getByText('Editor at work can open and change').waitFor();
    },
  },
  {
    name: 'cutting one off is one press, leaves the others, and can be undone', at: '/users/sam', on: desktop,
    async run(page) {
      const before = await lit(page);
      const others = () => page.locator('.usr-tile:not(:first-child) .usr-glyph [data-lit]').count();
      const beside = await others();
      await page.getByRole('button', { name: 'Cut off', exact: true }).click();
      same(await lit(page), [], 'folders it still reaches');
      same(await page.getByRole('dialog').count(), 0, 'questions asked');
      same(await others(), beside, 'folders the others reach');
      await page.getByRole('button', { name: 'Undo', exact: true }).click();
      same(await lit(page), before, 'after undo');
      await page.getByRole('button', { name: 'Cut off', exact: true }).click();
      await page.getByRole('button', { name: 'Let it back in' }).click();
      same(await lit(page), before, 'after letting it back in');
    },
  },
  {
    name: 'a folder on the map can be closed to one AI', at: '/users/sam', on: desktop,
    async run(page) {
      await cell(page, 'taxes').click();
      const wrote = await menu(page);
      same(wrote, ['See the 2 times it was here', 'Open', 'Close this folder to it'], 'menu');
      await cell(page, 'taxes').click();
      await page.getByRole('menuitem', { name: 'Close this folder to it' }).click();
      await page.locator('.usr-say', { hasText: 'everything you can except taxes' }).waitFor();
      must((await said(page)).endsWith('259 times, in 4 folders.'), await said(page));
      const now = await lit(page);
      must(!now.includes('taxes') && now.includes('scans') && now.includes('support'), `reaches ${now.join(', ')}`);
      await page.getByRole('button', { name: 'Undo', exact: true }).click();
      must((await lit(page)).includes('taxes'), 'undo did not open it again');
    },
  },
  {
    name: 'keeping only what it used closes the rest', at: '/users/sam', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Keep only the 4 folders it used' }).click();
      same(await lit(page), ['api', 'boathouse', 'code', 'contracts', 'interviews', 'launch', 'scans', 'taxes'], 'what is left');
    },
  },
  {
    name: 'undoing a morning is one press, and lists what it left alone', at: '/users/claude?as=dana', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Undo all since 7:08' }).click();
      await page.getByText('9 changes undone, back to 7:08').waitFor();
      same(await page.locator('.usr-stays a b').allInnerTexts(), ['upload.rs', 'Launch call.ics'], 'left alone');
      await page.getByRole('button', { name: 'Put it all back' }).click();
      await page.getByRole('heading', { name: '12 changes today' }).waitFor();
      const slider = page.getByRole('slider');
      await slider.focus();
      await page.keyboard.press('End');
      must(await page.getByRole('button', { name: /^Undo all since/ }).isDisabled(), 'there is something to undo at the very end');
      await slider.fill(String(Date.UTC(2026, 11, 24, 10, 0)));
      await page.getByRole('button', { name: 'Undo all since 10:00' }).click();
      await page.getByText('5 changes undone, back to 10:00').waitFor();
      same(await page.locator('.usr-stays a').count(), 0, 'left alone since 10:00');
    },
  },
  {
    name: 'the keyboard reaches the map, and it is one stop', at: '/users/sam', on: desktop,
    async run(page) {
      await tabTo(page, '.usr-heart .usr-cell');
      const at = () => page.evaluate(() => document.activeElement?.getAttribute('data-id'));
      same(await at(), 'root', 'first');
      must(await page.evaluate(() => getComputedStyle(document.activeElement ?? document.body).outlineStyle !== 'none'), 'focus cannot be seen');
      await page.keyboard.press('ArrowRight');
      await page.keyboard.press('ArrowRight');
      same(await at(), 'journal', 'two in');
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('ArrowDown');
      same(await at(), 'taxes', 'two down');
      await page.keyboard.press('Enter');
      same((await menu(page)).length, 3, 'choices');
      await tabTo(page, 'input[type=range]');
      await tabTo(page, '.usr-row');
      await tabTo(page, '.usr-side .usr-files');
      await tabTo(page, '.usr-side .usr-more');
    },
  },
  {
    name: 'connecting asks which folders, and nothing is chosen at first', at: '/users/sam', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Connect an AI' }).click();
      const dialog = page.getByRole('dialog');
      await dialog.getByRole('button', { name: 'Copy' }).click();
      await dialog.getByRole('heading', { name: 'Claude wants to connect' }).waitFor();
      must(await dialog.getByRole('button', { name: 'Connect' }).isDisabled(), 'it connects with nothing chosen');
      await dialog.locator('[data-id=root]').click();
      await dialog.getByText('Your own folder holds journal, scans, and taxes').waitFor();
      await dialog.locator('[data-id=root]').click();
      await dialog.locator('[data-id=photos]').click();
      await dialog.locator('[data-id=archive]').click();
      await dialog.getByText('It can open photos/summer 2026.').waitFor();
      await dialog.getByRole('button', { name: 'Connect' }).click();
      await dialog.waitFor({ state: 'detached' });
      await page.getByText('Claude can open photos/summer 2026, and change nothing').waitFor();
      same(await page.locator('.usr-tile').count(), 5, 'connections');
    },
  },
  {
    name: 'a key is shown once', at: '/users/sam', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'More for Sam' }).click();
      await page.getByRole('menuitem', { name: 'Make a key for a script' }).click();
      const dialog = page.getByRole('dialog');
      await dialog.getByLabel('Name').fill('backup');
      await dialog.locator('[data-id=photos]').click();
      await dialog.getByRole('button', { name: 'Make the key' }).click();
      await dialog.getByText('This is the only time it is shown').waitFor();
      const key = await dialog.locator('code').innerText();
      await dialog.getByRole('button', { name: 'Done' }).click();
      await dialog.waitFor({ state: 'detached' });
      await tile(page, 'backup').waitFor();
      must(!(await page.locator('body').innerText()).includes(key), 'the key is still on the page');
    },
  },
  {
    name: 'someone who manages users sees the account and not the files', at: '/users/lee?as=dana&through=mail', on: desktop,
    async run(page) {
      const text = await page.locator('main').innerText();
      must(text.includes('stays closed to you'), 'the page does not say so');
      must(!text.includes('Open folder') && !text.includes('Connect an AI'), 'it offers what only Lee can do');
      await cell(page, 'u-lee').click();
      await page.getByText("Lee's own folder is closed to you").waitFor();
      same(await page.locator('[role=menu]').count(), 0, 'empty menus');
      await page.getByRole('link', { name: 'All 88' }).click();
      await page.getByRole('heading', { name: 'Opened by Mail helper' }).waitFor();
      same(await page.locator('.usr-row', { hasText: 'users/lee' }).count(), 0, "lines from Lee's own folder");
      await page.goBack();
      await page.getByRole('button', { name: /^Quota/ }).click();
      await page.getByRole('menuitemcheckbox', { name: '100 GB' }).click();
      await page.getByRole('button', { name: 'Quota, 100 GB' }).waitFor();
      await page.getByRole('button', { name: /^Act as Lee/ }).click();
      await page.getByRole('heading', { name: 'Acting as Lee' }).waitFor();
    },
  },
  {
    name: 'an avatar says who gets into a folder through it', at: '/users/claude?as=dana', on: desktop,
    async run(page) {
      await page.getByText('You and Lee can connect AIs to it, and see what it sees').waitFor();
      must((await cell(page, 'contracts').innerText()).includes('Lee can get in'), 'the map does not say so');
      await page.getByRole('button', { name: 'Lee is kept out of contracts, and can get in through Claude' }).click();
      await page.getByRole('dialog').getByText('Lee cannot open contracts without it').waitFor();
    },
  },
  {
    name: 'from sharing to what Claude can reach, for someone who does not look after it', at: '/projects/api?share&who=claude', on: desktop,
    async run(page) {
      await page.getByRole('dialog').getByRole('button', { name: 'See what Claude can reach' }).click();
      await page.locator('.usr-heart').waitFor();
      same(await lit(page), ['api', 'code', 'contracts', 'interviews', 'launch', 'u-claude'], 'what it reaches');
      const text = await page.locator('main').innerText();
      must(text.includes('Dana and Lee can connect AIs to it'), 'it does not name who connects AIs');
      for (const word of ["Dana's desk", 'Turn Claude off', 'mcp/claude', 'Connect an AI', 'Asked for']) must(!text.includes(word), `it shows ${word}`);
    },
  },
  {
    name: 'anyone else sees who Lee is, and what they share', at: '/users/lee', on: desktop,
    async run(page) {
      const text = await page.locator('main').innerText();
      for (const word of ['Mail helper', 'Studio PC', 'Passkey', 'GB']) must(!text.includes(word), `it shows ${word}`);
      await page.getByRole('link', { name: 'projects/api' }).click();
      await page.getByRole('heading', { name: 'api', level: 1 }).waitFor();
    },
  },
  {
    name: 'from the tree to a user, their folder, and back', at: '/users', on: desktop,
    async run(page) {
      await page.locator('[role=row]:has(b:text-is("sam"))').dblclick();
      await page.getByRole('link', { name: 'Open folder' }).click();
      await page.locator('[role=row]:has(b:text-is("taxes"))').waitFor();
      await page.goBack();
      await page.locator('.usr-heart').waitFor();
      await page.getByRole('link', { name: 'taxes' }).click();
      await page.getByRole('heading', { name: 'taxes', level: 1 }).waitFor();
    },
  },
  {
    name: 'nothing can be cut off without a connection, and the page says so', at: '/users/sam?case=offline', on: desktop,
    async run(page) {
      must(await page.getByRole('button', { name: 'Cut off', exact: true }).isDisabled(), 'it pretends it can');
      await page.getByText('has to wait until you are back').waitFor();
      same(await page.locator('.usr-dot').count(), 0, 'things that claim to be happening now');
    },
  },
  {
    name: 'clicking outside or swiping down closes the flyout', at: '/users/sam', on: phone,
    async run(page) {
      const open = async () => {
        await page.getByRole('button', { name: 'Connect an AI' }).tap();
        await page.getByRole('dialog').waitFor();
        await page.waitForTimeout(450);
      };
      await open();
      await page.touchscreen.tap(195, 40);
      await page.getByRole('dialog').waitFor({ state: 'detached' });
      await open();
      const box = await page.getByRole('dialog').boundingBox();
      must(box !== null, 'no flyout');
      await touch(page, 195, box.y + 30, { dy: 200 });
      await page.getByRole('dialog').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'nothing moves with reduced motion', at: '/users/sam', on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      await tile(page, 'Editor at work').locator('.usr-tile-main').click();
      same(await page.evaluate(() => document.getAnimations().length), 0, 'animations');
    },
  },
  ...['/users/sam', '/users/claude?as=dana', '/users/claude', '/users/lee?as=dana', '/users/lee', '/users/sam?case=long', '/users/sam?connect=choose', '/users/sam?through=laptop&opened'].map((at): Check => ({
    name: `fits a small phone, ${at}`, at, on: { ...phone, viewport: { width: 320, height: 568 } },
    async run(page) {
      const wide = await page.evaluate(() => [...document.querySelectorAll('main, .usr, .usr-main, .overlay, .overlay-body')].filter((one) => one.scrollWidth > one.clientWidth + 1).map((one) => `${one.className || one.tagName} by ${one.scrollWidth - one.clientWidth}`));
      same(wide, [], 'wider than the phone');
      same(await page.evaluate(() => document.documentElement.scrollWidth), 320, 'width');
    },
  })),
  {
    name: '50,000 opened things, scrolling', at: '/users/sam?case=many&opened', on: { ...desktop, deviceScaleFactor: 2 }, alone: true,
    async run(page) {
      await page.mouse.move(700, 500);
      const { typical, slow, worst, frames } = await scrollFrames(page);
      const far = await page.locator('.scroll').evaluate((el) => el.scrollTop);
      must(far > 5000, `it only scrolled ${far} pixels`);
      const drawn = await page.locator('.usr-row').count();
      must(drawn > 0 && drawn < 120, `${drawn} rows are drawn`);
      must(typical < 18 && slow < 34, `a frame takes ${typical} ms, and ${slow} ms for the slowest 1%`);
      await page.locator('.scroll').evaluate((el) => el.scrollTo(0, el.scrollHeight));
      await page.getByText('IMG_00260.jpg').waitFor();
      return `${drawn} drawn, ${frames} frames, ${typical} ms typical, ${slow} ms slowest 1%, ${worst} ms worst`;
    },
  },
];
