import { desktop, phone } from './site.ts';
import { boxOf, type Check, menu, must, part, rest, same, scrollFrames, touch } from './try.ts';

const row = (name: string) => `[role=row]:has(b:text-is("${name}"))`;
const ENTRIES = ['Open', 'Share', 'Always sync', 'Copy link', 'Rename', 'Move', 'Move to trash'];
const lanes = (page: import('playwright').Page) => page.locator('[data-lane]').evaluateAll((all) => Object.fromEntries(all.map((one) => [one.getAttribute('data-lane'), [...one.querySelectorAll('[data-card]')].map((card) => card.getAttribute('data-card'))])));

/** The channel with 100,000 messages. */
const channel = (page: import('playwright').Page) => ({
  does: (what: 'older' | 'newer' | 'add' | 'goTo', to?: number) => page.evaluate(([name, number]) => (window as unknown as { channel: Record<string, (to?: number) => void> }).channel[String(name)]?.(number as number), [what, to] as const),
  /** Where it stands. While the page comes in, it is up to 10 pixels lower. */
  place: async (id: string) => {
    await rest(page);
    return page.locator(`[data-message=${id}]`).boundingBox();
  },
  /** Whatever is in the middle of the window. */
  inSight: async () => {
    await rest(page);
    return page.evaluate(() => {
      const all = [...document.querySelectorAll<HTMLElement>('[data-message]')];
      return all.find((one) => one.getBoundingClientRect().top > innerHeight / 3)?.dataset.message ?? '';
    });
  },
});

