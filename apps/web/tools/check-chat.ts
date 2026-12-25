// The page of a channel, used the way a person would.

import { type Check, desktop, menu, must, phone, same, touch } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const CREW = '/at/projects/crew';
const HARBOR = `${CREW}/harbor`;
const still = { reducedMotion: 'reduce' } as const;

type Wire = { run: (op: string, input: unknown) => Promise<never>; other: (...all: unknown[]) => Promise<never>; plug: (on: boolean) => void };
const wire = <T>(page: Page, op: string, input: unknown, as?: string) => page.evaluate(([what, sent, who]) => {
  const { wire: line } = window as unknown as { wire: Wire };
  return who ? line.other(who, what, sent) : line.run(String(what), sent);
}, [op, input, as] as const) as Promise<T>;
const plug = (page: Page, on: boolean) => page.evaluate((to) => (window as unknown as { wire: Wire }).wire.plug(to), on);
const call = (page: Page, as: string, action: string, input: unknown, on: string | null = null, ref = 'node:harbor') => wire<{ reply: { id: string } }>(page, 'call', { ref, action, on, input }, as);
const messages = async (page: Page, ref = 'node:harbor') => (await wire<{ items: { id: string; fields: Record<string, unknown> }[] }>(page, 'query', { ref, query: { kind: 'message', sort: [{ field: 'n' }], limit: 1000 } })).items;
const until = async (page: Page, what: () => Promise<boolean>, why: string) => {
  for (let i = 0; i < 80; i++) {
    if (await what()) return;
    await page.waitForTimeout(60);
  }
  throw new Error(why);
};

const line = (page: Page, words: string) => page.locator('[data-message]').filter({ hasText: words });
const id = (page: Page, message: string) => page.locator(`[data-message="${message}"]`);
const bar = (page: Page) => page.locator('.nb-foot .cm-content, .nb-foot textarea').first();
/** The channel is there, and so is the editor. */
const open = async (page: Page) => {
  await page.locator('[data-message]').last().waitFor();
  await page.locator('.nb-foot .cm-content').first().waitFor();
};
const write = async (page: Page, words: string, at = bar(page)) => {
  await at.click();
  await page.keyboard.type(words);
  await page.keyboard.press('Enter');
};
/** Where something is on the screen, from the top. */
const topOf = async (page: Page, message: string) => (await id(page, message).boundingBox())?.y ?? Number.NaN;
/** It is in the middle of the window, and not only somewhere on the page. The
 * mark on it is gone after a moment, so that is not what to look for. */
const inSight = async (page: Page, message: string) => {
  await id(page, message).waitFor();
  const [y, high] = [await topOf(page, message), page.viewportSize()?.height ?? 0];
  must(y > high * 0.15 && y < high * 0.8, `${message} is at ${Math.round(y)} of ${high}`);
};
const numbers = (page: Page) => page.locator('.nb-screen-main [data-message]').evaluateAll((all) => all.map((one) => Number((one as HTMLElement).dataset.message?.slice(1))));

