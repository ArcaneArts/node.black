// How things look to everybody: a color, an emoji or a picture, and folders that are
// full or empty.

import { type Check, desktop, menu, must, phone, same, touch, boxOf } from '@node-black/ui/testing';
import type { Page } from 'playwright';

type Wire = { run: (op: string, input: unknown) => Promise<never>; other: (user: string, op: string, input: unknown) => Promise<never> };
const run = <T>(page: Page, op: string, input: unknown = {}) => page.evaluate(([what, sent]) => (window as unknown as { wire: Wire }).wire.run(String(what), sent), [op, input] as const) as Promise<T>;
const other = <T>(page: Page, user: string, op: string, input: unknown) => page.evaluate(([who, what, sent]) => (window as unknown as { wire: Wire }).wire.other(String(who), String(what), sent), [user, op, input] as const) as Promise<T>;
type Looks = { look: { color: { hue: number; saturation: number } | null; emoji: string | null; picture: string | null } | null };
const lookOf = async (page: Page, ref: string) => (await run<Looks>(page, 'get', { ref })).look;

const row = (page: Page, name: string) => page.locator(`[role=row]:has(b:text-is("${name}"))`);
const folder = (page: Page, name: string) => row(page, name).locator('.nb-folder');
const color = (page: Page, name: string) => folder(page, name).evaluate((el) => getComputedStyle(el).color);
const until = async (what: () => Promise<boolean>, why: string) => {
  for (let i = 0; i < 60; i++) {
    if (await what()) return;
    await new Promise((done) => { setTimeout(done, 50); });
  }
  must(false, why);
};
const customize = async (page: Page, name: string) => {
  await row(page, name).click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Customize', exact: true }).click();
};
const dialog = (page: Page) => page.getByRole('dialog');
/** A picture that is wide, red on the left and right, and blue in the middle. */
const wide = (page: Page) => page.evaluateHandle(async () => {
  const canvas = document.createElement('canvas');
  [canvas.width, canvas.height] = [1200, 400];
  const pen = canvas.getContext('2d')!;
  pen.fillStyle = '#ff0000';
  pen.fillRect(0, 0, 1200, 400);
  pen.fillStyle = '#0000ff';
  pen.fillRect(400, 0, 400, 400);
  const blob = await new Promise<Blob>((done) => { canvas.toBlob((made) => done(made!)); });
  const all = new DataTransfer();
  all.items.add(new File([blob], 'wide.png', { type: 'image/png' }));
  return all;
});

