// The screen of a computer in the browser, on a real server and a computer whose screen
// is made up, so that nobody's real one is seen or used. It needs the program, built
// for trying things, and the app:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:screen
// NBK, SHOW and PATIENCE are explained in on-computer.ts.

import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium, type Page, webkit } from 'playwright';
import { ask, end, finish, folder, joins, open, origin, PATIENCE, SHOW, step, stop, sure } from './on-computer.ts';

interface Shot { width: number; height: number; picture: string; screens: string[] }

/** What is drawn, as a small number for each of some dots. */
const dots = (page: Page) => page.locator('.sc-box canvas').evaluate((it: HTMLCanvasElement) => {
  if (it.width === 0) return 'nothing yet';
  const ink = it.getContext('2d')!;
  const all = ink.getImageData(0, 0, it.width, it.height).data;
  let sum = `${it.width}x${it.height}:`;
  let mixed = 0;
  for (let i = 0; i < all.length; i += 4) mixed = (Math.imul(mixed, 31) + (all[i]! << 16) + (all[i + 1]! << 8) + all[i + 2]!) | 0;
  sum += mixed;
  return sum;
});
/** The same of the picture that the computer itself gives. */
const there = async (page: Page, screen = 0) => {
  const { picture } = await ask<Shot>(page, 'see_screen', { ref: '/workshop', screen });
  return page.evaluate(async (png) => {
    const bytes = Uint8Array.from(atob(png), (c) => c.charCodeAt(0));
    const image = await createImageBitmap(new Blob([bytes], { type: 'image/png' }), { colorSpaceConversion: 'none' });
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = [image.width, image.height];
    const ink = canvas.getContext('2d')!;
    ink.drawImage(image, 0, 0);
    const all = ink.getImageData(0, 0, canvas.width, canvas.height).data;
    let mixed = 0;
    for (let i = 0; i < all.length; i += 4) mixed = (Math.imul(mixed, 31) + (all[i]! << 16) + (all[i + 1]! << 8) + all[i + 2]!) | 0;
    return `${canvas.width}x${canvas.height}:${mixed}`;
  }, picture);
};
/** Waits until every dot here is what it is over there. */
async function same(page: Page, asks: Page, screen = 0): Promise<void> {
  const since = Date.now();
  while ((await dots(page)) !== (await there(asks, screen))) {
    if (Date.now() - since > PATIENCE) throw new Error('it never looked the same');
    await page.waitForTimeout(100);
  }
}

