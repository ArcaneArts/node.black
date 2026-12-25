// The page of a file.

import { boxOf, type Check, desktop, menu, must, phone, same, touch } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const HERO = '/at/projects/api/harbor%20at%20dusk.png';
const BRIEF = '/at/projects/api/launch%20brief.md';
const still = { reducedMotion: 'reduce' } as const;

type Wire = { run: (op: string, input: unknown) => Promise<never>; other: (...all: unknown[]) => Promise<never>; plug: (on: boolean) => void };
const wire = <T>(page: Page, op: string, input: unknown, as?: string) => page.evaluate(([what, sent, who]) => {
  const { wire: line } = window as unknown as { wire: Wire };
  return who ? line.other(who, what, sent) : line.run(String(what), sent);
}, [op, input, as] as const) as Promise<T>;
const plug = (page: Page, on: boolean) => page.evaluate((to) => (window as unknown as { wire: Wire }).wire.plug(to), on);
const textOf = async (page: Page, ref = 'node:brief') => (await wire<{ text: string }>(page, 'read', { ref })).text;
const until = async (page: Page, what: () => Promise<boolean>, why: string) => {
  for (let i = 0; i < 60; i++) {
    if (await what()) return;
    await page.waitForTimeout(100);
  }
  throw new Error(why);
};

const picture = (page: Page) => page.locator('.nb-picture-frame:not([data-side])');
const src = (page: Page) => picture(page).locator('img').getAttribute('src');
const slider = (page: Page) => page.getByRole('slider', { name: 'Version' });
const shown = async (page: Page) => {
  await picture(page).waitFor();
  await page.locator('.nb-picture:not([data-waiting])').waitFor();
};
/** Puts fingers on the screen, moves them, and lifts them. Each is a path. */
async function fingers(page: Page, ...paths: [from: [number, number], to: [number, number]][]) {
  const client = await page.context().newCDPSession(page);
  const at = (part: number) => paths.map(([from, to], id) => ({ id, x: from[0] + (to[0] - from[0]) * part, y: from[1] + (to[1] - from[1]) * part }));
  await client.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: at(0) });
  for (let i = 1; i <= 8; i++) await client.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: at(i / 8) });
  await client.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
}
/** Which part of the picture a pin and a point on the screen are on, and
 * whether the picture covers the window it is seen through. */
const lie = (page: Page, pin = 'boats', at = { x: 0, y: 0 }) => page.evaluate(([name, x, y]) => {
  const frame = document.querySelector('.nb-picture-frame:not([data-side])')?.getBoundingClientRect() ?? new DOMRect();
  const room = document.querySelector('.nb-picture')?.getBoundingClientRect() ?? new DOMRect();
  const mark = document.querySelector(`[data-pin="${name}"]`)?.getBoundingClientRect() ?? new DOMRect();
  const part = (px: number, py: number) => [Math.round(((px - frame.left) / frame.width) * 100) / 100, Math.round(((py - frame.top) / frame.height) * 100) / 100];
  return { pin: part(mark.left, mark.bottom), pinSize: Math.round(mark.width), point: part(Number(x), Number(y)), covers: frame.left <= room.left + 1 && frame.right >= room.right - 1 && frame.top <= room.top + 1 && frame.bottom >= room.bottom - 1, width: Math.round(frame.width) };
}, [pin, at.x, at.y] as const);
const level = async (page: Page) => ((await page.locator('.nb-picture-out').count()) === 0 ? 'whole' : (await page.locator('.nb-picture-out').innerText()).trim());
/** Puts the cursor at the end of the paragraph that starts like this. */
const writeAfter = async (page: Page, start: string, text: string) => {
  await page.locator('.cm-line', { hasText: start }).first().click();
  await page.keyboard.press('End');
  await page.keyboard.type(text);
};