export const CUSTOMIZE: Check[] = [
  {
    name: 'customize: a color from the menu, by mouse and by keys, and back', at: '/at/projects', on: desktop,
    async run(page) {
      const plain = await color(page, 'boathouse');
      await customize(page, 'boathouse');
      await page.getByRole('menuitemradio', { name: 'Teal' }).waitFor();
      same(await page.locator('.nb-shades [role=menuitemradio]').evaluateAll((all) => all.map((one) => one.getAttribute('aria-label'))), ['Red', 'Orange', 'Yellow', 'Green', 'Teal', 'Blue', 'Purple', 'Pink'], 'the names of the colors');
      await page.getByRole('menuitemradio', { name: 'Teal' }).click();
      await until(async () => (await color(page, 'boathouse')) !== plain, 'the folder has no color');
      same((await lookOf(page, 'node:boathouse'))?.color, { hue: 180, saturation: 100 }, 'what is kept');
      await page.getByRole('button', { name: 'Undo' }).click();
      await until(async () => (await color(page, 'boathouse')) === plain, 'undo did nothing');

      await row(page, 'boathouse').click();
      await page.getByRole('treegrid').focus();
      await page.keyboard.press('Shift+F10');
      await page.getByRole('menuitem', { name: 'Open' }).waitFor();
      await page.keyboard.type('Cust');
      await page.keyboard.press('ArrowRight');
      await until(() => page.getByRole('menuitemradio', { name: 'Red' }).evaluate((el) => el === document.activeElement), 'the first color has no focus');
      await page.keyboard.press('ArrowRight');
      await page.keyboard.press('ArrowRight');
      await page.keyboard.press('ArrowLeft');
      await page.keyboard.press('Enter');
      await until(async () => (await lookOf(page, 'node:boathouse'))?.color?.hue === 48, 'the keys did not reach orange');
      // And away again.
      await customize(page, 'boathouse');
      await page.getByRole('menuitem', { name: 'No color' }).click();
      await until(async () => (await lookOf(page, 'node:boathouse')) === null, 'it still has a color');
    },
  },
  {
    name: 'customize: several at once, taken back together', at: '/at/projects', on: desktop,
    async run(page) {
      await row(page, 'boathouse').click();
      await row(page, 'api').click({ modifiers: ['ControlOrMeta'] });
      await row(page, 'api').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Customize', exact: true }).click();
      await page.getByRole('menuitemradio', { name: 'Purple' }).click();
      for (const ref of ['node:boathouse', 'node:api']) await until(async () => (await lookOf(page, ref))?.color?.hue === 292, `${ref} has another color`);
      await page.getByRole('button', { name: 'Undo' }).click();
      for (const ref of ['node:boathouse', 'node:api']) await until(async () => (await lookOf(page, ref)) === null, `${ref} was not taken back`);
    },
  },
  {
    name: 'customize: the dialog shows it at once, and one undo takes all of it back', at: '/at/projects', on: desktop,
    async run(page) {
      await customize(page, 'boathouse');
      await page.getByRole('menuitem', { name: 'Customize…' }).click();
      await dialog(page).getByRole('radio', { name: 'Blue' }).click();
      same(await dialog(page).locator('.nb-appearance-shown .nb-folder[data-shade]').count(), 4, 'the ones above');
      await dialog(page).getByRole('radio', { name: 'Emoji' }).click();
      await dialog(page).getByRole('textbox', { name: 'Find an emoji' }).fill('boat');
      await dialog(page).getByRole('button', { name: 'boat sail' }).click();
      await folder(page, 'boathouse').locator('text', { hasText: '⛵' }).waitFor();
      // Any hue there is, and how much of it.
      await dialog(page).getByRole('radio', { name: 'Custom' }).click();
      await dialog(page).getByRole('slider', { name: 'Custom, hue' }).fill('300');
      await until(async () => (await lookOf(page, 'node:boathouse'))?.color?.hue === 300, 'the hue was not kept');
      same((await lookOf(page, 'node:boathouse'))?.emoji, '⛵', 'the emoji');
      await dialog(page).getByRole('button', { name: 'Close' }).click();
      await page.getByRole('button', { name: 'Undo' }).click();
      await until(async () => (await lookOf(page, 'node:boathouse')) === null, 'something of it stayed');
    },
  },
  {
    name: 'customize: a picture is dropped, and its middle is kept small', at: '/at/projects', on: desktop,
    async run(page) {
      await customize(page, 'boathouse');
      await page.getByRole('menuitem', { name: 'Customize…' }).click();
      const dataTransfer = await wide(page);
      await page.dispatchEvent('[role=dialog] .nb-appearance', 'dragenter', { dataTransfer });
      await page.dispatchEvent('[role=dialog] .nb-appearance', 'drop', { dataTransfer });
      const shown = folder(page, 'boathouse').locator('image');
      await shown.waitFor();
      const middle = await shown.evaluate(async (at) => {
        const el = new Image();
        el.src = at.getAttribute('href') ?? '';
        await el.decode();
        const canvas = document.createElement('canvas');
        [canvas.width, canvas.height] = [el.naturalWidth, el.naturalHeight];
        const pen = canvas.getContext('2d')!;
        pen.drawImage(el, 0, 0);
        const [r, g, b] = pen.getImageData(4, 100, 1, 1).data;
        return { size: [el.naturalWidth, el.naturalHeight], blue: (b ?? 0) > 200 && (r ?? 0) < 60 && (g ?? 0) < 60 };
      });
      same(middle, { size: [256, 256], blue: true }, 'what was kept');
      await dialog(page).getByRole('radio', { name: 'None' }).click();
      await until(async () => (await shown.count()) === 0, 'the picture is still there');
      // Something that is no picture says so, and changes nothing.
      const broken = await page.evaluateHandle(() => { const all = new DataTransfer(); all.items.add(new File(['no'], 'no.png', { type: 'image/png' })); return all; });
      await dialog(page).getByRole('radio', { name: 'Picture' }).click();
      await page.dispatchEvent('[role=dialog] .nb-appearance', 'dragenter', { dataTransfer: broken });
      await page.dispatchEvent('[role=dialog] .nb-appearance', 'drop', { dataTransfer: broken });
      await dialog(page).getByRole('alert').waitFor();
      same(await lookOf(page, 'node:boathouse'), null, 'what is kept');
    },
  },
  {
    name: 'customize: somebody else sees it at once, also in the sidebar', at: '/at/projects', on: desktop,
    async run(page) {
      await row(page, 'boathouse').click({ button: 'right' });
      await page.getByRole('menuitemcheckbox', { name: 'Pin to sidebar' }).click();
      await page.keyboard.press('Escape');
      const pinned = page.locator('.nb-place', { hasText: 'boathouse' });
      await pinned.first().waitFor();
      await other(page, 'dana', 'customize', { ref: 'node:boathouse', color: { hue: 24, saturation: 82 }, emoji: '🚀' });
      await folder(page, 'boathouse').locator('text', { hasText: '🚀' }).waitFor();
      await pinned.first().locator('.nb-folder text', { hasText: '🚀' }).waitFor();
      must((await folder(page, 'boathouse').getAttribute('data-shade')) !== null, 'it has no color');
    },
  },
  {
    name: 'customize: a folder is full with the first thing in it, and empty without the last', at: '/at/projects', on: desktop,
    async run(page) {
      const { entry } = await other<{ entry: { ref: string } }>(page, 'dana', 'create', { in: 'node:projects', name: 'fresh', kind: 'folder' });
      const full = async () => (await folder(page, 'fresh').getAttribute('data-folder')) === 'filled';
      await folder(page, 'fresh').waitFor();
      must(!(await full()), 'a new folder is full');
      const { entry: file } = await other<{ entry: { ref: string } }>(page, 'dana', 'create', { in: entry.ref, name: 'a.txt', text: 'x' });
      await until(full, 'it is still empty');
      // Nobody has looked into it here, so only the news can say where the file was.
      await other(page, 'dana', 'move', { ref: file.ref, to: 'node:boathouse' });
      await until(async () => !(await full()), 'it is still full');
      await other(page, 'dana', 'move', { ref: file.ref, to: entry.ref });
      await until(full, 'it is empty again');
      await other(page, 'dana', 'trash', { ref: file.ref });
      await until(async () => !(await full()), 'the trash counts');
    },
  },
  {
    name: 'customize: on a phone the entry goes straight to everything', at: '/at/projects', on: phone,
    async run(page) {
      const box = await boxOf(page, '[role=row]:has(b:text-is("boathouse"))');
      await touch(page, box.x + 120, box.y + 20, { hold: 700 });
      await page.getByRole('menuitem', { name: 'Customize', exact: true }).tap();
      await dialog(page).getByRole('radio', { name: 'Green' }).tap();
      await until(async () => (await lookOf(page, 'node:boathouse'))?.color?.hue === 145, 'it has no color');
      const wideness = await dialog(page).evaluate((el) => el.scrollWidth <= el.clientWidth);
      must(wideness, 'the dialog is wider than the phone');
    },
  },
  {
    name: 'customize: with Read it says why not', at: '/at?me=lee', on: desktop,
    async run(page) {
      await row(page, 'projects').click({ button: 'right' });
      const entry = page.getByRole('menuitem', { name: /^Customize/ });
      must((await entry.innerText()).includes('Needs Write'), 'it does not say why');
      must((await entry.getAttribute('aria-disabled')) === 'true', 'it can be pressed');
    },
  },
  {
    name: 'customize: an avatar has a picture of its own, so it is not offered', at: '/at/avatars?me=dana', on: desktop,
    async run(page) {
      await row(page, 'lee').click({ button: 'right' });
      must(!(await menu(page)).includes('Customize'), 'an avatar can be customized');
    },
  },
];
