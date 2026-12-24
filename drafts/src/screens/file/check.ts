import type { Page } from 'playwright';
import { desktop, phone } from '../../../tools/site.ts';
import { type Check, menu, must, same, touch } from '../../../tools/try.ts';

const HERO = '/projects/api/harbor at dusk.png';
const BRIEF = '/projects/api/launch brief.md';
const MENU = ['Share', 'Always sync', 'Remove from this Mac', 'Copy link', 'Rename', 'Move', 'Move to trash'];
const MANY = '/photos/archive/IMG_24017.jpg';

const slider = (page: Page) => page.getByRole('slider', { name: 'Version' });
const said = (page: Page) => page.locator('.file-said').innerText().then((text) => text.replace(/\s+/g, ' '));
/** The color at the top of the sky, which tells the drawings apart. */
const sky = (page: Page) => page.locator('.file-frame:not(.before, .after) stop').first().getAttribute('stop-color');
const title = (page: Page) => page.locator('.path h1').innerText();
/** Puts fingers on the screen, moves them, and lifts them. Each is a path. */
async function fingers(page: Page, ...paths: [from: [number, number], to: [number, number]][]) {
  const client = await page.context().newCDPSession(page);
  const at = (part: number) => paths.map(([from, to], id) => ({ id, x: from[0] + (to[0] - from[0]) * part, y: from[1] + (to[1] - from[1]) * part }));
  await client.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: at(0) });
  for (let i = 1; i <= 8; i++) await client.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: at(i / 8) });
  await client.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await page.waitForTimeout(350);
}
/** Where the picture and a pin are, and which part of the picture the pin and
 * a point on the screen are on. */
const lie = (page: Page, thread = 'boats', at = { x: 0, y: 0 }) => page.evaluate(([name, x, y]) => {
  const frame = document.querySelector('.file-frame:not(.before, .after)')?.getBoundingClientRect() ?? new DOMRect();
  const window = document.querySelector('.file-picture')?.getBoundingClientRect() ?? new DOMRect();
  const pin = document.querySelector(`.file-pin[data-thread="${name}"]`)?.getBoundingClientRect() ?? new DOMRect();
  const part = (px: number, py: number) => [Math.round(((px - frame.left) / frame.width) * 1000) / 1000, Math.round(((py - frame.top) / frame.height) * 1000) / 1000];
  return {
    pin: part(pin.left, pin.bottom), pinSize: Math.round(pin.width), point: part(Number(x), Number(y)),
    covers: frame.left <= window.left + 1 && frame.right >= window.right - 1 && frame.top <= window.top + 1 && frame.bottom >= window.bottom - 1,
    height: Math.round(window.height), width: Math.round(frame.width), left: Math.round(frame.left), top: Math.round(frame.top),
  };
}, [thread, at.x, at.y] as const);
const level = async (page: Page) => ((await page.locator('.file-zoom').count()) === 0 ? 'whole' : (await page.locator('.file-zoom').innerText()).trim());
const middle = async (page: Page, what: string) => {
  const box = await page.locator(what).first().boundingBox();
  must(box !== null, `no ${what}`);
  return { x: box.x + box.width / 2, y: box.y + box.height / 2, box };
};