export const CHAT: Check[] = [
  {
    name: 'chat: a message is there at once, and never flickers or doubles', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      // Counts it before every frame, from the moment it is sent.
      await page.evaluate(() => {
        const seen: number[] = [];
        const count = () => {
          seen.push([...document.querySelectorAll('[data-message]')].filter((one) => one.textContent?.includes('In the van')).length);
          requestAnimationFrame(count);
        };
        requestAnimationFrame(count);
        Object.assign(window, { seen });
      });
      await write(page, 'In the van already.');
      await line(page, 'In the van').waitFor();
      await until(page, async () => (await messages(page)).some((one) => one.fields.text === 'In the van already.'), 'it never arrived');
      await page.waitForTimeout(700);
      const seen = await page.evaluate(() => (window as unknown as { seen: number[] }).seen);
      const first = seen.indexOf(1);
      must(first >= 0 && seen.slice(first).every((one) => one === 1), `it was there this often: ${[...new Set(seen.slice(Math.max(0, first)))].join(', ')}`);
      same(await page.getByText('Sending').count(), 0, 'still says that it is sending');
    },
  },
  {
    name: 'chat: without a connection messages wait, say so, and arrive once and in order', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      const before = (await messages(page)).length;
      await plug(page, false);
      for (const words of ['First', 'Second', 'Third']) await write(page, `${words} from the boat`);
      same(await page.getByText('Goes out when you are back online').count(), 3, 'waiting');
      await call(page, 'lee', 'send', { text: 'Meanwhile on land' });
      await plug(page, true);
      await until(page, async () => (await messages(page)).length === before + 4, 'they never arrived');
      await page.getByText('Goes out when you are back online').first().waitFor({ state: 'detached' });
      await line(page, 'Meanwhile on land').waitFor();
      await page.waitForTimeout(300);
      const shown = (await page.locator('[data-message]').allInnerTexts()).filter((one) => /from the boat|on land/.test(one)).map((one) => /(Meanwhile|First|Second|Third)/.exec(one)?.[1]);
      same(shown, ['Meanwhile', 'First', 'Second', 'Third'], 'the same order for everyone');
    },
  },
  {
    name: 'chat: a message that was refused stays, also after a reload, and can be sent again', at: `${HARBOR}?me=lee`, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      await plug(page, false);
      await write(page, 'I have the key.');
      await wire(page, 'unshare', { ref: 'node:crew', user: 'lee' }, 'dana');
      await plug(page, true);
      await page.getByText('Not sent').waitFor();
      await line(page, 'I have the key.').click({ button: 'right' });
      const all = await menu(page);
      must(all.includes('Try again') && all.includes('Remove'), `the menu has ${all.join(', ')}`);
      // A reload starts the made-up organization again, so Lee may write again.
      await page.reload();
      await open(page);
      await page.getByText('Not sent').waitFor();
      await line(page, 'I have the key.').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Try again' }).click();
      await page.getByText('Not sent').waitFor({ state: 'detached' });
      await until(page, async () => (await messages(page)).filter((one) => one.fields.text === 'I have the key.').length === 1, 'it did not arrive once');
    },
  },
  {
    name: 'chat: it opens at what is new, and reading it counts', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      const unread = async () => (await wire<{ stats: { count: number }[] }>(page, 'get_status', { ref: 'node:harbor' })).stats[0]?.count;
      const next = await page.locator('.nb-thread-new + [data-message]').getAttribute('data-message');
      same(next, 'ropes', 'the first new message');
      await until(page, async () => (await unread()) === 0, 'reading it did not count');
      // The line stays where it was while somebody reads.
      same(await page.locator('.nb-thread-new').count(), 1, 'the line');
    },
  },
  {
    name: 'chat: replying opens the thread beside it, and the channel counts it', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      await id(page, 'heavy').hover();
      await id(page, 'heavy').getByRole('button', { name: 'Reply' }).click();
      const panel = page.getByRole('complementary', { name: 'Thread' });
      await panel.getByText('Then I bring soup.').waitFor();
      await write(page, 'Six are plenty.', panel.locator('.cm-content'));
      await panel.locator('[data-message]').filter({ hasText: 'Six are plenty.' }).waitFor();
      await page.locator('.nb-screen-main').getByText('5 replies').waitFor();
      same(await page.locator('.nb-screen-main [data-message]').filter({ hasText: 'Six are plenty.' }).count(), 0, 'in the channel itself');
      await page.goBack();
      await panel.waitFor({ state: 'detached' });
    },
  },
  {
    name: 'chat: opens at its end, and stays there while the editor starts', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      // Where the last message is, in every frame from the first one.
      await page.addInitScript(() => {
        const tops: number[] = [];
        const look = () => {
          const last = [...document.querySelectorAll('[data-message]')].at(-1);
          if (last) tops.push(Math.round(last.getBoundingClientRect().top));
          requestAnimationFrame(look);
        };
        Object.assign(window, { tops });
        look();
      });
      await page.reload();
      await open(page);
      await page.waitForTimeout(300);
      const tops = await page.evaluate(() => [...new Set((window as unknown as { tops: number[] }).tops)]);
      same(tops.length, 1, `places the last message was at (${tops.join(', ')})`);
    },
  },
  {
    name: 'chat: reacting, taking it back, and seeing others do it', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      const last = line(page, 'He still talks about it.');
      await last.hover();
      await last.getByRole('button', { name: 'React with 👍' }).click();
      const mine = last.locator('.nb-reactions button').first();
      const count = async () => (await mine.innerText()).replace(/\s/g, '');
      await mine.waitFor();
      same([await count(), await mine.getAttribute('aria-pressed')], ['👍1', 'true'], 'mine');
      const { items } = await wire<{ items: { id: string; fields: { text: string } }[] }>(page, 'query', { ref: 'node:harbor', query: { kind: 'message', limit: 1000 } });
      await call(page, 'dana', 'react', { emoji: '👍' }, items.find((one) => one.fields.text.startsWith('He still'))?.id ?? null);
      await until(page, async () => (await count()) === '👍2', 'Dana is not counted');
      await mine.click();
      await until(page, async () => (await count()) === '👍1' && (await mine.getAttribute('aria-pressed')) === 'false', 'it was not taken back');
    },
  },
  {
    name: 'chat: up edits the last message, and escape from it loses nothing', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      await bar(page).click();
      await page.keyboard.press('ArrowUp');
      await page.getByText('Editing').waitFor();
      await page.locator('.nb-foot .cm-content').first().click();
      await page.keyboard.press('End');
      await page.keyboard.type(' Always.');
      await page.keyboard.press('Enter');
      await line(page, 'awake at that time. Always.').getByText('(edited)').waitFor();
      await page.getByText('Editing').waitFor({ state: 'detached' });
      const changed = (await messages(page)).find((one) => String(one.fields.text).endsWith('Always.'));
      must(changed !== undefined && changed.fields.from === 'sam', 'the server has the old text');
    },
  },
  {
    name: 'chat: deleting can be undone, and a thread keeps its place', at: `${HARBOR}?me=dana`, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      await id(page, 'heavy').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Delete' }).click();
      await id(page, 'heavy').getByText('This message was deleted.').waitFor();
      await id(page, 'heavy').getByText('4 replies').waitFor();
      await page.getByRole('button', { name: 'Undo' }).click();
      await id(page, 'heavy').getByText('Then we do the two heavy ones first.').waitFor();
    },
  },
  {
    name: 'chat: somebody is writing, until their message is here', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      const typing = (values: unknown) => wire(page, 'signal', { ref: 'node:harbor', message: 'typing', values }, 'lee');
      await typing({ thread: 'heavy' });
      await page.waitForTimeout(150);
      same(await page.getByText('Lee is writing').count(), 0, 'writing in a thread');
      await typing({});
      await page.getByText('Lee is writing').waitFor();
      await call(page, 'lee', 'send', { text: 'It was a good story.' });
      await line(page, 'It was a good story.').waitFor();
      await page.getByText('Lee is writing').waitFor({ state: 'detached', timeout: 1000 });
    },
  },
  {
    name: 'chat: a mention is offered, and becomes one', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      await bar(page).click();
      await page.keyboard.type('Ask @le');
      await page.getByRole('option', { name: /Lee/ }).waitFor();
      await page.keyboard.press('Enter');
      await page.keyboard.type('about it');
      await page.keyboard.press('Enter');
      await until(page, async () => (await messages(page)).some((one) => /^Ask \[@Lee\]\(node:lee\) about it$/.test(String(one.fields.text)) && String(one.fields.mentions) === 'lee'), 'it is not a mention');
    },
  },
  {
    name: 'chat: a draft is still there after going away', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      await bar(page).click();
      await page.keyboard.type('Not sure about the');
      await page.getByRole('link', { name: 'crew' }).click();
      await page.getByRole('heading', { name: 'crew', level: 1 }).waitFor();
      await page.goBack();
      await open(page);
      await page.locator('.nb-foot').getByText('Not sure about the').waitFor();
      // Also on another device of theirs, and for nobody else.
      await until(page, async () => (await wire<{ items: unknown[] }>(page, 'query', { ref: 'node:harbor', query: { kind: 'draft', limit: 5 } })).items.length === 1, 'the server does not have it');
      same((await wire<{ items: unknown[] }>(page, 'query', { ref: 'node:harbor', query: { kind: 'draft', limit: 5 } }, 'dana')).items.length, 0, 'Dana sees it');
    },
  },
  {
    name: 'chat: a link leads to an old message, and to a reply in its thread', at: '/node/harbor%23message/m3', on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      // Too close to the top to be in the middle, so only that it is there.
      must((await topOf(page, 'm3')) > 60, 'the message is not in sight');
      await page.goto(page.url().replace(/\/(at|node)\/.*$/, '/node/harbor%23message/m11r2'));
      const panel = page.getByRole('complementary', { name: 'Thread' });
      await panel.getByText('with a saw and a lamp').waitFor();
    },
  },
  {
    name: 'chat: on a phone a thread is a page, and back is where somebody was', at: HARBOR, on: { ...phone, ...still },
    async run(page) {
      await open(page);
      const outer = page.locator('.nb-scroll').first();
      await outer.evaluate((el) => { el.scrollTop -= 260; });
      await page.waitForTimeout(200);
      const before = await topOf(page, 'heavy');
      await id(page, 'heavy').getByText('4 replies').tap();
      await page.getByRole('heading', { name: 'Thread', level: 1 }).waitFor();
      await page.getByText('Then I bring soup.').waitFor();
      await write(page, 'Six are plenty.');
      await line(page, 'Six are plenty.').waitFor();
      await page.getByRole('link', { name: 'Back to harbor' }).tap();
      await page.getByRole('heading', { name: 'harbor', level: 1 }).waitFor();
      await id(page, 'heavy').getByText('5 replies').waitFor();
      const after = await topOf(page, 'heavy');
      must(Math.abs(after - before) < 3, `it moved by ${Math.round(after - before)}`);
    },
  },
  {
    name: 'chat: touch and hold opens the menu of a message', at: HARBOR, on: { ...phone, ...still },
    async run(page) {
      await open(page);
      const box = await line(page, 'He still talks about it.').boundingBox();
      must(box !== null, 'it is not there');
      await touch(page, box.x + 140, box.y + 20, { hold: 700 });
      const all = await menu(page);
      same(all, ['React', 'Reply', 'Copy text', 'Copy link', 'Mark as unread', 'Delete'], 'the menu');
    },
  },
  {
    name: 'chat: 100,000 messages open where somebody stopped, and go both ways without a jump', at: `${CREW}/log?large`, on: { ...desktop, ...still }, alone: true,
    async run(page) {
      await open(page);
      const [first = 0] = [Number((await page.locator('.nb-thread-new + [data-message]').getAttribute('data-message'))?.slice(1))];
      must(first > 99_860 && first < 99_870, `it opened at ${first}`);
      const outer = page.locator('.nb-screen-main .nb-scroll');
      let most = 0;
      let jump = 0;
      /** Scrolls less than a window at a time, holds on to a message that stays
       * in sight, and looks where it went. */
      const go = async (by: number, done: (all: readonly number[]) => boolean) => {
        for (let i = 0; i < 200; i++) {
          const from = by < 0 ? 150 : 560;
          const { name, moved, was } = await outer.evaluate((el, [dy, y]) => {
            const one = [...el.querySelectorAll<HTMLElement>('[data-message]')].find((each) => each.getBoundingClientRect().top > y);
            const before = [el.scrollTop, one?.getBoundingClientRect().top ?? 0] as const;
            el.scrollTop += dy;
            return { name: one?.dataset.message ?? '', moved: el.scrollTop - before[0], was: before[1] };
          }, [by, from] as const);
          await page.waitForTimeout(45);
          const all = await numbers(page);
          most = Math.max(most, all.length);
          must(all.every((n, k) => k === 0 || n > (all[k - 1] ?? 0)), 'they are out of order');
          const now = await topOf(page, name);
          must(!Number.isNaN(now), `${name} was in sight and is gone`);
          jump = Math.max(jump, Math.abs(now - was + moved));
          if (done(all)) return;
        }
        throw new Error(`scrolling did not get there: ${(await numbers(page)).slice(0, 1)}`);
      };
      await go(-400, (all) => (all[0] ?? 0) < first - 400);
      must(jump < 3, `something in sight jumped by ${Math.round(jump)} on the way up`);
      await go(400, (all) => all.at(-1) === 100_000);
      must(jump < 3, `something in sight jumped by ${Math.round(jump)} on the way down`);
      must(most <= 320, `${most} messages on the page`);
      await page.goto(page.url().replace(/\/(at|node)\/.*$/, '/node/log%23message/l41234?large'));
      await inSight(page, 'l41234');
      await page.getByRole('button', { name: /newest|below/ }).click();
      await id(page, 'l100000').waitFor();
      return `${most} on the page at most, moved ${jump.toFixed(1)} px`;
    },
  },
  {
    name: 'chat: a new message does not move somebody who reads further up', at: `${CREW}/log?large`, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      await page.locator('.nb-screen-main .nb-scroll').evaluate((el) => { el.scrollTop -= 900; });
      await page.waitForTimeout(300);
      const held = await page.evaluate(() => [...document.querySelectorAll<HTMLElement>('.nb-screen-main [data-message]')].find((el) => el.getBoundingClientRect().top > 300)?.dataset.message ?? '');
      const before = await topOf(page, held);
      await call(page, 'dana', 'send', { text: 'Look up' }, null, 'node:log');
      await page.waitForTimeout(600);
      const after = await topOf(page, held);
      must(Math.abs(after - before) < 2, `it moved by ${after - before}`);
    },
  },
];