export const FILE: Check[] = [
  {
    name: 'file: saving and comments stay clear of the phone keyboard', at: '/at/projects/api/README.md', on: phone,
    async run(page) {
      await page.locator('.cm-content').tap();
      await page.setViewportSize({ width: 390, height: 490 });
      const bar = await boxOf(page, '.ed-keys');
      await page.keyboard.type('a');
      const saving = await boxOf(page, '.nb-history-top .nb-status');
      const comments = await boxOf(page, '.nb-foot .nb-panel-button');
      must(saving.x + saving.width <= comments.x, 'saving covers comments');
      must(Math.max(saving.y + saving.height, comments.y + comments.height) <= bar.y, 'keyboard covers the footer');
      await page.setViewportSize({ width: 390, height: 844 });
      await page.locator('.nb-tabbar').waitFor();
      await page.locator('.nb-foot .nb-panel-button').tap();
      await page.getByRole('dialog').waitFor();
    },
  },
  {
    name: 'file: the menu is the same everywhere', at: HERO, on: desktop,
    async run(page) {
      await shown(page);
      await page.locator('.nb-picture').click({ button: 'right', position: { x: 90, y: 90 } });
      const all = await menu(page);
      must(all.includes('Download') && all.includes('Rename') && !all.includes('Open'), `it has ${all.join(', ')}`);
      await page.locator('.nb-bar').getByRole('button', { name: 'More' }).click();
      same(await menu(page), all, 'button');
    },
  },
  {
    name: 'file: the history changes the picture, the address follows, and back', at: HERO, on: desktop,
    async run(page) {
      await shown(page);
      const now = await src(page);
      await slider(page).focus();
      await page.keyboard.press('Home');
      await page.getByText('Lee added it').waitFor();
      must((await src(page)) !== now, 'the picture did not change');
      await page.waitForFunction(() => location.search === '?rev=1');
      await page.reload();
      await page.getByText('Lee added it').waitFor();
      await page.getByRole('button', { name: 'Back to now' }).click();
      await until(page, async () => (await src(page)) === now, 'it is not the newest');
      await page.waitForFunction(() => location.search === '');
    },
  },
  {
    name: 'file: raster sampling follows physical pixel size at each zoom', at: '/at/projects/api', on: { ...desktop, ...still, deviceScaleFactor: 2 },
    async run(page) {
      const data = await page.evaluateHandle(async () => {
        const all = new DataTransfer();
        const canvas = document.createElement('canvas');
        for (const width of [16, 2400]) {
          canvas.width = width;
          canvas.height = width / 2;
          const blob = await new Promise<Blob>((resolve) => canvas.toBlob((png) => resolve(png!)));
          all.items.add(new File([blob], `test-${width}.png`, { type: 'image/png' }));
        }
        return all;
      });
      await page.locator('[role=rowgroup]').waitFor();
      await page.dispatchEvent('.nb-screen', 'dragenter', { dataTransfer: data });
      await page.dispatchEvent('.nb-screen', 'drop', { dataTransfer: data });
      const sample = (mode: string) => page.waitForFunction((want) => {
        const image = document.querySelector('.nb-picture-frame:not([data-side]) img');
        return image && getComputedStyle(image).imageRendering === want;
      }, mode);
      await page.getByRole('row').filter({ hasText: 'test-16.png' }).dblclick();
      await shown(page);
      await sample('pixelated');
      const fit = await boxOf(page, '.nb-picture-frame:not([data-side])');
      must(fit.width > 160 && Math.abs(fit.width - 2 * fit.height) < 1, 'texture did not fit proportionally');
      await page.goBack();
      await page.getByRole('row').filter({ hasText: 'test-2400.png' }).dblclick();
      await shown(page);
      await sample('auto');
      await page.keyboard.press('+');
      await sample('pixelated');
      await page.keyboard.press('0');
      await sample('auto');
    },
  },
  {
    name: 'file: a comment put on a picture that is still zooming lands where it was pressed', at: HERO, on: desktop,
    async run(page) {
      await shown(page);
      // What was under the mouse when it went down, as it was drawn right then.
      await page.evaluate(() => addEventListener('pointerdown', (e) => {
        const box = document.querySelector('.nb-picture-frame:not([data-side])')!.getBoundingClientRect();
        Object.assign(window, { pressed: [(e.clientX - box.left) / box.width, (e.clientY - box.top) / box.height, box.width] });
      }, true));
      for (const key of ['+', '+', '-']) {
        await page.getByRole('button', { name: 'Point at a spot in the picture' }).click();
        await page.getByText('Click the spot you mean').waitFor();
        const { x, y, width, height } = await boxOf(page, '.nb-picture');
        await page.mouse.move(x + width * 0.62, y + height * 0.4);
        const before = (await picture(page).boundingBox())?.width ?? 0;
        await page.keyboard.press(key);
        await page.mouse.down();
        await page.mouse.up();
        await page.waitForTimeout(700);
        const got = await page.evaluate(() => {
          const frame = document.querySelector('.nb-picture-frame:not([data-side])')!.getBoundingClientRect();
          const pin = document.querySelector('.nb-pin[data-draft]')!.getBoundingClientRect();
          const { pressed } = window as unknown as { pressed: [number, number, number] };
          return { pressed, pin: [(pin.left - frame.left) / frame.width, (pin.bottom - frame.top) / frame.height], after: frame.width };
        });
        // It was on its way, or this would show nothing.
        must(Math.abs(got.pressed[2] - got.after) > 1 || Math.abs(before - got.after) < 1, 'the picture was not moving any more');
        for (const i of [0, 1]) must(Math.abs((got.pin[i] ?? 0) - (got.pressed[i] ?? 0)) < 0.004, `after ${key} it is at ${got.pin}, and ${got.pressed} was pressed`);
        await page.getByRole('button', { name: 'Not about this' }).click();
      }
    },
  },
  ...[1, 2].map((deviceScaleFactor): Check => ({
    name: `file: a texture is sharp and a photo is smooth, at ${deviceScaleFactor}x`, at: '/at/projects/api', on: { ...desktop, ...still, deviceScaleFactor },
    async run(page) {
      const data = await page.evaluateHandle(async () => {
        const all = new DataTransfer();
        const draw = async (name: string, wide: number, high: number, at: (x: number, y: number) => string) => {
          const canvas = document.createElement('canvas');
          [canvas.width, canvas.height] = [wide, high];
          const on = canvas.getContext('2d')!;
          for (let x = 0; x < wide; x++) for (let y = 0; y < high; y++) { on.fillStyle = at(x, y); on.fillRect(x, y, 1, 1); }
          all.items.add(new File([await new Promise<Blob>((resolve) => canvas.toBlob((png) => resolve(png!)))], name, { type: 'image/png' }));
        };
        // Black beside white, so anything between them was made up.
        const board = (x: number, y: number) => ((x + y) % 2 ? '#fff' : '#000');
        await draw('texture.png', 16, 16, board);
        await draw('sheet.png', 256, 128, board);
        // As large as a photo, in stripes four pixels wide.
        await draw('photo.png', 2400, 1200, (x) => (x % 8 < 4 ? '#fff' : '#000'));
        return all;
      });
      await page.locator('[role=rowgroup]').waitFor();
      await page.dispatchEvent('.nb-screen', 'dragenter', { dataTransfer: data });
      await page.dispatchEvent('.nb-screen', 'drop', { dataTransfer: data });
      /** How much of what is on the screen is neither black nor white. */
      const gray = async () => {
        const shot = await picture(page).screenshot();
        return page.evaluate(async (png) => {
          const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
          const canvas = new OffscreenCanvas(image.width, image.height);
          const on = canvas.getContext('2d')!;
          on.drawImage(image, 0, 0);
          // The corners are round.
          const [w, h] = [image.width, image.height];
          const { data: all } = on.getImageData(w * 0.1, h * 0.1, w * 0.8, h * 0.8);
          let between = 0;
          for (let i = 0; i < all.length; i += 4) if ((all[i] ?? 0) > 40 && (all[i] ?? 0) < 215) between += 1;
          return between / (all.length / 4);
        }, shot.toString('base64'));
      };
      for (const name of ['texture.png', 'sheet.png']) {
        await page.getByRole('row').filter({ hasText: name }).dblclick();
        await shown(page);
        await page.waitForTimeout(300);
        const part = await gray();
        must(part < 0.02, `${Math.round(part * 100)}% of ${name} is blurred`);
        await page.goBack();
      }
      await page.getByRole('row').filter({ hasText: 'photo.png' }).dblclick();
      await shown(page);
      const way = () => picture(page).locator('img').evaluate((el) => getComputedStyle(el).imageRendering);
      same(await way(), 'auto', 'all of a photo');
      for (let i = 0; i < 6; i++) await page.keyboard.press('+');
      await page.waitForTimeout(300);
      same(await way(), 'pixelated', 'close to a photo');
    },
  })),
  {
    name: 'file: zooming keeps the point under the mouse, and pins on their spot', at: HERO, on: { ...desktop, ...still },
    async run(page) {
      await shown(page);
      const before = await lie(page);
      const box = await boxOf(page, '.nb-picture-frame');
      const at = { x: box.x + box.width * 0.6, y: box.y + box.height * 0.55 };
      const start = await lie(page, 'boats', at);
      await page.mouse.dblclick(at.x, at.y);
      same(await level(page), '2.5×', 'double click');
      const close = await lie(page, 'boats', at);
      same([close.point, close.pin, close.pinSize], [start.point, before.pin, before.pinSize], 'after zooming');
      must(close.covers, 'it does not cover the window');
      await page.mouse.move(at.x, at.y);
      await page.mouse.down();
      await page.mouse.move(at.x - 4000, at.y - 4000, { steps: 4 });
      await page.mouse.up();
      must((await lie(page)).covers, 'it can be moved out of the window');
      same((await lie(page)).pin, before.pin, 'pin after moving');
      await page.keyboard.press('Escape');
      same(await level(page), 'whole', 'Escape');
      await page.keyboard.press('+');
      same(await level(page), '1.5×', 'plus');
      await page.getByRole('button', { name: 'Show the whole picture' }).click();
      same(await level(page), 'whole', 'the button');
      // A comment that is out of sight comes in.
      await page.mouse.dblclick(box.x + 60, box.y + box.height - 60);
      await page.locator('.nb-panel').getByRole('button', { name: /^Sam: The headline/ }).click();
      const room = await boxOf(page, '.nb-picture');
      await until(page, async () => {
        const pin = await boxOf(page, '[data-pin=sky]');
        return pin.x > room.x && pin.x < room.x + room.width && pin.y > room.y && pin.y < room.y + room.height;
      }, 'the pin is out of sight');
    },
  },
  {
    name: 'file: two fingers and two taps zoom on a phone', at: '/at/photos/summer%202026/fog.jpg', on: { ...phone, ...still },
    async run(page) {
      await shown(page);
      const box = await boxOf(page, '.nb-picture-frame');
      const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
      await fingers(page, [[x - 40, y], [x - 120, y]], [[x + 40, y], [x + 120, y]]);
      await until(page, async () => (await level(page)) === '3×', `two fingers gave ${await level(page)}`);
      await fingers(page, [[x, y], [x - 900, y]]);
      must((await lie(page)).covers || (await lie(page)).width > box.width, 'it can be moved out of the window');
      // Right in the page and with times of their own, because on a busy machine
      // they are too far apart.
      await page.locator('.nb-picture-frame').first().evaluate((el, [clientX, clientY]) => {
        const start = performance.now();
        for (const [i, type] of ['pointerdown', 'pointerup', 'pointerdown', 'pointerup'].entries()) {
          const tap = new PointerEvent(type, { bubbles: true, pointerId: 7, pointerType: 'touch', isPrimary: true, clientX, clientY });
          Object.defineProperty(tap, 'timeStamp', { value: start + i * 60 });
          el.dispatchEvent(tap);
        }
      }, [x, y] as const);
      await until(page, async () => (await level(page)) === 'whole', 'two taps do not zoom out');
      same(await page.locator('[role=menu]').count(), 0, 'menus');
    },
  },
  {
    name: 'file: a comment lands on the right spot while zoomed in, and can be undone', at: HERO, on: { ...desktop, ...still },
    async run(page) {
      await shown(page);
      for (let i = 0; i < 2; i++) await page.keyboard.press('+');
      await page.getByRole('button', { name: 'Point at a spot in the picture' }).click();
      await page.getByText('Click the spot you mean').waitFor();
      const room = await boxOf(page, '.nb-picture');
      const at = { x: room.x + 220, y: room.y + 180 };
      const { point } = await lie(page, 'boats', at);
      await page.mouse.click(at.x, at.y);
      await page.getByText('On the spot you picked').waitFor();
      await page.waitForFunction(() => document.activeElement?.closest('.nb-compose'));
      await page.keyboard.type('Whose buoy is this?');
      await page.keyboard.press('Enter');
      // It is called `new` until the server has given it an ID.
      const pin = page.locator('.nb-picture [data-pin]:not([data-pin=new])').and(page.getByRole('button', { name: 'Sam: Whose buoy' }));
      await pin.waitFor();
      const id = await pin.getAttribute('data-pin');
      same((await lie(page, id ?? '')).pin, point, 'where it is');
      await page.getByRole('button', { name: 'Undo' }).click();
      await pin.waitFor({ state: 'detached' });
    },
  },
  {
    name: 'file: the keyboard can point at a spot', at: HERO, on: { ...desktop, ...still },
    async run(page) {
      await shown(page);
      await page.getByRole('button', { name: 'Point at a spot in the picture' }).focus();
      await page.keyboard.press('Enter');
      await page.getByText('Click the spot you mean').waitFor();
      for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowRight');
      await page.keyboard.press('Enter');
      await page.getByText('On the spot you picked').waitFor();
      same((await page.evaluate(() => { const pin = document.querySelector('.nb-pin[data-draft]')?.getBoundingClientRect(); const frame = document.querySelector('.nb-picture-frame')?.getBoundingClientRect(); return pin && frame ? Math.round(((pin.left - frame.left) / frame.width) * 10) / 10 : 0; })), 0.8, 'spot');
    },
  },
  {
    name: 'file: an old version comes back with one press, and undo takes it out', at: `${BRIEF}?rev=2`, on: desktop,
    async run(page) {
      await page.getByText('Sam added "Who it is for"').waitFor();
      const now = await textOf(page);
      await page.getByRole('button', { name: 'Bring this back' }).click();
      await until(page, async () => (await textOf(page)) !== now, 'the text is the same');
      await page.locator('.nb-canvas .cm-content', { hasText: 'Boathouse booking' }).waitFor();
      await page.getByRole('button', { name: 'Undo' }).click();
      await until(page, async () => (await textOf(page)) === now, 'it is not undone');
      await page.locator('.nb-canvas .cm-content', { hasText: 'Launch brief' }).waitFor();
    },
  },
  {
    name: 'file: words that somebody commented on are marked, and lead to the comment', at: BRIEF, on: desktop,
    async run(page) {
      const words = page.locator('.ed-talk-words', { hasText: 'about 140 of them' });
      await words.click();
      const remark = page.getByText('Is that people or boats?');
      await remark.waitFor();
      await page.locator('.ed-talk-words[data-on]', { hasText: 'about 140 of them' }).waitFor();
      // The other way round, from the list to the words.
      await page.getByRole('button', { name: /Yes, until March/ }).click();
      await page.locator('.ed-talk-words[data-on]', { hasText: 'Do we keep the phone line open' }).waitFor();
    },
  },
  {
    name: 'file: a comment on what somebody selects', at: BRIEF, on: desktop,
    async run(page) {
      const line = page.locator('.cm-line', { hasText: 'Payments. Dana still' });
      await line.click({ clickCount: 3 });
      await page.locator('.ed-talk-offer button').click();
      await page.locator('.nb-comments').getByText('Payments. Dana still').waitFor();
      await page.getByRole('textbox', { name: /comment/ }).first().fill('Is that still true?');
      await page.keyboard.press('Enter');
      await page.locator('.ed-talk-words', { hasText: 'Payments. Dana still' }).waitFor();
      const { items } = await wire<{ items: { place: { quote: string; from: number; words: string } }[] }>(page, 'comments', { ref: 'node:brief' });
      const place = items.map((one) => one.place).find((one) => one?.quote.startsWith('Payments.'));
      const text = await textOf(page);
      same(text.slice(place?.from ?? 0, (place?.from ?? 0) + (place?.quote.length ?? 0)), place?.quote ?? '', 'its place');
    },
  },
  {
    name: 'file: the field for a comment knows whether it is the first', at: '/at/projects/api/README.md', on: desktop,
    async run(page) {
      const field = (name: string) => page.locator('.nb-compose').getByRole('textbox', { name, exact: true });
      await field('Write the first comment').click();
      await page.keyboard.type('Is this still so?');
      await page.keyboard.press('Enter');
      await field('Write a comment').waitFor();
      // An address of ours in a comment has a name, and it can be pressed.
      await field('Write a comment').click();
      await page.keyboard.type('It began here: ');
      await page.evaluate(() => {
        const data = new DataTransfer();
        data.setData('text/plain', `${location.origin}/node/brief`);
        document.activeElement?.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
      });
      await page.locator('.nb-compose').getByText('launch brief').waitFor();
      await page.keyboard.press('Enter');
      await page.locator('.nb-talk').getByRole('link', { name: 'launch brief' }).click();
      await page.waitForURL(/launch%20brief\.md/);
      await page.goBack();
      await field('Write a comment').waitFor();
      must((await field('Write a comment').innerText()).includes('Write a comment'), 'it still says that it is the first');
    },
  },
  {
    name: 'file: an older version of a page shows what it changed', at: `${BRIEF}?rev=3`, on: desktop,
    async run(page) {
      await page.locator('.nb-canvas .ed-new').first().waitFor();
      must((await page.locator('.nb-canvas .cm-content').innerText()).length > 20, 'the page is empty');
      same(await page.locator('.nb-canvas .cm-content[contenteditable=true]').count(), 0, 'an old version can be changed');
    },
  },
  {
    name: 'file: typing saves by itself, once, and only what was typed', at: BRIEF, on: desktop,
    async run(page) {
      const before = await textOf(page);
      const versions = async () => (await wire<{ items: unknown[] }>(page, 'history', { ref: 'node:brief' })).items.length;
      const many = await versions();
      await writeAfter(page, 'Payments. Dana still', ' Until spring.');
      await page.getByRole('toolbar', { name: 'Formatting' }).waitFor();
      await until(page, async () => (await textOf(page)).includes('one season. Until spring.'), 'it was not saved');
      same(await textOf(page), before.replace('one season.', 'one season. Until spring.'), 'the rest of the file');
      same(await versions(), many + 1, 'versions');
      await page.getByText('Saving', { exact: true }).waitFor({ state: 'detached' });
      // Leaving saves what is not saved yet.
      await page.keyboard.type(' Maybe.');
      await page.locator('.nb-bar').getByRole('link', { name: 'api', exact: true }).click();
      await page.getByRole('heading', { name: 'api', level: 1, exact: true }).waitFor();
      await until(page, async () => (await textOf(page)).includes('Until spring. Maybe.'), 'leaving lost the last words');
    },
  },
  {
    name: 'file: two people in one text both keep their words', at: BRIEF, on: desktop,
    async run(page) {
      await writeAfter(page, 'Payments. Dana still', ' Mine.');
      const text = await textOf(page);
      await wire(page, 'write', { ref: 'node:brief', text: text.replace('# Launch brief', '# Launch plan') }, 'dana');
      await page.locator('.nb-canvas .cm-content', { hasText: 'Launch plan' }).waitFor();
      await until(page, async () => { const now = await textOf(page); return now.includes('# Launch plan') && now.includes('one season. Mine.'); }, `it says ${await textOf(page)}`);
      // The same line, at the same moment.
      await writeAfter(page, 'Payments. Dana still', ' Again.');
      await wire(page, 'write', { ref: 'node:brief', text: (await textOf(page)).replace('one season. Mine.', 'two seasons.') }, 'dana');
      await page.getByText('Yours is beside it, as launch brief (from Sam).md').waitFor();
      must((await textOf(page)).includes('two seasons.'), 'Dana lost their words');
      must((await textOf(page, '/projects/api/launch brief (from Sam).md')).includes('one season. Mine. Again.'), 'Sam lost their words');
      await page.locator('.nb-canvas .cm-content', { hasText: 'two seasons.' }).waitFor();
    },
  },
  {
    name: 'file: rich text is changed where it is read, and stays what another program wrote', at: '/at/projects/api', on: desktop,
    async run(page) {
      const RTF = String.raw`{\rtf1\ansi\ansicpg1252{\fonttbl\f0\fswiss Helvetica;}{\*\other thing}\pard\f0\fs24 The \b north\b0  jetty is closed.\par Ask Lee.\par}`;
      await page.evaluate((text) => (window as unknown as { wire: { run: (op: string, input: unknown) => Promise<unknown> } }).wire.run('create', { in: 'node:api', name: 'winter.rtf', text }), RTF);
      await page.locator('[role=row]:has(b:text-is("winter.rtf"))').dblclick();
      await page.locator('.nb-canvas .cm-line', { hasText: 'The north jetty is closed.' }).click();
      await page.keyboard.press('End');
      await page.keyboard.type(' Until M\u00e4rz.');
      const path = '/projects/api/winter.rtf';
      const want = RTF.replace('closed.', String.raw`closed. Until M\u228?rz.`);
      await until(page, async () => (await textOf(page, path)) === want, 'it was not saved, or more than that changed');
      await page.keyboard.press('ControlOrMeta+a');
      await page.getByRole('button', { name: 'Underline' }).click();
      await until(page, async () => (await textOf(page, path)).includes('\\ul '), 'the line under it was not saved');
      // The first version, and back.
      await page.getByRole('slider').first().focus();
      await page.keyboard.press('Home');
      await page.locator('.nb-canvas .cm-line', { hasText: /^The north jetty is closed\.$/ }).waitFor();
      await page.keyboard.press('End');
      await page.locator('.nb-canvas .cm-line', { hasText: 'Until M\u00e4rz.' }).waitFor();
    },
  },
  {
    name: 'file: after a look at an older version, what was just written is still there', at: BRIEF, on: desktop,
    async run(page) {
      await writeAfter(page, 'Payments. Dana still', ' Mine.');
      await until(page, async () => (await textOf(page)).includes('one season. Mine.'), 'it was not saved');
      const slider = page.getByRole('slider').first();
      await slider.focus();
      await page.keyboard.press('ArrowLeft');
      await page.waitForURL(/rev=/);
      await page.keyboard.press('End');
      await page.waitForURL((url) => !url.search.includes('rev='));
      await page.locator('.nb-canvas .cm-content', { hasText: 'one season. Mine.' }).waitFor();
      await writeAfter(page, 'Payments. Dana still', ' More.');
      await until(page, async () => (await textOf(page)).includes('one season. Mine. More.'), 'the older text was saved over it');
    },
  },
  {
    name: 'file: typing without a connection arrives later, all of it', at: BRIEF, on: desktop,
    async run(page) {
      await page.locator('.nb-canvas .cm-content').waitFor();
      await plug(page, false);
      await page.getByText('No connection.').waitFor();
      await writeAfter(page, 'Payments. Dana still', ' One.');
      await page.getByText('Waiting to send').waitFor();
      await page.waitForTimeout(1400);
      await page.keyboard.type(' Two.');
      await page.waitForTimeout(1400);
      await plug(page, true);
      await until(page, async () => (await textOf(page)).includes('one season. One. Two.'), 'it did not arrive');
      await page.getByText('Waiting to send').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'file: with only Read, nothing looks as if it could change', at: '/at/handbook.md?me=lee', on: desktop,
    async run(page) {
      await page.locator('.nb-canvas .cm-content').waitFor();
      same(await page.locator('.nb-canvas .cm-content').getAttribute('contenteditable'), 'false', 'editable');
      await page.getByText('You can read this. Commenting needs Write.').waitFor();
      same(await page.getByRole('textbox', { name: /comment/ }).count(), 0, 'fields for comments');
      await slider(page).focus();
      await page.keyboard.press('ArrowLeft');
      must(await page.getByRole('button', { name: 'Needs Write' }).isDisabled(), 'Lee can bring a version back');
    },
  },
  {
    name: 'file: the next picture, with a key, a button and a finger', at: '/at/photos/summer%202026/fog.jpg', on: { ...phone, ...still },
    async run(page) {
      await shown(page);
      const name = () => page.getByRole('heading', { level: 1 }).innerText();
      const first = await name();
      const next = async (why: string, from: string) => { await until(page, async () => (await name()) !== from, `${why} did nothing`); await shown(page); return name(); };
      await page.locator('body').press('ArrowRight');
      const second = await next('the key', first);
      const box = await boxOf(page, '.nb-picture-frame');
      await touch(page, box.x + 60, box.y + 100, { dx: 200 });
      same(await next('the finger', second), first, 'back at the first');
      await page.goBack();
      must(!page.url().includes('.jpg'), 'Back goes through every picture');
    },
  },
  {
    name: 'file: comments on a phone open over it, and a pin opens its own', at: HERO, on: phone,
    async run(page) {
      await shown(page);
      await page.getByRole('button', { name: 'Comments, 3' }).tap();
      await page.getByRole('dialog').getByText('On the version from 12 Dec').waitFor();
      await page.getByRole('dialog').getByRole('button', { name: 'Point at a spot in the picture' }).tap();
      await page.getByRole('dialog').waitFor({ state: 'detached' });
      await page.getByText('Tap the spot you mean').waitFor();
      await page.keyboard.press('Escape');
      await page.locator('[data-pin=boats]').tap();
      await page.getByRole('dialog').getByRole('textbox', { name: 'Reply' }).waitFor();
    },
  },
  {
    name: 'file: thrown away, it leads back to its folder, and undo brings it back', at: '/at/projects/api/README.md', on: desktop,
    async run(page) {
      await page.locator('.nb-bar').getByRole('button', { name: 'More' }).click();
      await page.getByRole('menuitem', { name: 'Move to trash' }).click();
      await page.getByRole('heading', { name: 'api', level: 1, exact: true }).waitFor();
      await page.getByRole('button', { name: 'Undo' }).click();
      await page.locator('[role=row]:has(b:text-is("README.md"))').waitFor();
    },
  },
  ...[HERO, BRIEF, `${BRIEF}?rev=2`, '/at/projects/api/contracts/lease%202026.pdf'].map((at): Check => ({
    name: `fits a small phone: ${decodeURIComponent(at)}`, at, on: { ...phone, viewport: { width: 320, height: 568 } },
    async run(page) {
      await page.waitForTimeout(300);
      same(await page.evaluate(() => document.documentElement.scrollWidth), 320, 'width');
    },
  })),
  {
    name: 'file: 342 versions, one after the other', at: '/at/handbook.md', on: desktop, alone: true,
    async run(page) {
      await page.locator('.nb-canvas .cm-content').waitFor();
      await slider(page).focus();
      const start = Date.now();
      for (let i = 0; i < 40; i++) await page.keyboard.press('ArrowLeft');
      await page.getByRole('button', { name: 'Back to now' }).waitFor();
      return `${Math.round((Date.now() - start) / 40)} ms a step`;
    },
  },
];