export const CHECKS: Check[] = [
  {
    name: 'menu: right-click, the button and the keyboard open the same one', at: '/screen/tree', on: desktop,
    async run(page) {
      await page.locator(row('contracts')).click({ button: 'right' });
      same(await menu(page), ENTRIES, 'right-click');
      await page.locator(row('contracts')).getByRole('button', { name: 'More' }).click();
      same(await menu(page), ENTRIES, 'button');
      await page.getByRole('treegrid').focus();
      await page.keyboard.press('Shift+F10');
      same(await menu(page), ENTRIES, 'keyboard');
    },
  },
  {
    name: 'menu: says why something cannot be done, and shows the command', at: '/screen/tree', on: desktop,
    async run(page) {
      await page.locator(row('code')).click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Move Needs Admin' }).waitFor();
      must(await page.getByRole('menuitem', { name: 'Move Needs Admin' }).isDisabled(), 'it can be pressed');
      await page.getByRole('menuitem', { name: 'Share' }).hover();
      await page.getByText('nbk share "code"').waitFor();
    },
  },
  {
    name: 'menu: touch and hold opens it, a tap opens the thing', at: '/screen/tree', on: phone,
    async run(page) {
      const box = await boxOf(page, row('contracts'));
      await touch(page, box.x + 120, box.y + 20, { hold: 700 });
      same(await menu(page), ENTRIES, 'hold');
      same(await page.locator('.nb-notice').count(), 0, 'things opened by holding');
      await touch(page, box.x + 120, box.y + 20);
      await page.getByText('Opened contracts').waitFor();
    },
  },
  ...[desktop, phone].map((on): Check => ({
    name: `list: rows are put in order ${on === phone ? 'with a finger' : 'with a mouse and with keys'}, and stay there`, at: '/sheet/lists', on,
    async run(page) {
      const list = page.getByRole('list', { name: 'Questions' });
      const order = () => list.locator('b').allInnerTexts();
      const grip = (name: string) => list.getByRole('button', { name: `Move ${name}`, exact: true });
      await grip('Name').scrollIntoViewIfNeeded();
      const at = (await grip('Name').boundingBox())!;
      const [x, y] = [at.x + at.width / 2, at.y + at.height / 2];
      const far = (await list.locator('[data-row]').first().boundingBox())!.height * 2.2;
      if (on === phone) await touch(page, x, y, { dy: far, hold: 50 });
      else {
        await page.mouse.move(x, y);
        await page.mouse.down();
        await page.mouse.move(x, y + far, { steps: 8 });
        await page.mouse.up();
      }
      same(await order(), ['Do you come?', 'What do you eat?', 'Name'], 'after dragging the first to the end');
      if (on === phone) return;
      // A browser may leave out the last bit of the way. Letting go says where.
      await grip('Name').evaluate((one, back) => {
        const from = one.getBoundingClientRect();
        const at = (type: string, y: number) => one.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, button: 0, pointerId: 1, clientX: from.left + 5, clientY: from.top + 5 + y }));
        one.setPointerCapture = () => {};
        at('pointerdown', 0);
        at('pointermove', -10);
        at('pointerup', -back);
      }, far);
      same(await order(), ['Name', 'Do you come?', 'What do you eat?'], 'after letting go further up than the last step');
      await grip('Name').focus();
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('ArrowDown');
      same(await order(), ['Do you come?', 'What do you eat?', 'Name'], 'after two steps down with the keys');
      await page.keyboard.press('ArrowUp');
      await page.keyboard.press('ArrowUp');
      same(await order(), ['Name', 'Do you come?', 'What do you eat?'], 'after two steps up with the keys');
    },
  })),
  {
    name: 'browse: scrolling with a finger does nothing else', at: '/screen/pictures', on: phone,
    async run(page) {
      await touch(page, 180, 600, { dy: -300, hold: 700 });
      same(await page.locator('[role=menu]').count(), 0, 'menus');
      must((await page.locator('.nb-scroll').evaluate((el) => el.scrollTop)) > 100, 'it did not scroll');
    },
  },
  {
    name: 'browse: swiping a row does its action, and half a swipe does not', at: '/screen/tree', on: phone,
    async run(page) {
      const box = await boxOf(page, row('launch'));
      await touch(page, 300, box.y + 30, { dx: -50 });
      await page.waitForTimeout(80);
      same(await page.locator('.nb-notice').count(), 0, 'notices after half a swipe');
      await touch(page, 300, box.y + 30, { dx: -160 });
      await page.getByText('launch is in the trash').waitFor();
    },
  },
  {
    name: 'browse: the keyboard reaches everything', at: '/screen/tree', on: desktop,
    async run(page) {
      const list = page.getByRole('treegrid');
      for (let i = 0; i < 40 && !(await list.evaluate((el) => el === document.activeElement)); i++) await page.keyboard.press('Tab');
      must(await list.evaluate((el) => el === document.activeElement), 'Tab never reached the list');
      const at = () => page.locator('[role=row][aria-selected=true] b').innerText();
      await page.keyboard.press('Home');
      same(await at(), 'code', 'first row');
      must((await page.locator('[role=row][aria-selected=true]').evaluate((el) => getComputedStyle(el).boxShadow)) !== 'none', 'the row with focus looks like any other');
      await page.keyboard.press('ArrowRight');
      await page.keyboard.press('ArrowRight');
      same(await at(), 'src', 'inside code');
      await page.keyboard.press('ArrowLeft');
      await page.keyboard.press('ArrowLeft');
      same(await page.locator(row('code')).getAttribute('aria-expanded'), 'false', 'closed again');
      await page.keyboard.type('sur');
      same(await at(), 'survey.pdf', 'typing a name');
      await page.keyboard.press('F2');
      await page.keyboard.type('depths');
      await page.keyboard.press('Enter');
      await page.getByText('Renamed to depths.pdf').waitFor();
      await page.keyboard.press('Backspace');
      await page.getByText('survey.pdf is in the trash').waitFor();
    },
  },
  {
    name: 'browse: several can be marked, and share one menu', at: '/screen/tree', on: desktop,
    async run(page) {
      await page.locator(row('contracts')).click();
      await page.locator(row('launch')).click({ modifiers: ['Shift'] });
      same(await page.locator('[role=row][data-marked]').count(), 3, 'marked rows');
      await page.locator(row('interviews')).click({ button: 'right' });
      same(await menu(page), ['Move to trash'], 'menu');
      await page.locator(row('budget.md')).click();
      same(await page.locator('[role=row][data-marked]').count(), 0, 'marked rows after a click');
    },
  },
  {
    name: 'path: slash lets you type one', at: '/screen/tree', on: desktop,
    async run(page) {
      await page.keyboard.press('/');
      await page.keyboard.type('con');
      await page.getByRole('option', { name: 'contracts/' }).waitFor();
      await page.keyboard.press('Tab');
      same(await page.getByRole('combobox', { name: 'Path' }).inputValue(), '/projects/api/contracts/', 'completed');
      await page.keyboard.press('Escape');
      await page.getByRole('heading', { name: 'api', level: 1 }).waitFor();
    },
  },
  {
    name: 'drop: a file on a folder says where it goes', at: '/screen/tree', on: desktop,
    async run(page) {
      const data = await page.evaluateHandle(() => {
        const all = new DataTransfer();
        all.items.add(new File(['x'], 'tide table.txt'));
        return all;
      });
      await page.dispatchEvent(row('contracts'), 'dragenter', { dataTransfer: data });
      await page.getByText('Drop to add to /projects/api/contracts').waitFor();
      same(await page.locator('[role=row][data-target] b').innerText(), 'contracts', 'lit row');
    },
  },
  {
    name: 'board: a card can be dragged with a mouse', at: '/screen/board', on: desktop,
    async run(page) {
      const card = await boxOf(page, '[data-card=t2]');
      const target = await boxOf(page, '[data-card=t4]');
      await page.mouse.move(card.x + 40, card.y + 20);
      await page.mouse.down();
      await page.mouse.move(card.x + 60, card.y + 30, { steps: 3 });
      await page.mouse.move(target.x + 60, target.y + 6, { steps: 8 });
      await page.mouse.up();
      same((await lanes(page)).doing, ['t1', 't2', 't4'], 'Doing');
    },
  },
  {
    name: 'board: and with a finger after a short hold, and with the keyboard', at: '/screen/board', on: phone,
    async run(page) {
      const card = await boxOf(page, '[data-card=t2]');
      const last = await boxOf(page, '[data-card=t6]');
      await touch(page, card.x + 60, card.y + 30, { first: 350, dy: last.y + last.height - card.y, hold: 80 });
      same((await lanes(page)).todo, ['t3', 't6', 't2'], 'after the finger');
      await page.locator('[data-card=t3]').focus();
      for (const key of [' ', 'ArrowRight', ' ']) await page.keyboard.press(key);
      same((await lanes(page)).doing, ['t3', 't1', 't4'], 'after the keyboard');
      await page.getByText('is in Doing').waitFor({ state: 'attached' });
    },
  },
  {
    name: 'dialog: a click outside or Escape closes it, and focus comes back', at: '/sheet/do', on: desktop,
    async run(page) {
      const open = page.getByRole('button', { name: 'Open a dialog' });
      // With the keyboard: in Safari, a button that is clicked never has the focus.
      await open.press('Enter');
      await page.getByRole('dialog').waitFor();
      must(await page.getByRole('textbox', { name: 'Name' }).evaluate((el) => el === document.activeElement), 'the first field has no focus');
      await page.keyboard.press('Escape');
      await page.getByRole('dialog').waitFor({ state: 'detached' });
      // It comes back a moment after the dialog is gone.
      await page.waitForFunction(() => document.activeElement?.textContent === 'Open a dialog', undefined, { timeout: 2000 });
      await open.click();
      await page.getByRole('dialog').waitFor();
      await page.mouse.click(20, 400);
      await page.getByRole('dialog').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'dialog: a click right after opening counts, every time', at: '/sheet/do', on: desktop,
    async run(page) {
      for (let i = 0; i < 8; i++) {
        await page.getByRole('button', { name: 'Open a dialog' }).click();
        await page.getByRole('dialog').waitFor();
        await page.mouse.click(20, 400);
        await page.getByRole('dialog').waitFor({ state: 'detached', timeout: 1500 });
      }
    },
  },
  {
    name: 'dialog: on a phone it is a flyout, and a swipe down closes it', at: '/sheet/do', on: phone,
    async run(page) {
      await page.getByRole('button', { name: 'Open a dialog' }).tap();
      await page.getByRole('dialog').waitFor();
      await page.waitForTimeout(450);
      const box = await boxOf(page, '[role=dialog]');
      same(Math.round(box.y + box.height), 844, 'its bottom');
      await touch(page, 195, box.y + 30, { dy: 200 });
      await page.getByRole('dialog').waitFor({ state: 'detached' });
    },
  },
  {
    name: 'settings: what is typed counts on Enter, and what is wrong stays there', at: '/sheet/ask', on: desktop,
    async run(page) {
      const it = part(page, 'Settings: every kind of value');
      const first = it.getByRole('textbox', { name: 'lights › hours › 1' });
      await first.fill('many');
      await page.keyboard.press('Enter');
      await it.getByRole('alert').getByText('This has to be a number.').waitFor();
      same(await first.inputValue(), 'many', 'what was typed');
      await first.fill('7');
      await page.keyboard.press('Enter');
      same(await it.getByRole('alert').count(), 0, 'alerts');
      await it.getByRole('switch', { name: 'lights › enabled' }).click();
      await it.getByText('no', { exact: true }).waitFor();
      await it.getByRole('textbox', { name: 'title', exact: true }).fill('Dark');
      await page.keyboard.press('Escape');
      same(await it.getByRole('textbox', { name: 'title', exact: true }).inputValue(), 'Harbor lights', 'after Escape');
      const locked = part(page, 'Settings: only to read');
      same(await locked.locator('input, textarea').count(), 0, 'controls where it is only to read');
    },
  },
  {
    name: 'form: says what is missing, and goes there', at: '/sheet/ask', on: desktop,
    async run(page) {
      const form = part(page, 'Form: empty, press the button to see what is missing');
      await form.getByRole('button', { name: 'Make the event' }).click();
      await form.getByText('Title is needed').waitFor();
      await form.getByText('Starts is needed').waitFor();
      must(await form.getByRole('textbox', { name: 'Title' }).evaluate((el) => el === document.activeElement), 'the first wrong field has no focus');
      await page.keyboard.type('x');
      same(await form.getByText('Title is needed').count(), 0, 'the message after typing');
    },
  },
  {
    name: 'form: a value goes in where the cursor is', at: '/sheet/ask', on: desktop,
    async run(page) {
      const form = part(page, 'Form: with values to put in');
      const title = form.getByRole('textbox', { name: 'Title' });
      await title.click();
      await page.keyboard.press('End');
      await form.getByRole('button', { name: 'Put in' }).first().click();
      await page.getByRole('menuitem', { name: 'Subject of the mail' }).click();
      // The field has the focus again, with the value in it, and typing goes on
      // right behind it.
      await page.waitForFunction(() => document.activeElement instanceof HTMLInputElement && document.activeElement.value === 'New: {start.subject}');
      await page.keyboard.type('!');
      same(await title.inputValue(), 'New: {start.subject}!', 'the title after typing');
    },
  },
  {
    name: 'form: steps keep what was filled in', at: '/sheet/ask', on: desktop,
    async run(page) {
      const form = part(page, 'Form: in steps');
      await form.getByRole('textbox', { name: 'Title' }).fill('Regatta');
      await form.getByRole('button', { name: 'Calendar' }).click();
      await page.getByRole('option', { name: 'boats' }).click();
      await form.getByRole('button', { name: 'Next' }).click();
      await form.getByText('2 of 2').waitFor();
      await form.getByRole('button', { name: 'Back' }).click();
      same(await form.getByRole('textbox', { name: 'Title' }).inputValue(), 'Regatta', 'the title');
    },
  },
  {
    name: 'pick: finds by typing, and leaves out what cannot be picked', at: '/sheet/ask', on: desktop,
    async run(page) {
      const field = part(page, 'PickOne: picked, empty, not allowed').getByRole('button', { name: 'Status' }).first();
      await field.click();
      await page.getByRole('combobox', { name: 'Find status' }).fill('ne');
      must(await page.getByRole('option', { name: 'Never' }).isDisabled(), 'Never can be picked');
      await page.getByRole('combobox', { name: 'Find status' }).fill('harbor');
      await page.keyboard.press('Enter');
      await field.filter({ hasText: 'Waiting for the harbor' }).waitFor();
      // Typed and entered in one go, faster than anybody types.
      await field.click();
      await page.getByRole('combobox', { name: 'Find status' }).evaluate((el: HTMLInputElement) => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(el, 'done');
        el.dispatchEvent(new InputEvent('input', { bubbles: true }));
        el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
      });
      await field.filter({ hasText: 'Done' }).waitFor();
    },
  },
  {
    name: 'pick: a moment, by day and by typing the time', at: '/sheet/ask', on: desktop,
    async run(page) {
      const field = part(page, 'PickTime: a day, and a moment').getByRole('button', { name: 'Starts' });
      await field.click();
      await page.getByRole('dialog').getByRole('button', { name: 'Thu 31 Dec' }).click();
      await page.getByRole('textbox', { name: 'Time' }).fill('3:30pm');
      await page.keyboard.press('Enter');
      await field.filter({ hasText: 'Thu 31 Dec, 15:30' }).waitFor();
    },
  },
  {
    name: 'compose: offers people after @, and keeps new lines', at: '/screen/chat', on: desktop,
    async run(page) {
      const box = page.getByRole('textbox', { name: 'Message #harbor' });
      await box.click();
      await page.keyboard.type('ask @da');
      await page.getByRole('option', { name: 'Dana' }).waitFor();
      await page.keyboard.press('Enter');
      same(await box.inputValue(), 'ask @Dana ', 'after choosing');
      await page.keyboard.press('Shift+Enter');
      await page.keyboard.type('please');
      same(await box.inputValue(), 'ask @Dana \nplease', 'with a new line');
      await page.keyboard.press('Enter');
      same(await box.inputValue(), '', 'after sending');
    },
  },
  {
    name: 'thread: a stranger who is called like a user does not look like them', at: '/sheet/talk', on: desktop,
    async run(page) {
      const letter = page.locator('.nb-letter', { hasText: 'Please send the plans' });
      same(await letter.locator('.nb-face').getAttribute('data-is'), 'stranger', 'face');
      must((await letter.locator('header b').innerText()).includes('sam@elsewhere.example'), 'the address is not beside the name');
    },
  },
  {
    name: 'thread: starts at the newest message', at: '/screen/chat', on: { ...desktop, viewport: { width: 1200, height: 420 } },
    async run(page) {
      const gap = await page.locator('.nb-split-page .nb-scroll').evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
      must(gap < 2, `${gap} pixels from the end`);
    },
  },
  {
    name: 'long thread: opens at the first unread one, with read ones above it', at: '/screen/channel', on: desktop,
    async run(page) {
      const { place } = channel(page);
      const [first, view] = [await place('m99940'), await page.locator('.nb-scroll').boundingBox()];
      must(first !== null && view !== null, 'it is not there');
      const share = (first.y - view.y) / view.height;
      must(share > 0.2 && share < 0.45, `it is ${Math.round(share * 100)}% of the way down`);
    },
  },
  {
    name: 'long thread: what is in sight stays put while messages come and go on both sides', at: '/screen/channel', on: desktop,
    async run(page) {
      const { does, inSight, place } = channel(page);
      // In the middle, so both ends can come and go.
      await does('goTo', 41_000);
      await page.locator('[data-message=m41000]').waitFor();
      await page.waitForTimeout(150);
      let most = 0;
      for (const step of ['older', 'newer', 'newer', 'older', 'older', 'newer'] as const) {
        const id = await inSight();
        const before = await place(id);
        await does(step);
        await page.waitForTimeout(120);
        const after = await place(id);
        must(before !== null && after !== null, `${id} is gone after ${step}`);
        most = Math.max(most, Math.abs(after.y - before.y));
      }
      must(most <= 1, `it moved ${most} pixels`);
      return `moved ${most} pixels at most`;
    },
  },
  {
    name: 'long thread: scrolling up goes on and on, without a jump', at: '/screen/channel', on: desktop,
    async run(page) {
      await page.mouse.move(700, 400);
      let jump = 0;
      // Every frame, whatever was in sight before may only move by what was
      // scrolled.
      await page.evaluate(() => {
        const outer = document.querySelector('.nb-scroll');
        const jumps: number[] = [];
        let last = new Map<string, number>();
        const tick = () => {
          const now = new Map([...document.querySelectorAll<HTMLElement>('[data-message]')].map((el) => [el.dataset.message ?? '', el.getBoundingClientRect().top] as const).filter(([, top]) => top > 0 && top < innerHeight));
          const shared = [...now].filter(([id]) => last.has(id)).map(([id, top]) => top - (last.get(id) ?? 0));
          if (shared.length > 0) jumps.push(Math.max(...shared));
          else if (last.size > 0 && now.size > 0) jumps.push(9999);
          last = now;
          requestAnimationFrame(tick);
        };
        tick();
        Object.assign(window, { jumps, outer });
      });
      for (let i = 0; i < 200; i++) {
        await page.mouse.wheel(0, -240);
        await page.waitForTimeout(12);
      }
      await page.waitForTimeout(200);
      jump = await page.evaluate(() => Math.max(...(window as unknown as { jumps: number[] }).jumps));
      const first = await page.locator('[data-message]').first().getAttribute('data-message');
      must(Number(first?.slice(1)) < 99_400, `it only got to ${first}`);
      must(jump < 1000, `it jumped ${jump} pixels in one frame`);
      return `to ${first}, ${Math.round(jump)} pixels at most in one frame`;
    },
  },
  {
    name: 'long thread: messages that arrive in the middle of a scroll do not undo it', at: '/screen/channel', on: desktop,
    async run(page) {
      await rest(page);
      // Scrolls many times between two frames, in both directions. Whatever is
      // in sight may move by what was scrolled, and by nothing else.
      const [up, down] = await page.evaluate(async () => {
        const outer = document.querySelector<HTMLElement>('.nb-scroll');
        if (!outer) throw new Error('nothing scrolls');
        const place = (id: string | undefined) => document.querySelector(`[data-message="${id}"]`)?.getBoundingClientRect().top;
        const inSight = () => [...document.querySelectorAll<HTMLElement>('[data-message]')].find((el) => el.getBoundingClientRect().top > 300)?.dataset.message;
        const task = () => new Promise<void>((done) => { const { port1, port2 } = new MessageChannel(); port1.onmessage = () => { port1.close(); done(); }; port2.postMessage(0); });
        const go = async (by: number) => {
          let [worst, id] = [0, inSight()];
          let was = place(id);
          for (const until = performance.now() + 2500; performance.now() < until;) {
            await task();
            const now = place(id);
            if (now !== undefined && was !== undefined) worst = Math.max(worst, Math.abs(now - was));
            if (now === undefined || now < 200 || now > 600) id = inSight();
            outer.scrollTop += by;
            was = place(id);
          }
          return worst;
        };
        return [await go(-6), await go(6)] as const;
      });
      const first = await page.locator('[data-message]').first().getAttribute('data-message');
      must(up < 2 && down < 2, `it moved by itself, ${Math.round(up)} pixels on the way up and ${Math.round(down)} on the way down`);
      return `at ${first}`;
    },
  },
  {
    name: 'long thread: whoever scrolls to its end in the moment more arrives stays there', at: '/screen/channel', on: desktop,
    async run(page) {
      const { does, place } = channel(page);
      await does('goTo', 41_000);
      await page.locator('[data-message=m41000]').waitFor();
      await place('m41000');
      const moved = await page.evaluate(async () => {
        const outer = document.querySelector<HTMLElement>('.nb-scroll');
        if (!outer) throw new Error('nothing scrolls');
        const frame = () => new Promise((done) => { requestAnimationFrame(() => setTimeout(done)); });
        const end = outer.scrollHeight - outer.clientHeight;
        // Not so close that it asks for more by itself.
        outer.scrollTop = end - 900;
        await frame();
        await frame();
        outer.scrollTop = end;
        const all = () => [...document.querySelectorAll<HTMLElement>('[data-message]')];
        const last = all().at(-1)?.dataset.message;
        const place = () => all().find((one) => one.dataset.message === last)?.getBoundingClientRect().top ?? NaN;
        const was = place();
        (window as unknown as { channel: { newer: () => void } }).channel.newer();
        await frame();
        await frame();
        if (last === all().at(-1)?.dataset.message) throw new Error('nothing arrived');
        return Math.round(place() - was);
      });
      must(Math.abs(moved) < 2, `it went back ${moved} pixels`);
    },
  },
  {
    name: 'long thread: a new message does not move somebody who reads further up', at: '/screen/channel', on: desktop,
    async run(page) {
      const { does, inSight, place } = channel(page);
      const id = await inSight();
      const before = await place(id);
      await does('add');
      await page.waitForTimeout(100);
      same(Math.round((await place(id))?.y ?? 0), Math.round(before?.y ?? -1), 'its place');
      await page.getByRole('button', { name: /new messages? below|Go to the newest/ }).click();
      await page.locator('[data-message=m100000]').waitFor();
      await page.waitForTimeout(500);
      await does('add');
      await page.waitForTimeout(150);
      const gap = await page.locator('.nb-scroll').evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
      must(gap < 2, `at the end, it is ${gap} pixels from it`);
      await page.locator('[data-message=m100001]').waitFor();
    },
  },
  {
    name: 'long thread: goes to a message that is not loaded, and marks it', at: '/screen/channel', on: desktop,
    async run(page) {
      const { does, place } = channel(page);
      await does('goTo', 41_000);
      await page.locator('[data-message=m41000][data-marked]').waitFor();
      const spot = await place('m41000');
      must(spot !== null && spot.y > 200 && spot.y < 650, `it is at ${spot?.y}`);
    },
  },
  {
    name: 'long thread: says how far somebody read, only forward', at: '/screen/channel', on: desktop,
    async run(page) {
      const read = () => page.evaluate(() => (window as unknown as { channel: { read: string[] } }).channel.read.map((one) => Number(one.slice(1))));
      const said = (times: number) => page.waitForFunction((many) => (window as unknown as { channel: { read: string[] } }).channel.read.length >= many, times);
      await said(1);
      const [start = 0] = await read();
      must(start >= 99_940, `it began with ${start}`);
      await page.mouse.move(700, 400);
      await page.mouse.wheel(0, -900);
      await page.waitForTimeout(700);
      await page.mouse.wheel(0, 2400);
      await said(2);
      const all = await read();
      must(all.every((one, i) => i === 0 || one > (all[i - 1] ?? 0)), `it said ${all.join(', ')}`);
      // How many fit depends on the fonts of the machine, so it is compared
      // with what is really in view.
      const inView = () => page.evaluate(() => {
        const end = document.querySelector('.nb-thread')?.closest('.nb-scroll')?.getBoundingClientRect().bottom ?? 0;
        return Number([...document.querySelectorAll<HTMLElement>('[data-message]')].findLast((one) => one.getBoundingClientRect().bottom <= end + 4)?.dataset.message?.slice(1));
      });
      same(all.at(-1), await inView(), 'the last one it said, and the last one in view');
    },
  },
  {
    name: 'signs: any emoji, by name or by typing it', at: '/screen/channel', on: desktop,
    async run(page) {
      const said = page.locator('[data-message]').filter({ hasText: '(99943)' });
      const more = said.getByRole('button', { name: 'React with something else' });
      // While the list finds its place, a message can leave the mouse that was on it.
      const react = async () => {
        for (let i = 0; i < 10; i++) {
          await said.hover();
          if (await more.click({ timeout: 1000 }).then(() => true, () => false)) return;
        }
        must(false, 'its buttons never stayed');
      };
      await react();
      await page.getByRole('textbox', { name: 'Find an emoji' }).fill('rocket');
      await page.keyboard.press('Enter');
      await page.getByText('🚀 on m99943').waitFor();
      await react();
      await page.getByRole('textbox', { name: 'Find an emoji' }).fill('🧑‍🚒');
      await page.keyboard.press('Enter');
      await page.getByText('🧑‍🚒 on m99943').waitFor();
    },
  },
  {
    name: 'compose: says that somebody writes, not too often, and Up edits', at: '/screen/channel', on: desktop,
    async run(page) {
      const box = page.getByRole('textbox', { name: 'Message #harbor' });
      await box.click();
      await page.keyboard.press('ArrowUp');
      await page.getByText('Up in an empty bar').waitFor();
      const start = Date.now();
      await page.keyboard.type('a longer message', { delay: 20 });
      const said = await page.evaluate(() => (window as unknown as { channel: { typed: number } }).channel.typed);
      // At most every three seconds, and typing can take longer than that here.
      const most = 1 + Math.floor((Date.now() - start) / 3000);
      must(said >= 1 && said <= most, `it said so ${said} times, and ${most} at most were due`);
    },
  },
  {
    name: 'command bar: finds things and actions from the keyboard', at: '/screen/tree', on: desktop,
    async run(page) {
      await page.keyboard.press(process.platform === 'darwin' ? 'Meta+K' : 'Control+K');
      await page.getByRole('combobox', { name: 'Search, or do something' }).waitFor();
      await page.keyboard.type('copy link');
      await page.getByRole('option', { name: 'Copy link', exact: true }).waitFor();
      await page.keyboard.press('Enter');
      await page.getByText('Link copied').waitFor();
    },
  },
  {
    name: 'command bar: what is found inside comes below the names, and all of it has a key', at: '/screen/tree', on: desktop,
    async run(page) {
      await page.locator('.nb-side').getByRole('button', { name: /^Search/ }).click();
      const field = page.getByRole('combobox', { name: 'Search, or do something' });
      await field.fill('harbor');
      const said = page.getByRole('option', { name: /Who has the key\?/ });
      await said.waitFor();
      same(await said.locator('mark').innerText(), 'harbor', 'marked');
      // The last line is one up from the first.
      await page.keyboard.press('ArrowUp');
      same(await page.locator('[role=option][aria-selected=true]').innerText(), 'Only in api', 'last line');
      await page.keyboard.press('ArrowDown');
      same(await page.locator('[role=option][aria-selected=true]').innerText().then((text) => text.split('\n')[0]), 'harbor at dusk.png', 'first line');
      await field.fill('fog');
      await page.getByText('Not everything has been read yet').waitFor();
    },
  },
  {
    name: 'found: the arrow keys go from the field through the list and back', at: '/sheet/ask', on: desktop,
    async run(page) {
      const list = page.getByRole('list', { name: 'Results' });
      await list.scrollIntoViewIfNeeded();
      await list.getByRole('link').first().focus();
      await page.keyboard.press('ArrowDown');
      same(await page.evaluate(() => document.activeElement?.querySelector('b')?.textContent), 'Mika Holm', 'second');
      await page.keyboard.press('ArrowUp');
      same(await page.evaluate(() => document.activeElement?.querySelector('b')?.textContent), 'harbor plan.pdf', 'first');
      // What is out of view has text, and draws none.
      same(await list.locator('mark').allTextContents(), ['harbor', 'harbor', 'harbor', 'harbor', 'harbor'], 'marked');
      await list.getByRole('link').first().click({ button: 'right' });
      same(await menu(page), ['Open'], 'menu');
    },
  },
  {
    name: 'panel: opens beside the page, and as a flyout on a phone', at: '/screen/note', on: phone,
    async run(page) {
      await page.getByRole('button', { name: 'Comments, 1' }).tap();
      await page.getByRole('dialog', { name: 'Comments' }).getByText('Is that people or boats?').waitFor();
    },
  },
  {
    name: 'panel: its foot stays in sight while the rest scrolls, beside the page and as a flyout', at: '/screen/chat', on: { viewport: { width: 1440, height: 460 }, reducedMotion: 'reduce' },
    async run(page) {
      for (const [width, box] of [[1440, '.nb-panel'], [1000, '[role=dialog]'], [390, '[role=dialog]']] as const) {
        await page.setViewportSize({ width, height: 460 });
        if (!(await page.locator(`${box} .nb-footed`).count())) await page.getByRole('button', { name: 'About', exact: true }).click();
        const scroller = page.locator(`${box} .nb-footed > [data-scroll]`);
        await scroller.waitFor();
        same(await scroller.locator('.nb-feed p').nth(2).locator('span').nth(1).innerText(), 'Sam, through Claude on my laptop, moved boat 28', 'who did it');
        await page.waitForTimeout(400);
        must(await scroller.evaluate((el) => el.scrollHeight > el.clientHeight + 40), `${width}: there is nothing to scroll`);
        for (const top of [0, 9999]) {
          await scroller.evaluate((el, to) => { el.scrollTop = to; }, top);
          const at = await page.locator(`${box} .nb-footed-foot`).boundingBox();
          must(at !== null && at.height > 30 && at.y > 200 && at.y + at.height <= 461, `${width}, scrolled to ${top}: the foot is at ${JSON.stringify(at)}`);
        }
        await page.keyboard.press('Escape');
      }
    },
  },
  {
    name: 'comments: say which AI wrote one on somebody\'s account', at: '/sheet/talk', on: desktop,
    async run(page) {
      const said = part(page, 'Comments: one chosen').locator('.nb-remark', { hasText: 'The harbor office says' });
      same(await said.locator('b').innerText(), 'Sam', 'whose account');
      same(await said.locator('i').innerText(), 'Claude on my laptop', 'who wrote it');
    },
  },
  {
    name: 'history: the slider moves with the keyboard', at: '/sheet/looks', on: desktop,
    async run(page) {
      const shown = part(page, 'History: now');
      await shown.getByRole('slider', { name: 'Version' }).focus();
      await page.keyboard.press('ArrowLeft');
      await shown.getByText('made it warmer').waitFor();
      await shown.getByRole('button', { name: 'Back to now' }).click();
      await shown.getByText('replaced the picture').waitFor();
    },
  },
  {
    name: 'nothing moves with reduced motion', at: '/screen/tree', on: { ...desktop, reducedMotion: 'reduce' },
    async run(page) {
      await page.locator(row('contracts')).click({ button: 'right' });
      same(await page.evaluate(() => document.getAnimations().length), 0, 'animations');
    },
  },
  {
    name: 'follows the system theme while open', at: '/screen/tree', on: { ...desktop, colorScheme: 'light' },
    async run(page) {
      const ground = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
      const light = await ground();
      await page.emulateMedia({ colorScheme: 'dark' });
      must((await ground()) !== light, 'the background stayed the same');
    },
  },
  {
    name: 'addresses: typing, offers, pasting and taking back', at: '/sheet/ask', on: desktop,
    async run(page) {
      const box = page.locator('article[id="Addresses"]');
      const field = box.getByRole('combobox', { name: 'Guests' });
      const pieces = () => box.locator('.nb-address > span:first-child').allInnerTexts();
      same(await box.locator('.nb-address[data-wrong]').count(), 1, 'marked as wrong');
      await field.click();
      await page.keyboard.press('Backspace');
      same(await pieces(), ['Noor Aziz'], 'after Backspace');
      await page.keyboard.type('mi');
      await box.getByRole('option', { name: 'Milo Brandt' }).waitFor();
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('Enter');
      await page.keyboard.type('lee@tidewater.example,');
      await page.keyboard.type('noor@example.org ');
      same(await pieces(), ['Noor Aziz', 'Milo Brandt', 'lee@tidewater.example'], 'nobody twice');
      await field.evaluate((el) => {
        const clipboardData = new DataTransfer();
        clipboardData.setData('text', '"Holm, Mika" <mika@holm.example>, kim@example.org; Pat <pat@example.org>');
        el.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }));
      });
      same((await pieces()).slice(3), ['Holm, Mika', 'kim@example.org', 'Pat'], 'pasted');
      await page.keyboard.type('mik');
      same(await box.getByRole('option').count(), 0, 'offers for somebody who is there');
    },
  },
  {
    name: 'letter: sends with the keyboard, says why it cannot, and loses nothing', at: '/screen/writing', on: desktop,
    async run(page) {
      const letter = page.locator('.nb-write');
      const text = letter.getByRole('textbox', { name: 'Message' });
      await text.evaluate((el: HTMLTextAreaElement) => { el.focus(); el.setSelectionRange(el.value.length, el.value.length); });
      await page.keyboard.type(' P.S. Bring a coat.');
      await letter.getByRole('button', { name: 'Whole page' }).click();
      must((await text.inputValue()).endsWith('Bring a coat.'), 'the text is gone after a change of size');
      same((await letter.boundingBox())?.width, page.viewportSize()?.width, 'width as a page');
      await letter.getByRole('button', { name: 'Smaller' }).click();
      await text.press('ControlOrMeta+Enter');
      await page.getByText('Goes to 1').waitFor();
      await letter.getByRole('button', { name: 'Leave out Noor Aziz' }).click();
      must(await letter.getByRole('button', { name: 'Send', exact: true }).isDisabled(), 'it can be sent to nobody');
      await page.keyboard.press('Escape');
      same(await letter.count(), 0, 'letters after Escape');
    },
  },
  {
    name: 'letter: is the whole page on a phone', at: '/screen/writing', on: phone,
    async run(page) {
      // It comes in from below.
      await page.locator('.nb-write').evaluate((el) => Promise.all(el.getAnimations().map((one) => one.finished)).then(() => undefined));
      const box = await boxOf(page, '.nb-write');
      const size = page.viewportSize();
      same([box.x, box.y, box.width, box.height], [0, 0, size?.width, size?.height], 'the letter');
      same(await page.locator('.nb-write').getByRole('button', { name: 'Whole page' }).count(), 0, 'buttons for its size');
      const send = await boxOf(page, '.nb-write footer .nb-act[data-main]');
      must(send.y + send.height <= (size?.height ?? 0), 'Send is out of sight');
    },
  },
  {
    name: 'split: a list beside a whole screen, or one of the two', at: '/screen/chat', on: desktop,
    async run(page) {
      const list = page.getByRole('region', { name: 'Channels' });
      const back = page.getByRole('link', { name: 'Back to Chat' });
      const sees = async () => ({ list: await list.isVisible(), page: await page.getByRole('textbox', { name: 'Message #harbor' }).isVisible(), back: await back.isVisible() });
      same(await sees(), { list: true, page: true, back: false }, 'a wide window');
      same(await page.locator('h1:visible').allInnerTexts(), ['harbor'], 'the name of the page');
      await page.setViewportSize({ width: 900, height: 800 });
      same(await sees(), { list: false, page: true, back: true }, 'a narrow window');
      await page.setViewportSize({ width: 390, height: 800 });
      same(await sees(), { list: false, page: true, back: true }, 'a phone');
      await page.evaluate(() => { location.hash = '/screen/chats'; });
      await list.waitFor();
      same(await sees(), { list: true, page: false, back: false }, 'nothing chosen on a phone');
      same(await page.locator('h1:visible').allInnerTexts(), ['Chat'], 'the name of the list');
    },
  },
  ...['tree', 'letter', 'writing', 'chat', 'chats', 'board', 'note', 'code', 'settings'].map((id): Check => ({
    name: `${id}: fits a small phone`, at: `/screen/${id}`, on: { ...phone, viewport: { width: 320, height: 568 } },
    async run(page) {
      same(await page.evaluate(() => document.documentElement.scrollWidth), 320, 'width');
    },
  })),
  {
    // The frame times are printed and decide nothing: they depend on the
    // machine. How much is drawn does not.
    name: 'browse: 50,000 pictures, scrolling', at: '/screen/pictures', on: { ...desktop, deviceScaleFactor: 2 }, alone: true,
    async run(page) {
      await page.mouse.move(700, 500);
      const { typical, slow, frames } = await scrollFrames(page);
      const far = await page.locator('.nb-scroll').evaluate((el) => el.scrollTop);
      must(far > 5000, `it only scrolled ${far} pixels`);
      const drawn = await page.locator('[role=option]').count();
      must(drawn > 0 && drawn < 140, `${drawn} are drawn`);
      await page.getByRole('listbox').focus();
      await page.keyboard.press('End');
      await page.getByRole('option', { name: 'IMG_50000.jpg' }).waitFor();
      return `${drawn} drawn, ${frames} frames, ${typical} ms typical, ${slow} ms slowest 1%`;
    },
  },
];