const chrome = await chromium.launch();
const safari = await webkit.launch();
try {
  const sam = await open(chrome);
  await sam.context().grantPermissions(['clipboard-read', 'clipboard-write'], { origin });
  const { it } = await joins(sam, '[desktop]\nto = ["sam"]\n');
  const box = sam.locator('.sc-box');
  await step('every dot is the same', sam, async () => {
    await sam.goto(`${origin}/at/workshop`);
    await sam.getByRole('tab', { name: 'Screen' }).click();
    await sam.getByRole('radio', { name: 'Large' }).waitFor();
    await same(sam, sam);
  });
  await step('typing, with a key that both systems have', sam, async () => {
    await box.focus();
    await sam.keyboard.type('high tide at 6');
    await sam.keyboard.press('Backspace');
    await sam.keyboard.type('7, gr');
    await same(sam, sam);
    // An @ the way a German Mac has it. With Alt held over there it would be a command.
    const before = await dots(sam);
    await box.evaluate((it) => {
      Object.defineProperty(navigator, 'platform', { value: 'MacIntel' });
      const press = (type: string, key: string, code: string) => it.dispatchEvent(new KeyboardEvent(type, { key, code, altKey: true, bubbles: true, cancelable: true }));
      press('keydown', 'Alt', 'AltLeft');
      press('keydown', '@', 'KeyL');
      press('keyup', '@', 'KeyL');
      press('keyup', 'Alt', 'AltLeft');
    });
    await sam.waitForTimeout(300);
    await same(sam, sam);
    sure((await dots(sam)) !== before, 'it was not typed');
  });
  await step('the wheel scrolls it', sam, async () => {
    const before = await dots(sam);
    const at = (await box.boundingBox())!;
    await sam.mouse.move(at.x + at.width / 2, at.y + at.height / 2);
    await sam.mouse.wheel(0, 600);
    await sam.waitForTimeout(300);
    sure((await dots(sam)) !== before, 'nothing moved');
    await same(sam, sam);
  });
  await step('what is pasted goes there with its own clipboard', sam, async () => {
    await box.focus();
    await sam.keyboard.press('Enter');
    await box.evaluate((it) => {
      const given = new DataTransfer();
      given.setData('text/plain', 'from here');
      it.dispatchEvent(new ClipboardEvent('paste', { clipboardData: given, bubbles: true, cancelable: true }));
    });
    // The one that is made up types the v, and has the text in its clipboard.
    await same(sam, sam);
  });
  await step('the other screen', sam, async () => {
    await sam.getByRole('radio', { name: 'Small' }).click();
    await same(sam, sam, 1);
    await sam.getByRole('radio', { name: 'Large' }).click();
    await same(sam, sam);
  });
  await step('one dot is one dot', sam, async () => {
    await sam.getByRole('button', { name: 'Actual size' }).click();
    const scale = await sam.locator('.sc-box canvas').evaluate((it) => new DOMMatrix(getComputedStyle(it).transform).a);
    sure(scale === 1, `it is ${scale}`);
    await sam.getByRole('button', { name: 'Actual size' }).click();
  });
  await step('used over the API, as an AI does', sam, async () => {
    const shot = await ask<Shot>(sam, 'use_screen', { ref: '/workshop', acts: [{ do: 'press', keys: 'Enter' }, { do: 'click', x: 300, y: 300 }, { do: 'type', text: 'typed by a script' }] });
    sure(shot.width === 1280 && shot.screens.length === 2, 'it is another screen');
    if (SHOW) writeFileSync(join(SHOW, '00 over the API.png'), Buffer.from(shot.picture, 'base64'));
    await same(sam, sam);
  });

  const phone = await open(safari, true, true, await sam.context().storageState());
  const touch = (points: readonly (readonly (readonly [number, number])[])[], wait = 0) => phone.locator('.sc-box').evaluate(async (box, [all, ms]) => {
    const { left, top } = box.getBoundingClientRect();
    const send = (type: string, at: readonly (readonly [number, number])[]) => {
      const e = new Event(type, { bubbles: true, cancelable: true });
      Object.defineProperty(e, 'touches', { value: at.map(([x, y], i) => ({ identifier: i, clientX: x + left, clientY: y + top })) });
      box.dispatchEvent(e);
    };
    send('touchstart', all[0]!);
    if (ms) await new Promise((later) => setTimeout(later, ms));
    for (const at of all.slice(1)) send('touchmove', at);
    send('touchend', []);
  }, [points, wait] as const);
  const scaleOf = () => phone.locator('.sc-box canvas').evaluate((it) => new DOMMatrix(getComputedStyle(it).transform).a);
  const arrow = () => phone.locator('.sc-pointer').evaluate((it) => { const { e, f } = new DOMMatrix(getComputedStyle(it).transform); return { x: e, y: f }; });
  await step('on a phone all of it is in sight', phone, async () => {
    await phone.goto(`${origin}/at/workshop?show=screen`);
    await phone.getByRole('toolbar', { name: 'Keys' }).waitFor();
    await same(phone, sam);
    const sideways = await phone.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth);
    sure(!sideways, 'it scrolls sideways');
    sure((await scaleOf()) < 0.35, 'it does not fit');
  });
  await step('two fingers make it larger, and one moves the pointer', phone, async () => {
    await touch([[[150, 200], [250, 200]], [[130, 200], [270, 200]], [[90, 200], [310, 200]], [[40, 200], [360, 200]]]);
    sure((await scaleOf()) > 0.6, 'it did not get larger');
    // Slowly, and from a place that is not where the pointer is.
    const slowly = () => touch([[[300, 400]], [[290, 390]], [[288, 388]], [[286, 386]], [[284, 384]]]);
    // The first one brings it into sight, if it is not.
    await slowly();
    const before = await arrow();
    await slowly();
    const now = await arrow();
    const [x, y] = [now.x - before.x, now.y - before.y];
    sure(Math.hypot(x, y) > 2 && Math.hypot(x, y) < 40, `it moved ${x} and ${y}`);
  });
  await step('the phone types there', phone, async () => {
    await phone.getByRole('button', { name: 'Enter', exact: true }).or(phone.getByRole('button', { name: 'Show or hide the keyboard' })).last().tap();
    await phone.waitForFunction(() => document.activeElement?.className === 'sc-typing');
    await phone.keyboard.press('Enter');
    await phone.keyboard.type('from the phone');
    await phone.keyboard.press('Backspace');
    await same(phone, sam);
  });
  await step('a Mac that does not allow it yet says so', phone, async () => {
    // The one that is made up allows everything. This puts the words of a real one in.
    const other = await phone.context().newPage();
    other.setDefaultTimeout(PATIENCE);
    await other.routeWebSocket(/\/v1\/program/, (here) => {
      const there = here.connectToServer();
      there.onMessage((said) => here.send(typeof said === 'string' ? said.replace('"control":true', '"control":false,"lacks":"macOS hides the windows and lets you only look. Whoever sits there can allow both for the app that runs nbk: Privacy & Security, Screen & System Audio Recording and Accessibility"') : said));
    });
    await other.goto(`${origin}/at/workshop?show=screen`);
    await other.getByText('macOS hides the windows').waitFor();
    if (SHOW) await other.screenshot({ path: join(SHOW, '00 not allowed yet.png') });
    await other.getByRole('button', { name: 'Go on' }).tap();
    await other.getByText('macOS hides the windows').waitFor({ state: 'detached' });
    await other.close();
  });
  await step('somebody ends it from the list of who uses it', phone, async () => {
    const [one] = await ask<{ uses: { id: string; what: string }[] }[]>(sam, 'programs', { ref: '/workshop' });
    // Both that look right now.
    for (const use of one!.uses.filter(({ what }) => what === 'desktop')) await ask(sam, 'end_use', { ref: '/workshop', id: use.id });
    await phone.getByText('Sam ended it').waitFor();
    await phone.getByRole('button', { name: 'Try again' }).tap();
    await same(phone, sam);
  });
  await step('it is only to look at from now on', sam, async () => {
    writeFileSync(join(folder, 'worker/settings.toml'), '[desktop]\nto = ["sam"]\ncontrol = false\n');
    await sam.waitForTimeout(1500);
    await sam.reload();
    await same(sam, sam);
    const before = await dots(sam);
    await box.focus();
    await sam.keyboard.type('nothing');
    await sam.waitForTimeout(500);
    sure((await dots(sam)) === before, 'it typed');
    const refused = await ask(sam, 'use_screen', { ref: '/workshop', acts: [{ do: 'type', text: 'x' }] }).then(() => '', (e: Error) => e.message);
    sure(refused.includes('only lets you look'), refused);
  });
  await step('the computer is gone', sam, async () => {
    await stop(it);
    await sam.getByText('The connection is gone. Trying again.').waitFor();
  });
} finally {
  await end([chrome, safari]);
}
finish();