export const FILE_CHECKS: Check[] = [
  {
    name: 'right-click, the button and the keyboard open the same menu', at: HERO, on: desktop,
    async run(page) {
      await page.locator('.file-picture').click({ button: 'right', position: { x: 90, y: 90 } });
      same(await menu(page), MENU, 'right-click');
      await page.getByRole('button', { name: 'More for' }).click();
      same(await menu(page), MENU, 'button');
      await page.getByRole('button', { name: 'More for' }).focus();
      await page.keyboard.press('Enter');
      same(await menu(page), MENU, 'keyboard');
    },
  },
  {
    name: 'right-click on text opens the menu, unless words are selected', at: BRIEF, on: desktop,
    async run(page) {
      await page.locator('.file-page .words').first().click({ button: 'right' });
      same(await menu(page), MENU, 'right-click');
      const word = { position: { x: 120, y: 14 } };
      await page.locator('.file-page .words').first().dblclick(word);
      await page.locator('.file-page .words').first().click({ ...word, button: 'right' });
      same(await page.locator('[role=menu]').count(), 0, 'menus over selected words');
    },
  },
  {
    name: 'touch and hold opens the menu on a picture and on a name', at: HERO, on: phone,
    async run(page) {
      const want = MENU.map((one) => one.replace('Mac', 'phone'));
      const picture = await middle(page, '.file-picture');
      await touch(page, picture.x, picture.y, { hold: 700 });
      same(await menu(page), want, 'holding the picture');
      const name = await middle(page, '.path h1');
      await touch(page, name.x, name.y, { hold: 700 });
      same(await menu(page), want, 'holding the name');
      must((await title(page)) === 'harbor at dusk.png', 'holding went somewhere');
    },
  },
  {
    name: 'dragging the history changes the picture, and back', at: HERO, on: desktop,
    async run(page) {
      const now = await sky(page);
      const { box } = await middle(page, '.file-rail');
      await page.mouse.move(box.x + box.width - 9, box.y + 15);
      await page.mouse.down();
      await page.mouse.move(box.x + box.width * 0.52, box.y + 15, { steps: 6 });
      must((await said(page)).startsWith('C Claude took out the dust 3 Dec'), `it says ${await said(page)}`);
      must((await sky(page)) !== now, 'the picture stayed the same');
      await page.mouse.move(box.x + 4, box.y + 15, { steps: 6 });
      await page.mouse.up();
      must((await said(page)).startsWith('L Lee added it 28 Nov'), `it says ${await said(page)}`);
      await page.getByRole('button', { name: 'Back to now' }).click();
      same(await sky(page), now, 'the picture');
    },
  },
  {
    name: 'zooming with the mouse and the keyboard, with pins on their spot', at: HERO, on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      const { box } = await middle(page, '.file-picture');
      const at = { x: box.x + 500, y: box.y + 500 };
      const before = await lie(page, 'boats', at);
      same([before.pin, before.pinSize], [[0.628, 0.6], 34], 'the pin at first');
      await page.mouse.dblclick(at.x, at.y);
      const close = await lie(page, 'boats', at);
      same([await level(page), close.point, close.pin, close.pinSize, close.covers], ['2.5×', before.point, before.pin, 34, true], 'after a double-click');
      await page.keyboard.press('ArrowRight');
      same(await title(page), 'harbor at dusk.png', 'the arrow keys left the picture');
      must((await lie(page)).left < close.left, 'the arrow keys did not move it');
      await page.mouse.dblclick(at.x, at.y);
      same(await level(page), 'whole', 'after another double-click');
      for (const key of ['+', '+', '-']) await page.keyboard.press(key);
      same(await level(page), '1.5×', 'after plus, plus, minus');
      await page.keyboard.press('0');
      same(await level(page), 'whole', 'after 0');
      for (let i = 0; i < 9; i++) await page.keyboard.press('+');
      same([await level(page), (await lie(page)).pin], ['8×', before.pin], 'as far as it goes');
      await page.getByRole('button', { name: 'Show the whole picture' }).click();
      same([await level(page), await lie(page, 'boats', at)], ['whole', before], 'back where it was');
    },
  },
  {
    name: 'zooming with a trackpad, and moving around', at: HERO,
    // On a sharper screen this browser halves what the wheel says.
    on: { ...desktop, deviceScaleFactor: 1, reducedMotion: 'reduce' },
    async run(page) {
      const { box } = await middle(page, '.file-picture');
      const at = { x: box.x + 200, y: box.y + 200 };
      const before = await lie(page, 'boats', at);
      await page.mouse.move(at.x, at.y);
      await page.keyboard.down('Control');
      for (let i = 0; i < 10; i++) {
        await page.mouse.wheel(0, -8);
        await page.waitForTimeout(20);
      }
      await page.keyboard.up('Control');
      await page.waitForTimeout(100);
      const close = await lie(page, 'boats', at);
      must(close.width > before.width * 2, `it is ${close.width} wide`);
      must(Math.abs((close.point[0] ?? 0) - (before.point[0] ?? 0)) < 0.004, 'what was under the pointer moved');
      await page.mouse.wheel(60, 40);
      await page.waitForTimeout(100);
      const moved = await lie(page);
      same([moved.left - close.left, moved.top - close.top], [-60, -40], 'moved by two fingers');
      await page.mouse.down();
      await page.mouse.move(at.x + 30, at.y + 20, { steps: 4 });
      await page.mouse.up();
      const dragged = await lie(page);
      same([dragged.left - moved.left, dragged.top - moved.top], [30, 20], 'moved by the mouse');
      await page.mouse.wheel(9000, 9000);
      await page.waitForTimeout(100);
      must((await lie(page)).covers, 'it went past its own edge');
      same(await page.evaluate(() => devicePixelRatio), 1, 'the page itself zoomed');
    },
  },
  {
    name: 'a comment lands on the right spot while zoomed in', at: `${HERO}?case=zoom`, on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      await page.getByRole('button', { name: 'Point at a spot' }).click();
      const { box } = await middle(page, '.file-picture');
      await page.mouse.move(box.x + 600, box.y + 300);
      await page.mouse.down();
      await page.mouse.move(box.x + 500, box.y + 260, { steps: 5 });
      await page.mouse.up();
      same(await page.locator('.file-placing').count(), 1, 'moving the picture also placed the comment');
      const at = { x: box.x + 210, y: box.y + 330 };
      const { point } = await lie(page, 'boats', at);
      await page.mouse.click(at.x, at.y);
      await page.keyboard.type('Whose buoy is this?');
      await page.keyboard.press('Enter');
      const thread = await page.getByRole('button', { name: 'Whose buoy' }).first().getAttribute('data-thread');
      same(await level(page), '2.5×', 'level');
      same((await lie(page, thread ?? '')).pin, point, 'its spot');
      await page.keyboard.press('Escape');
      await page.locator('body').click({ position: { x: 5, y: 500 } });
      await page.keyboard.press('0');
      same((await lie(page, thread ?? '')).pin, point, 'its spot on the whole picture');
    },
  },
  {
    name: 'an older version shows the same part, and a comment out of sight comes in', at: `${HERO}?case=zoom`, on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      const before = await lie(page);
      const now = await sky(page);
      await slider(page).focus();
      await page.keyboard.press('ArrowLeft');
      must((await sky(page)) !== now, 'the picture stayed the same');
      const after = await lie(page);
      same([await level(page), after.left, after.top], ['2.5×', before.left, before.top], 'the part in sight');
      await page.keyboard.press('ArrowRight');
      await page.locator('.file-side').getByRole('button', { name: 'Sam: The headline' }).click();
      const pin = await middle(page, '.file-pin[data-on]');
      const { box } = await middle(page, '.file-picture');
      must(pin.x > box.x && pin.x < box.x + box.width && pin.y > box.y && pin.y < box.y + box.height, 'the pin is out of sight');
    },
  },
  {
    name: 'two fingers zoom on a phone, using all the space, and one finger moves it', at: '/photos/summer 2026/fog.jpg', on: { ...phone, reducedMotion: 'reduce' },
    async run(page) {
      const { x, y } = await middle(page, '.file-strip');
      const rest = await lie(page);
      await fingers(page, [[x - 30, y], [x - 130, y]], [[x + 30, y], [x + 130, y]]);
      const close = await lie(page);
      same(await level(page), '4.3×', 'level');
      must(close.covers && close.height > 560, `it fills ${close.height} pixels, and ${close.covers ? 'covers' : 'does not cover'} them`);
      await fingers(page, [[250, y], [110, y]]);
      same(await title(page), 'fog.jpg', 'moving it went to the next picture');
      same((await lie(page)).left, close.left - 140, 'moved by');
      await fingers(page, [[x - 130, y], [x - 20, y]], [[x + 130, y], [x + 20, y]]);
      same([await level(page), await lie(page)], ['whole', rest], 'after pinching back');
      await fingers(page, [[250, y], [100, y]]);
      same(await title(page), 'last swim.jpg', 'a swipe on the whole picture');
    },
  },
  {
    name: 'tapping twice zooms in and out on a phone', at: HERO, on: { ...phone, reducedMotion: 'reduce' },
    async run(page) {
      const { x, y } = await middle(page, '.file-strip');
      const twice = async () => {
        await page.touchscreen.tap(x - 60, y + 60);
        await page.touchscreen.tap(x - 60, y + 60);
        await page.waitForTimeout(400);
      };
      await twice();
      same(await level(page), '2.5×', 'after two taps');
      await twice();
      same(await level(page), 'whole', 'after two more');
      await page.touchscreen.tap(x - 60, y + 60);
      await page.waitForTimeout(500);
      await page.touchscreen.tap(x - 60, y + 60);
      same(await level(page), 'whole', 'after two slow ones');
    },
  },
  {
    name: 'the way out of zoom is never covered on a phone', at: `${HERO}?case=zoom&v=4`, on: { ...phone, reducedMotion: 'reduce' },
    async run(page) {
      const { x, y } = await middle(page, '.file-zoom');
      same(await page.evaluate(([px, py]) => document.elementFromPoint(px, py)?.closest('button')?.className, [x, y] as const), 'file-zoom glass', 'what is on top there');
      await page.touchscreen.tap(x, y);
      same(await level(page), 'whole', 'after a tap on it');
    },
  },
  {
    name: 'a zoomed picture with one version reaches down to the bar', at: MANY, on: { ...phone, reducedMotion: 'reduce' },
    async run(page) {
      const rest = await lie(page);
      for (let i = 0; i < 3; i++) await page.keyboard.press('+');
      const gap = await page.evaluate(() => {
        const [picture, bar] = ['.file-picture', '.file-dock'].map((one) => document.querySelector(one)?.getBoundingClientRect() ?? new DOMRect());
        return Math.round((bar?.top ?? 0) - (picture?.bottom ?? 0));
      });
      must((await lie(page)).covers && gap >= 0 && gap <= 20, `${gap} pixels are left`);
      await page.keyboard.press('0');
      same(await lie(page), rest, 'back where it was');
    },
  },
  {
    name: 'zooming stays smooth', at: HERO, on: desktop, alone: true,
    async run(page) {
      const { x, y } = await middle(page, '.file-picture');
      await page.mouse.move(x, y);
      await page.evaluate(() => {
        const times: number[] = [];
        let last = performance.now();
        const tick = (now: number) => { times.push(now - last); last = now; requestAnimationFrame(tick); };
        requestAnimationFrame(tick);
        Object.assign(window, { times });
      });
      await page.keyboard.down('Control');
      for (let i = 0; i < 160; i++) await page.mouse.wheel(0, i % 80 < 40 ? -5 : 5);
      await page.keyboard.up('Control');
      const times = (await page.evaluate(() => (window as unknown as { times: number[] }).times.slice(2))).sort((a, b) => a - b);
      const at = (part: number) => Math.round((times[Math.floor((times.length - 1) * part)] ?? 0) * 10) / 10;
      must(at(0.5) < 34, `a frame takes ${at(0.5)} ms`);
      return `${times.length} frames, ${at(0.5)} ms typical, ${at(0.95)} ms slowest 5%`;
    },
  },
  {
    name: 'people can open what is in their own folder, and others cannot', at: '/users/sam/journal/december.md', on: desktop,
    async run(page) {
      await page.getByText('Cold enough that the ropes are stiff.').waitFor();
      same(await page.locator('.file-does .face').allInnerTexts(), ['S'], 'who has it');
      await page.goto(`${page.url()}?as=dana`);
      await page.getByText('You cannot open december.md').waitFor();
      await page.getByText('Sam decides who can.').waitFor();
    },
  },
  {
    name: 'an old version comes back with one press, and undo takes it out', at: `${BRIEF}?v=7`, on: desktop,
    async run(page) {
      same(await page.locator('.file-page .title:not(.gone)').innerText(), 'Launch brief', 'title in version 7');
      await slider(page).focus();
      await page.keyboard.press('ArrowLeft');
      same(await page.locator('.file-page .title:not(.gone)').innerText(), 'Boathouse booking', 'title in version 6');
      must((await page.locator('.file-page ins').count()) > 0, 'nothing shows what changed');
      await page.getByRole('button', { name: 'Bring this back' }).click();
      must((await said(page)).startsWith('S Sam brought back 21 Dec'), `it says ${await said(page)}`);
      same(await slider(page).getAttribute('max'), '8', 'versions after');
      same(await page.locator('.file-page .title:not(.gone)').innerText(), 'Boathouse booking', 'title after');
      await page.getByRole('button', { name: 'Undo' }).click();
      same(await slider(page).getAttribute('max'), '7', 'versions after undo');
      same(await page.locator('.file-page .title:not(.gone)').innerText(), 'Launch brief', 'title after undo');
    },
  },
  {
    name: 'the tree knows about a version that came back', at: `${HERO}?v=1`, on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Bring this back' }).click();
      await page.locator('.path a', { hasText: 'api' }).click();
      const row = page.locator('[role=row]:has(b:text-is("harbor at dusk.png"))');
      same(await row.locator('.changed').innerText(), 'Sam, just now', 'changed');
    },
  },
  {
    name: 'a comment goes on a spot, and can be undone', at: HERO, on: desktop,
    async run(page) {
      same(await page.locator('.file-pin').count(), 2, 'pins');
      await page.getByRole('button', { name: 'Point at a spot' }).click();
      await page.locator('.file-placing').click({ position: { x: 200, y: 120 } });
      await page.keyboard.type('Too bright here');
      await page.keyboard.press('Enter');
      const pin = page.getByRole('button', { name: 'Sam: Too bright here' }).first();
      await pin.waitFor();
      same(await page.locator('.file-pin').count(), 3, 'pins after');
      await page.getByRole('button', { name: 'Undo' }).click();
      same(await page.locator('.file-pin').count(), 2, 'pins after undo');
    },
  },
  {
    name: 'the keyboard can point at a spot too', at: HERO, on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Point at a spot' }).focus();
      await page.keyboard.press('Enter');
      await page.keyboard.press('ArrowRight');
      await page.keyboard.press('Shift+ArrowUp');
      await page.keyboard.press('Enter');
      await page.keyboard.type('Here');
      await page.keyboard.press('Enter');
      const at = await page.locator('.file-pin').last().getAttribute('style');
      same(at?.replace(/\s/g, ''), 'left:52%;top:40%;', 'spot');
    },
  },
  {
    name: 'a comment goes on selected words', at: BRIEF, on: desktop,
    async run(page) {
      await page.locator('.file-page .part').nth(2).dblclick({ position: { x: 20, y: 10 } });
      await page.locator('.file-quoting').click();
      await page.keyboard.type('Can it?');
      const writing = await page.locator('.file-compose').boundingBox();
      must(writing !== null && writing.height < 90, `the box is ${writing?.height} tall for one line`);
      await page.keyboard.press('Enter');
      await page.getByText('Comment added').waitFor();
      await page.locator('.file-talk').getByText('Can it?', { exact: true }).waitFor();
      same(await page.locator('.file-page .part').nth(2).locator('mark').innerText(), 'What', 'marked words');
      same(await page.locator('.file-page .part mark').count(), 1, 'places marked');
      const box = await page.locator('.file-compose').boundingBox();
      must(box !== null && box.height < 60, 'the box did not empty');
    },
  },
  {
    name: 'a comment shows its place, even on an older picture', at: HERO, on: desktop,
    async run(page) {
      const talk = (text: string) => page.locator('.file-side').getByRole('button', { name: text });
      await talk('Lee: Can we lose').click();
      same(await page.locator('.file-pin[data-on]').getAttribute('data-thread'), 'boats', 'lit pin');
      await talk('Claude: On a phone').click();
      must((await said(page)).startsWith('D Dana made it warmer 12 Dec'), `it says ${await said(page)}`);
      same(await page.locator('.file-pin[data-on]').getAttribute('data-thread'), 'mast', 'lit pin');
    },
  },
  {
    name: 'with only Read, comments can be read and not written', at: '/handbook.md?as=lee', on: desktop,
    async run(page) {
      await page.getByText('There is a pen on a string now.').waitFor();
      await page.getByText('Commenting and editing need Write.').waitFor();
      same(await page.locator('textarea').count(), 0, 'places to write');
      same(await page.getByRole('button', { name: 'Edit' }).count(), 0, 'edit buttons');
      await page.locator('.file-page .words').first().dblclick({ position: { x: 90, y: 14 } });
      must((await page.evaluate(() => getSelection()?.toString().trim())) !== '', 'nothing was selected');
      await page.waitForTimeout(300);
      same(await page.locator('.file-quoting').count(), 0, 'offers to comment');
      await slider(page).focus();
      await page.keyboard.press('ArrowLeft');
      must(await page.getByRole('button', { name: 'Needs Write' }).isDisabled(), 'Lee can bring a version back');
      await page.getByRole('button', { name: 'More for' }).click();
      same(await page.locator('[role=menuitem][data-disabled] span').allInnerTexts(), ['Rename', 'Move', 'Move to trash'], 'dimmed');
    },
  },
  {
    name: 'picking one of two versions keeps the other in the history', at: '/projects/boathouse/budget.md', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Keep yours' }).click();
      same(await slider(page).getAttribute('max'), '3', 'versions');
      await page.getByText('9,150 with the gutters').waitFor();
      await page.keyboard.press('Tab');
      await slider(page).focus();
      await page.keyboard.press('ArrowLeft');
      await page.getByText('A second ladder').waitFor();
      await page.getByRole('button', { name: 'Undo' }).click();
      await page.getByRole('button', { name: 'Keep both' }).click();
      await page.locator('.path a', { hasText: 'boathouse' }).click();
      await page.locator('[role=row]:has(b:text-is("budget, Sam.md"))').waitFor();
      same(await page.getByText('Two versions, pick one').count(), 0, 'still unresolved');
    },
  },
  {
    name: 'going through 50,000 pictures without leaving', at: MANY, on: desktop, alone: true,
    async run(page) {
      await page.keyboard.press('ArrowRight');
      same(await title(page), 'IMG_24018.jpg', 'after an arrow key');
      await page.getByRole('button', { name: 'Next picture' }).click();
      await page.keyboard.press('Enter');
      same(await title(page), 'IMG_24020.jpg', 'after a press and Enter');
      const each = await page.evaluate(async () => {
        const times: number[] = [];
        for (let i = 0; i < 60; i++) {
          const start = performance.now();
          dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight' }));
          await new Promise((done) => requestAnimationFrame(() => setTimeout(done)));
          times.push(performance.now() - start);
        }
        return times.sort((a, b) => a - b);
      });
      same(await title(page), 'IMG_24080.jpg', 'after 60 more');
      const typical = Math.round(each[30] ?? 0);
      const worst = Math.round(each[59] ?? 0);
      must(typical < 50, `a step takes ${typical} ms`);
      await page.locator('.path a', { hasText: 'archive' }).click();
      const tile = page.locator('[role=option][aria-selected=true]');
      await tile.waitFor();
      same(await tile.getAttribute('aria-label'), 'IMG_24080.jpg', 'chosen in the folder');
      must(await tile.evaluate((el) => el.getBoundingClientRect().top > 0 && el.getBoundingClientRect().bottom < innerHeight), 'it is out of sight');
      return `${typical} ms a step, ${worst} ms worst`;
    },
  },
  {
    name: 'a finger moves on to the next picture', at: '/photos/summer 2026/fog.jpg', on: phone,
    async run(page) {
      const swipe = async (dx: number) => {
        const client = await page.context().newCDPSession(page);
        const at = (x: number) => [{ x, y: 380 }];
        await client.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: at(200) });
        for (let i = 1; i <= 8; i++) await client.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: at(200 + (dx * i) / 8) });
        await client.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
        await page.waitForTimeout(400);
      };
      await swipe(-150);
      same(await title(page), 'last swim.jpg', 'after a swipe left');
      await swipe(150);
      same(await title(page), 'fog.jpg', 'after a swipe right');
      await swipe(30);
      same(await title(page), 'fog.jpg', 'after a short one');
      same(await page.locator('[role=menu]').count(), 0, 'menus');
    },
  },
  {
    name: '342 versions, one at a time and all at once', at: '/handbook.md', on: desktop, alone: true,
    async run(page) {
      await page.getByRole('button', { name: 'One version earlier' }).click();
      same(await slider(page).inputValue(), '340', 'one earlier');
      await slider(page).focus();
      await page.keyboard.press('Home');
      must((await said(page)).startsWith('D Dana added it 4 Mar 2024'), `it says ${await said(page)}`);
      const { box } = await middle(page, '.file-rail');
      await page.mouse.move(box.x + 9, box.y + 15);
      await page.mouse.down();
      await page.evaluate(() => {
        const times: number[] = [];
        let last = performance.now();
        const tick = (now: number) => { times.push(now - last); last = now; requestAnimationFrame(tick); };
        requestAnimationFrame(tick);
        Object.assign(window, { times });
      });
      for (let i = 0; i <= 120; i++) await page.mouse.move(box.x + 9 + ((box.width - 18) * i) / 120, box.y + 15);
      await page.mouse.up();
      const times = (await page.evaluate(() => (window as unknown as { times: number[] }).times.slice(2))).sort((a, b) => a - b);
      same(await slider(page).inputValue(), '341', 'at the end');
      const typical = Math.round((times[Math.floor(times.length / 2)] ?? 0) * 10) / 10;
      const slow = Math.round((times[Math.floor(times.length * 0.95)] ?? 0) * 10) / 10;
      must(typical < 34, `a frame takes ${typical} ms`);
      const shown = await page.locator('.file-marks rect').count();
      return `${shown} marks, ${typical} ms typical, ${slow} ms slowest 5%`;
    },
  },
  {
    name: 'the change is in sight on a long page', at: '/handbook.md?v=211', on: phone,
    async run(page) {
      const { y } = await middle(page, '.file-page ins');
      must(y > 60 && y < 600, `it is at ${Math.round(y)}`);
    },
  },
  {
    name: 'someone writing out of sight is one tap away', at: BRIEF, on: phone,
    async run(page) {
      await page.getByRole('button', { name: 'Claude is writing below' }).tap();
      await page.locator('.file-elsewhere').waitFor({ state: 'detached' });
      await page.waitForTimeout(700);
      const { y } = await middle(page, '.file-caret');
      must(y > 60 && y < 640, `the caret is at ${Math.round(y)}`);
    },
  },
  {
    name: 'comments open in a flyout on a phone, and a swipe closes it', at: HERO, on: phone,
    async run(page) {
      await page.getByRole('button', { name: 'Comments and activity' }).tap();
      const sheet = page.getByRole('dialog');
      await sheet.waitFor();
      await page.waitForTimeout(450);
      const box = await sheet.boundingBox();
      must(box !== null, 'no flyout');
      await touch(page, 195, box.y + 20, { dy: 220 });
      await sheet.waitFor({ state: 'detached' });
      await page.getByRole('button', { name: 'Lee: Can we lose' }).tap();
      await sheet.waitFor();
      same(await sheet.locator('.file-talk[data-on] textarea').count(), 1, 'places to reply');
      await page.waitForTimeout(450);
      await page.touchscreen.tap(195, 60);
      await sheet.waitFor({ state: 'detached' });
    },
  },
  {
    name: 'sharing opens over the file and closing it stays there', at: `${HERO}?v=2`, on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Who has access' }).click();
      await page.getByRole('dialog').waitFor();
      must(page.url().includes('share'), 'the address does not say so');
      await page.keyboard.press('Escape');
      await page.getByRole('dialog').waitFor({ state: 'detached' });
      must((await said(page)).startsWith('L Lee straightened'), 'the version was lost');
    },
  },
  {
    name: 'renaming and moving keep the file open', at: BRIEF, on: desktop,
    async run(page) {
      await page.keyboard.press('F2');
      await page.keyboard.type('launch plan');
      await page.keyboard.press('Enter');
      same(await title(page), 'launch plan.md', 'name');
      must(page.url().endsWith('/projects/api/launch%20plan.md'), `the address is ${page.url()}`);
      await page.getByRole('button', { name: 'More for' }).click();
      await page.getByRole('menuitem', { name: 'Move', exact: true }).click();
      await page.getByRole('dialog').getByRole('button', { name: 'contracts' }).click();
      await page.getByRole('dialog').getByRole('button', { name: 'Move here' }).click();
      await page.locator('.path a', { hasText: 'contracts' }).waitFor();
      same(await title(page), 'launch plan.md', 'name after moving');
      await page.getByRole('button', { name: 'More for' }).click();
      await page.getByRole('menuitem', { name: 'Move to trash' }).click();
      await page.getByRole('heading', { name: 'contracts', level: 1 }).waitFor();
      same(await page.locator('[role=row]:has(b:text-is("launch plan.md"))').count(), 0, 'rows with its name');
    },
  },
  {
    name: 'offline, a comment waits', at: `${BRIEF}?case=offline`, on: desktop,
    async run(page) {
      await page.getByRole('textbox', { name: 'Write a comment' }).fill('Friday works');
      await page.keyboard.press('Enter');
      await page.getByText('Waiting to send').waitFor();
      must(await slider(page).isDisabled(), 'older versions open without a connection');
      same(await page.locator('.file-caret').count(), 0, 'people typing');
    },
  },
  {
    name: 'opening a file brings it to this device', at: MANY, on: desktop,
    async run(page) {
      await page.locator('.keep').getByText('On this Mac').waitFor();
    },
  },
  {
    name: 'the keyboard reaches everything, and it shows', at: HERO, on: desktop,
    async run(page) {
      const seen: string[] = [];
      for (let i = 0; i < 60; i++) {
        await page.keyboard.press('Tab');
        const one = await page.evaluate(() => {
          const el = document.activeElement;
          if (!(el instanceof HTMLElement) || el === document.body) return null;
          const knob = el.matches('.file-rail input') ? el.parentElement?.querySelector('.file-knob') : el.matches('textarea') ? el.closest('.file-compose') : el;
          const style = knob ? getComputedStyle(knob) : null;
          const shows = style !== null && (style.outlineStyle !== 'none' || style.boxShadow !== 'none');
          return { name: el.getAttribute('aria-label') ?? el.innerText ?? '', shows };
        });
        if (!one) break;
        must(one.shows, `focus does not show on ${one.name}`);
        seen.push(one.name.replace(/\n/g, ' '));
      }
      for (const want of ['Who has access', 'More for', 'Comments and activity', 'Lee: Can we lose', 'Version', 'Write a comment', 'Point at a spot', 'Done with this', 'Show it as it was', 'Show all']) {
        must(seen.some((one) => one.includes(want)), `Tab never reached ${want}. It reached ${seen.join(' | ')}`);
      }
    },
  },
  {
    name: 'follows the system theme while open', at: BRIEF, on: { ...desktop, colorScheme: 'light' },
    async run(page) {
      const look = () => page.evaluate(() => [getComputedStyle(document.body).backgroundColor, getComputedStyle(document.querySelector('.file-page') ?? document.body).color].join());
      const light = await look();
      await page.emulateMedia({ colorScheme: 'dark' });
      must((await look()) !== light, 'the colors stayed the same');
    },
  },
  {
    name: 'nothing moves with reduced motion', at: BRIEF, on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      const text = () => page.locator('.file-page').innerText();
      const before = await text();
      await page.waitForTimeout(500);
      same(await text(), before, 'the text');
      await slider(page).focus();
      await page.keyboard.press('ArrowLeft');
      same(await page.evaluate(() => document.getAnimations().length), 0, 'animations');
    },
  },
  ...[HERO, `${BRIEF}?v=6`, '/handbook.md?v=211', '/projects/boathouse/budget.md', MANY].map((at): Check => ({
    name: `fits a small phone, ${at.split('/').at(-1)}`, at, on: { ...phone, viewport: { width: 320, height: 568 } },
    async run(page) {
      same(await page.evaluate(() => document.documentElement.scrollWidth), 320, 'width');
      same(await page.locator('.file-scroll').evaluate((el) => el.scrollWidth - el.clientWidth), 0, 'sideways');
    },
  })),
];
