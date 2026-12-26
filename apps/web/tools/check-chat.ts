// The page of a channel, used the way a person would.

import { type Check, desktop, menu, must, phone, same, touch } from '@node-black/ui/testing';
import type { Page } from 'playwright';
import { LONG } from '@node-black/client/stand-in';

const CREW = '/at/projects/crew';
const HARBOR = `${CREW}/harbor`;
const APP = '/apps/chat';
const LONG_NAME = LONG.replace(/\.pdf$/, '');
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
/** In the list of the app. */
const row = (page: Page, name: string) => page.getByRole('treegrid', { name: 'Conversations' }).locator(`[role=row]:has(b:text-is("${name}"))`);
const names = (page: Page) => page.getByRole('treegrid', { name: 'Conversations' }).locator('[role=row] b').allInnerTexts();
const counted = async (page: Page, name: string) => (await row(page, name).locator('.nb-count').allInnerTexts()).join();
/** It is open, beside the list or instead of it. */
const open1 = (page: Page, name: string) => page.getByRole('heading', { name, level: 1, exact: true }).waitFor();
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
      // Where the last message is in every frame, from the first one. It is looked
      // up right before the frame is painted, after everything was put in its
      // place, because between two frames nobody sees anything.
      await page.addInitScript(() => {
        const tops: number[] = [];
        const look = () => {
          // Of all that watch for sizes, the one that was made last is told last.
          const end = new ResizeObserver(() => {
            end.disconnect();
            const last = [...document.querySelectorAll('[data-message]')].at(-1);
            if (last) tops.push(Math.round(last.getBoundingClientRect().top));
          });
          end.observe(document.documentElement);
          requestAnimationFrame(look);
        };
        Object.assign(window, { tops });
        requestAnimationFrame(look);
      });
      await page.reload();
      await open(page);
      await page.waitForTimeout(300);
      const tops = await page.evaluate(() => [...new Set((window as unknown as { tops: number[] }).tops)]);
      // Half a pixel can be rounded either way.
      must(tops.length > 0 && Math.max(...tops) - Math.min(...tops) <= 1, `the last message moved: ${tops.join(', ')}`);
    },
  },
  {
    name: 'chat: stays at its end while pictures and cards come in', at: `${CREW}/regatta`, on: { ...phone, ...still },
    async run(page) {
      await page.locator('.nb-shot img').last().waitFor();
      const left = () => page.locator('.nb-screen-main .nb-scroll').evaluate((el) => Math.round(el.scrollHeight - el.scrollTop - el.clientHeight));
      await until(page, async () => (await left()) < 2, 'it is not at its end');
    },
  },
  {
    name: 'chat: files go to the folder, and the message has them', at: `${CREW}/weather`, on: { ...desktop, ...still },
    async run(page) {
      await bar(page).waitFor();
      const data = await page.evaluateHandle(async () => {
        const canvas = Object.assign(document.createElement('canvas'), { width: 60, height: 40 });
        canvas.getContext('2d')?.fillRect(0, 0, 60, 40);
        const picture = await new Promise<Blob>((done) => canvas.toBlob((blob) => done(blob as Blob)));
        const all = new DataTransfer();
        all.items.add(new File([picture], 'clouds.png', { type: 'image/png' }));
        all.items.add(new File(['wind,3\n'], 'wind.csv', { type: 'text/csv' }));
        return all;
      });
      // Anywhere on the page, not only on the bar.
      await page.dispatchEvent('.nb-screen-main', 'dragenter', { dataTransfer: data });
      await page.dispatchEvent('.nb-screen-main', 'drop', { dataTransfer: data });
      await page.locator('.nb-compose-files').getByText('clouds.png').waitFor();
      await write(page, 'From the roof');
      const last = line(page, 'From the roof');
      await last.locator('.nb-shot img').waitFor();
      await last.getByRole('link', { name: /wind.csv/ }).waitFor();
      const { items } = await wire<{ items: { name: string; ref: string }[] }>(page, 'list', { ref: 'node:crew' });
      same(['clouds.png', 'wind.csv'].map((name) => items.some((one) => one.name === name)), [true, true], 'the folder has them');
      const sent = (await messages(page, 'node:weather')).at(-1)?.fields;
      same((sent?.files as string[]).map((ref) => items.find((one) => one.ref === ref)?.name), ['clouds.png', 'wind.csv'], 'the message has them');
      await last.getByRole('link', { name: 'clouds.png' }).click();
      await page.waitForURL(/clouds/);
    },
  },
  {
    name: 'chat: between two people files stay with them, also when they go out later', at: `${APP}/d-dana`, on: { ...desktop, ...still },
    async run(page) {
      await open1(page, 'Dana');
      await plug(page, false);
      await page.locator('.nb-compose input[type=file]').setInputFiles({ name: 'bill.pdf', mimeType: 'application/pdf', buffer: Buffer.from('%PDF-1.4') });
      await write(page, 'For the drill');
      const last = line(page, 'For the drill');
      await last.getByText('bill.pdf').waitFor();
      await last.getByText('Goes out when you are back online').waitFor();
      await plug(page, true);
      await until(page, async () => (await messages(page, 'node:d-dana')).at(-1)?.fields.text === 'For the drill', 'it did not go out');
      const sent = (await messages(page, 'node:d-dana')).at(-1)?.fields as { attached: unknown; blobs: string[]; files?: unknown };
      same([sent.attached, sent.blobs.length, sent.files], [[{ name: 'bill.pdf', bytes: 8 }], 1, undefined], 'what was sent');
      const saved = page.waitForEvent('download');
      await last.getByRole('button', { name: /bill.pdf/ }).click();
      same((await saved).suggestedFilename(), 'bill.pdf', 'the name on disk');
      // A picture opens large, and can be kept as well.
      const picture = await page.evaluate(() => { const canvas = Object.assign(document.createElement('canvas'), { width: 900, height: 600 }); canvas.getContext('2d')?.fillRect(0, 0, 900, 600); return canvas.toDataURL().split(',')[1] ?? ''; });
      await page.locator('.nb-compose input[type=file]').setInputFiles({ name: 'door.png', mimeType: 'image/png', buffer: Buffer.from(picture, 'base64') });
      await write(page, 'The door');
      await until(page, async () => (await messages(page, 'node:d-dana')).at(-1)?.fields.text === 'The door', 'the picture did not go out');
      await line(page, 'The door').getByRole('button', { name: 'door.png' }).click();
      const large = page.getByRole('dialog').getByRole('img', { name: 'door.png' });
      await until(page, async () => ((await large.boundingBox())?.width ?? 0) > 500, 'it is not large');
      const kept = page.waitForEvent('download');
      await page.getByRole('dialog').getByRole('button', { name: 'Download' }).click();
      same((await kept).suggestedFilename(), 'door.png', 'the name of the picture on disk');
    },
  },
  {
    name: 'chat: a link has a card that is alive, and only for those who can open it', at: `${CREW}/weather`, on: { ...desktop, ...still },
    async run(page) {
      await bar(page).waitFor();
      await call(page, 'dana', 'send', { text: `[budget](node:budget), [legal](node:legal) and ${new URL(page.url()).origin}/at/projects/crew/harbor` }, null, 'node:weather');
      const last = page.locator('[data-message]').last();
      const cards = last.getByRole('list', { name: 'Things in this message' }).getByRole('listitem');
      await cards.getByText('Two versions, pick one').waitFor();
      same((await cards.locator('b').allInnerTexts()), ['budget.md', 'harbor'], 'cards');
      await cards.getByText('Mentions you').waitFor();
      await call(page, 'sam', 'read', {});
      await until(page, async () => (await cards.getByText('Mentions you').count()) === 0, 'the card did not change');
    },
  },
  {
    name: 'chat: what is pinned is in About, and leads to its place', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      await id(page, 'm2').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Pin', exact: true }).click();
      await id(page, 'm2').getByText('Pinned by Sam').waitFor();
      await page.getByRole('button', { name: 'About' }).click();
      const about = page.getByRole('complementary', { name: 'About' });
      await page.locator('.nb-screen-main .nb-scroll').evaluate((el) => { el.scrollTop = el.scrollHeight; });
      await about.getByRole('button', { name: /I can ask my brother/ }).click();
      await inSight(page, 'm2');
      await id(page, 'm2').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Unpin' }).click();
      await about.getByText('Pinned', { exact: true }).waitFor({ state: 'detached' });
    },
  },
  {
    name: 'chat: what somebody wrote in another service stays theirs', at: `${CREW}/${encodeURIComponent(LONG_NAME)}?me=dana`, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      const head = async (words: string) => (await line(page, words).locator('.nb-said-head').innerText()).split('\n').slice(0, 2);
      same(await head('Who writes the minutes'), ['Kim Park', 'from Slack, brought in by Dana'], 'who wrote it');
      const sign = id(page, 'm0').locator('.nb-reactions button').first();
      same([(await sign.innerText()).replace(/\s/g, ''), await sign.getAttribute('title')], ['🙈12', 'Lena Ortiz, Tom Beck'], 'what people thought of it');
      await sign.click();
      await until(page, async () => (await sign.innerText()).includes('13'), 'Dana does not count beside them');
      // Dana brought it, and still cannot change a word of it.
      await id(page, 'm0').click({ button: 'right' });
      const all = await menu(page);
      must(!all.includes('Edit') && all.includes('Delete'), `the menu: ${all.join(', ')}`);
      await bar(page).click();
      await page.keyboard.press('ArrowUp');
      await page.waitForTimeout(200);
      same(await page.getByText('Editing', { exact: true }).count(), 0, 'words that can be changed');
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
      // Nobody presses into the bar for that. The cursor is behind the last word.
      await page.locator('.nb-foot .cm-content:focus').waitFor();
      await page.keyboard.type(' Always.');
      await page.keyboard.press('Enter');
      await line(page, 'awake at that time. Always.').getByText('(edited)').waitFor();
      await page.getByText('Editing').waitFor({ state: 'detached' });
      const changed = (await messages(page)).find((one) => String(one.fields.text).endsWith('Always.'));
      must(changed !== undefined && changed.fields.from === 'sam', 'the server has the old text');
      await page.locator('.nb-foot .cm-content:focus').waitFor();
      // The same from the menu.
      await line(page, 'awake at that time. Always.').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Edit' }).click();
      await page.getByText('Editing').waitFor();
      await page.locator('.nb-foot .cm-content:focus').waitFor();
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
      // The notice with Undo does not lie on Send.
      const [notice, writing] = [await page.locator('.nb-notices').boundingBox(), await page.locator('.nb-foot .nb-compose').boundingBox()];
      must(notice !== null && writing !== null && notice.y + notice.height <= writing.y, `the notice ends at ${notice && notice.y + notice.height}, and the bar begins at ${writing?.y}`);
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
    name: 'chat: phone suggestions stay above a multiline draft', at: HARBOR, on: phone,
    async run(page) {
      const body = page.locator('.nb-compose .cm-content');
      await body.tap();
      await page.setViewportSize({ width: 390, height: 490 });
      for (let i = 0; i < 9; i++) await page.keyboard.press('Shift+Enter');
      await page.keyboard.type('Ask @');
      const lee = page.getByRole('option', { name: /Lee/ });
      await lee.waitFor();
      const menu = await page.locator('.ed-offers').boundingBox();
      const draft = await page.locator('.nb-compose').boundingBox();
      must(!!menu && !!draft && menu.y >= 0 && menu.y + menu.height <= draft.y, 'suggestions overlap the message');
      await lee.tap();
      await page.waitForFunction(() => document.activeElement?.textContent?.includes('Ask @Lee'));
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
      // A file added right after the last word was taken out of it still counts.
      await bar(page).click();
      await page.keyboard.press('ControlOrMeta+a');
      await page.keyboard.press('Backspace');
      await page.locator('.nb-foot input[type=file]').setInputFiles([{ name: 'tide.csv', mimeType: 'text/csv', buffer: Buffer.from('high,low\n') }]);
      await page.locator('.nb-compose-files').getByText('tide.csv').waitFor();
    },
  },
  {
    name: 'chats: what is marked as unread stays so, also right after something new came in', at: `${APP}/harbor`, on: { ...desktop, ...still },
    async run(page) {
      await open1(page, 'harbor');
      await open(page);
      await page.waitForTimeout(1200);
      await call(page, 'dana', 'send', { text: 'The tide is in.' });
      await line(page, 'The tide is in.').waitFor();
      await id(page, 'heavy').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Mark as unread' }).click();
      await row(page, 'weather').click();
      await open1(page, 'weather');
      await page.waitForTimeout(1200);
      await row(page, 'harbor').click();
      await open1(page, 'harbor');
      same(await page.locator('.nb-thread-new + [data-message]').getAttribute('data-message'), 'heavy', 'the first new message');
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
    name: 'chat: the bar for a reply stays where it is while the thread scrolls', at: `${HARBOR}?thread=heavy`, on: { viewport: { width: 1280, height: 380 }, ...still },
    async run(page) {
      const bar = page.locator('.nb-panel').getByRole('textbox', { name: 'Reply' }).or(page.locator('.nb-footed-foot .nb-compose')).first();
      await bar.waitFor();
      const scroller = page.locator('.nb-footed > [data-scroll]');
      must(await scroller.evaluate((el) => el.scrollHeight > el.clientHeight + 40), 'there is nothing to scroll');
      for (const to of [0, 9999]) {
        await scroller.evaluate((el, top) => { el.scrollTop = top; }, to);
        const box = await bar.boundingBox();
        must(box !== null && box.y > 200 && box.y + box.height <= 380, `scrolled to ${to}, the bar is at ${JSON.stringify(box)}`);
      }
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
      same(all, ['React', 'Reply', 'Pin', 'Remind me', 'Copy text', 'Copy link', 'Mark as unread', 'Delete'], 'the menu');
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
  {
    name: 'chats: what is new comes first, and nothing moves while somebody reads', at: APP, on: { ...desktop, ...still },
    async run(page) {
      await row(page, 'harbor').waitFor();
      const list = page.getByRole('treegrid', { name: 'Conversations' });
      same(await list.getByRole('heading').allInnerTexts(), ['New', 'People', 'crew', 'Summer in crew'], 'headings');
      same(await names(page), ['Dana', 'harbor', 'general', 'harbor news', 'Claude', 'Dana, Lee', LONG_NAME, 'weather', 'regatta'], 'the list');
      same([await counted(page, 'Dana'), await counted(page, 'harbor'), await counted(page, 'general')], ['2', '1', ''], 'numbers');
      await row(page, 'harbor').click();
      await page.getByText('He still talks about it.').first().waitFor();
      await until(page, async () => (await counted(page, 'harbor')) === '', 'harbor still counts after reading it');
      same((await names(page)).slice(0, 4), ['Dana', 'harbor', 'general', 'harbor news'], 'the list while reading');
      await page.getByRole('link', { name: /^Chat/ }).getByText('2').waitFor();
      await row(page, 'weather').click();
      await page.getByText('No messages yet').waitFor();
      same((await names(page)).slice(0, 3), ['Dana', 'general', 'harbor news'], 'the list after leaving');
      // Somebody writes where this person is not.
      await call(page, 'dana', 'send', { text: '[@Sam](node:sam) one more thing' }, null, 'node:regatta');
      await until(page, async () => (await names(page))[1] === 'regatta', 'a mention does not come to the top');
      // And where they are: it stays where it is.
      await call(page, 'dana', 'send', { text: 'It will snow.' }, null, 'node:weather');
      await page.getByText('It will snow.').first().waitFor();
      same((await names(page)).slice(0, 4), ['Dana', 'regatta', 'general', 'harbor news'], 'the list after a message in the open one');
    },
  },
  {
    name: 'chats: the keyboard goes from one to the next, also while writing', at: `${APP}/weather`, on: { ...desktop, ...still },
    async run(page) {
      await open1(page, 'weather');
      const to = async (keys: string, name: string) => { await page.keyboard.press(keys); await open1(page, name); };
      await to('Alt+ArrowDown', 'regatta');
      await to('Alt+ArrowUp', 'weather');
      await to('Alt+ArrowDown', 'regatta');
      await page.locator('.nb-foot .cm-content').first().click();
      await page.keyboard.type('Half a thought');
      await to('Alt+Shift+ArrowDown', 'Dana');
      await to('Alt+Shift+ArrowDown', 'harbor');
      await page.goBack();
      await open1(page, 'Dana');
      await row(page, 'regatta').click();
      await open1(page, 'regatta');
      await until(page, async () => (await bar(page).innerText()).includes('Half a thought'), 'the draft is gone');
      // With the arrows alone nothing opens, so nothing is read on the way.
      await page.getByRole('treegrid', { name: 'Conversations' }).focus();
      await page.keyboard.press('Home');
      same(await page.locator('h1').innerText(), 'regatta', 'what is open');
      const [first = ''] = await names(page);
      must(first !== 'regatta', 'it is the first one itself');
      await page.keyboard.press('Enter');
      await open1(page, first);
      await page.keyboard.press('ControlOrMeta+k');
      await page.keyboard.type('Next with');
      await page.getByRole('option', { name: /Next with something new/ }).waitFor();
    },
  },
  {
    name: 'chats: on a phone it is a list, then a channel, and back leads to where the list was', at: APP, on: { ...phone, ...still, viewport: { width: 390, height: 500 } },
    async run(page) {
      await row(page, 'regatta').waitFor();
      const list = page.locator('.nb-split-list');
      await list.evaluate((el) => { el.scrollTop = 240; });
      const at = await list.evaluate((el) => el.scrollTop);
      must(at > 100, 'the list does not scroll');
      const box = await row(page, 'weather').boundingBox();
      must(box !== null, 'weather is not there');
      await touch(page, box.x + 80, box.y + 20);
      await open1(page, 'weather');
      must(!(await list.isVisible()), 'the list is still there');
      await page.getByRole('link', { name: 'Back to Chat' }).click();
      await list.waitFor();
      same(await list.evaluate((el) => el.scrollTop), at, 'where the list is');
      await touch(page, box.x + 80, box.y + 20);
      await open1(page, 'weather');
      await page.goBack();
      await list.waitFor();
      same(page.url().replace(/^.*\/apps/, '/apps'), APP, 'the address');
    },
  },
  {
    name: 'chats: a message to somebody opens what there is, and starts what there is not', at: APP, on: { ...desktop, ...still },
    async run(page) {
      const pick = async (...who: string[]) => {
        await page.getByRole('button', { name: 'New', exact: true }).click(); await page.getByRole('menuitem', { name: 'New message' }).click();
        for (const one of who) await page.getByRole('option', { name: one }).click();
        await page.getByRole('button', { name: 'Write', exact: true }).click();
      };
      await row(page, 'Dana').waitFor();
      await pick('Dana');
      await page.getByText('And take the drill with you, please.').waitFor();
      same(new URL(page.url()).pathname, `${APP}/d-dana`, 'the address');
      await pick('Lee');
      await open1(page, 'Lee');
      await write(page, 'Do you have the long ropes?');
      await line(page, 'Do you have the long ropes?').waitFor();
      const id = new URL(page.url()).pathname.split('/').at(-1);
      // Lee can read it, and Dana does not even see that it is there.
      const { items } = await wire<{ items: { fields: Record<string, unknown> }[] }>(page, 'query', { ref: `node:${id}`, query: { kind: 'message' } }, 'lee');
      same(items.map((one) => one.fields.text), ['Do you have the long ropes?'], 'what Lee sees');
      must(await wire(page, 'get', { ref: `node:${id}` }, 'dana').then(() => false, () => true), 'Dana can open it');
      await pick('Lee');
      await open1(page, 'Lee');
      same(new URL(page.url()).pathname.split('/').at(-1), id, 'the conversation with Lee');
      const { items: talks } = await wire<{ items: { ref: string }[] }>(page, 'find', { kind: 'direct' });
      same(talks.length, 4, 'conversations');
    },
  },
  {
    name: 'chats: nobody gets a second conversation because the first is not loaded yet', at: APP, on: { ...desktop, ...still },
    async run(page) {
      await row(page, 'Dana').waitFor();
      // Who is in a conversation takes its time, as on a slow connection.
      await page.evaluate(() => {
        const line = (window as unknown as { wire: Wire }).wire;
        const run = line.run.bind(line) as (op: string, input: { ref?: string }) => Promise<unknown>;
        const slow = async (op: string, input: { ref?: string }) => {
          if (op === 'get_record' && input.ref?.endsWith('#about/about')) await new Promise((later) => setTimeout(later, 1500));
          return run(op, input);
        };
        Object.assign(line, { run: slow });
      });
      const pick = async () => {
        await page.getByRole('button', { name: 'New', exact: true }).click(); await page.getByRole('menuitem', { name: 'New message' }).click();
        await page.getByRole('option', { name: 'Lee' }).click();
        await page.getByRole('button', { name: 'Write', exact: true }).click();
        await page.getByRole('dialog').waitFor({ state: 'detached' });
        return new URL(page.url()).pathname;
      };
      const first = await pick();
      same(await pick(), first, 'the second time');
    },
  },
  {
    name: 'chats: a new channel is made beside the others and opens', at: `${APP}/weather`, on: { ...desktop, ...still },
    async run(page) {
      await open1(page, 'weather');
      await page.getByRole('button', { name: 'New', exact: true }).click(); await page.getByRole('menuitem', { name: 'New channel' }).click();
      await page.getByRole('dialog').getByText('crew').waitFor();
      await page.keyboard.type('winter storage');
      await page.keyboard.press('Enter');
      await open1(page, 'winter storage');
      await row(page, 'winter storage').waitFor();
      const all = await names(page);
      same(all.slice(all.indexOf(LONG_NAME), -1), [LONG_NAME, 'weather', 'winter storage'], 'the folder');
    },
  },
  {
    name: 'chats: somebody can be left in peace, and an Admin sets the order', at: `${APP}?me=dana`, on: { ...desktop, ...still },
    async run(page) {
      const choose = async (name: string, what: string) => { await row(page, name).click({ button: 'right' }); await page.getByRole('menuitem', { name: what }).or(page.getByRole('menuitemcheckbox', { name: what })).click(); };
      await row(page, 'weather').waitFor();
      await call(page, 'sam', 'send', { text: '[@Dana](node:dana) look up' }, null, 'node:weather');
      await until(page, async () => (await counted(page, 'weather')) === '1', 'a mention does not count');
      await choose('weather', 'Quiet for me');
      await until(page, async () => (await counted(page, 'weather')) === '', 'it still counts');
      // For Dana the others are new, and stand above until they are read.
      for (const id of ['minutes-talk', 'regatta']) await wire(page, 'call', { ref: `node:${id}`, action: 'read', on: null, input: {} });
      await until(page, async () => (await names(page)).indexOf(LONG_NAME) > (await names(page)).indexOf('Lee'), 'it is still new');
      const order = async () => (await names(page)).filter((one) => ['weather', 'winter', LONG_NAME].includes(one));
      same(await order(), [LONG_NAME, 'weather'], 'the order');
      await choose('weather', 'Move up');
      await until(page, async () => (await order())[0] === 'weather', 'it did not move');
      await choose('weather', 'Section');
      await page.getByRole('textbox', { name: 'Section' }).fill('Summer');
      await page.keyboard.press('Enter');
      await until(page, async () => (await names(page)).join().includes('weather,regatta'), 'it is not in the section');
    },
  },
  {
    name: 'chats: what is new in a thread is one press away', at: `${APP}/general`, on: { ...desktop, ...still },
    async run(page) {
      await open1(page, 'general');
      await page.waitForTimeout(1200);
      await call(page, 'lee', 'send', { text: 'Seven people now.', thread: 'heavy' });
      await until(page, async () => (await names(page)).slice(0, 3).includes('harbor'), 'harbor is not new');
      await row(page, 'harbor').click();
      await open1(page, 'harbor');
      const button = page.getByRole('button', { name: 'New in a thread' });
      await button.click();
      await page.getByRole('complementary', { name: 'Thread' }).getByText('Seven people now.').waitFor();
      await until(page, async () => (await button.count()) === 0, 'the button stays');
    },
  },
  {
    name: 'chats: an app for only this begins with it, and links open in it', at: '/?only=chat', on: { ...phone, ...still },
    async run(page) {
      await row(page, 'harbor').waitFor();
      await page.evaluate(() => { history.pushState(null, '', '/node/harbor%23message/m5?only=chat'); dispatchEvent(new PopStateEvent('popstate')); });
      await inSight(page, 'm5');
      same(new URL(page.url()).pathname, `${APP}/harbor/m5`, 'the address');
      await page.getByRole('link', { name: 'Back to Chat' }).click();
      await row(page, 'harbor').waitFor();
    },
  },
  {
    name: 'chat: what an AI wrote as somebody stands under their name', at: `${CREW}/general`, on: { ...desktop, ...still },
    async run(page) {
      const by = async (words: string) => (await line(page, words).locator('.nb-said-head').innerText()).split('\n').slice(0, -1);
      await open(page);
      same(await by('I moved the launch call'), ['Dana'], 'whose words those are');
    },
  },
  {
    name: 'chat: a poll is asked, answered, answered otherwise, and closed', at: `${CREW}/weather`, on: { ...desktop, ...still },
    async run(page) {
      await bar(page).waitFor();
      await page.getByRole('button', { name: 'Ask everybody' }).click();
      await page.keyboard.type('When do we lift the boats?');
      same(await page.getByRole('dialog').getByRole('textbox', { name: /^Answer/ }).count(), 2, 'lines at first');
      for (const [i, name] of ['Friday', 'Saturday', 'Friday'].entries()) await page.getByRole('textbox', { name: `Answer ${i + 1}` }).fill(name);
      await page.getByRole('button', { name: 'Ask', exact: true }).click();
      await page.getByText('This is there already').waitFor();
      await page.getByRole('textbox', { name: 'Answer 3' }).fill('Not at all');
      await page.getByRole('button', { name: 'Ask', exact: true }).click();
      const poll = line(page, 'When do we lift the boats?').getByRole('radiogroup');
      const answers = async () => (await poll.getByRole('radio').allInnerTexts()).map((one) => one.replace(/\s+/g, ' ').trim());
      await poll.waitFor();
      await poll.getByRole('radio', { name: 'Friday' }).click();
      const asked = (await messages(page, 'node:weather')).at(-1)?.id ?? '';
      await call(page, 'lee', 'vote', { picks: [0] }, asked, 'node:weather');
      await until(page, async () => (await answers())[0]?.endsWith('2') ?? false, 'two do not count as two');
      await poll.getByRole('radio', { name: 'Saturday' }).click();
      await until(page, async () => (await answers())[0]?.endsWith('1') === true && (await answers())[1]?.endsWith('1') === true, 'the answer did not move');
      await poll.getByRole('radio', { name: 'Saturday' }).click();
      await line(page, 'When do we lift the boats?').getByText('1 person answered').waitFor();
      await line(page, 'When do we lift the boats?').click({ button: 'right', position: { x: 60, y: 8 } });
      await page.getByRole('menuitem', { name: 'Close the poll' }).click();
      await line(page, 'When do we lift the boats?').getByText('it is over').waitFor();
      must(await poll.getByRole('radio', { name: 'Friday' }).isDisabled(), 'one can still answer');
    },
  },
  {
    name: 'chat: a message goes out later, or now, or not at all, and only its writer sees it', at: `${APP}/d-claude`, on: { ...desktop, ...still },
    async run(page) {
      await line(page, 'Did anybody write over the holidays?').getByText(/^Goes out/).waitFor();
      await bar(page).click();
      await page.keyboard.type('Good morning');
      await page.getByRole('button', { name: 'Send later' }).click();
      await page.getByRole('button', { name: /^Tomorrow morning/ }).click();
      const mine = line(page, 'Good morning');
      await mine.getByText('Goes out 25 Dec, 9:00').waitFor();
      await until(page, async () => !(await bar(page).innerText()).includes('Good morning'), 'the bar still has it');
      same((await wire<{ items: unknown[] }>(page, 'query', { ref: 'node:d-claude', query: { kind: 'later' } }, 'claude')).items.length, 0, 'what the other one sees');
      const choose = async (words: string, what: string) => { await line(page, words).click({ button: 'right' }); await page.getByRole('menuitem', { name: what }).click(); };
      await choose('Good morning', 'Do not send');
      await mine.waitFor({ state: 'detached' });
      await page.locator('.nb-notice', { hasText: 'Not sent' }).getByRole('button', { name: 'Undo' }).click();
      await mine.waitFor();
      await choose('Good morning', 'Send now');
      await until(page, async () => (await messages(page, 'node:d-claude')).at(-1)?.fields.text === 'Good morning' && (await mine.count()) === 1 && (await mine.getByText(/^Goes out/).count()) === 0, 'it did not go out, or twice');
    },
  },
  {
    name: 'chats: opens where somebody was, and does not read it for them', at: APP, on: { ...desktop, ...still },
    async run(page) {
      // Never here before: the first one, which is the most urgent.
      await open1(page, 'Dana');
      await page.getByText('And take the drill with you, please.').waitFor();
      await page.waitForTimeout(1600);
      same(await counted(page, 'Dana'), '2', 'what counts before they did something');
      await page.getByText('And take the drill with you, please.').click();
      await until(page, async () => (await counted(page, 'Dana')) === '', 'it still counts after they did');
      // It clears by itself as long as they look at it.
      await call(page, 'dana', 'send', { text: 'Thank you.' }, null, 'node:d-dana');
      await page.getByText('Thank you.').waitFor();
      await until(page, async () => (await counted(page, 'Dana')) === '', 'a new one in the open one keeps counting');
      await row(page, 'weather').click();
      await open1(page, 'weather');
      await page.goto(page.url().replace(/\/apps.*/, `${APP}?new`));
      await page.getByRole('dialog').getByText('New message').waitFor();
      await page.keyboard.press('Escape');
      await open1(page, 'weather');
      must(!page.url().includes('new'), 'the address would open it again');
    },
  },
  {
    name: 'chat: a line after a slash uses what is beside the channel, or asks for the rest', at: `${CREW}/general?beside`, on: { ...desktop, ...still },
    async run(page) {
      const sent = async () => (await messages(page, 'node:general')).length;
      const before = await sent();
      await bar(page).click();
      await page.keyboard.type('/sea');
      await page.getByRole('option', { name: /season quick_add/ }).first().waitFor();
      await page.keyboard.press('Enter');
      await until(page, async () => (await bar(page).innerText()).startsWith('/season quick_add '), 'the command is not in the bar');
      await page.keyboard.type('Paint the small one tomorrow 15:00');
      await page.keyboard.press('Enter');
      const events = async () => (await wire<{ items: { fields: Record<string, unknown> }[] }>(page, 'query', { ref: 'node:season', query: { kind: 'event' } })).items.map((one) => one.fields.title);
      await until(page, async () => (await events()).includes('Paint the small one'), 'the calendar does not have it');
      must(!(await bar(page).innerText()).includes('Paint'), 'it is still in the bar');
      await page.locator('.nb-notice', { hasText: 'season' }).getByRole('button', { name: 'Undo' }).click();
      await until(page, async () => !(await events()).includes('Paint the small one'), 'undo did not take it back');
      // Without a time it asks, and keeps what was written.
      await bar(page).click();
      await page.keyboard.type('/season add Dry');
      await page.keyboard.press('Enter');
      const form = page.getByRole('dialog');
      same(await form.getByRole('textbox', { name: 'Title' }).inputValue(), 'Dry', 'the title in the form');
      await page.keyboard.press('Escape');
      await form.waitFor({ state: 'detached' });
      // What the calendar refuses is not lost either.
      await bar(page).click();
      await page.keyboard.type('/season add "Dry the ropes" tomorrow 15:00');
      await page.keyboard.press('Enter');
      await until(page, async () => (await form.getByRole('textbox', { name: 'Title' }).inputValue().catch(() => '')) === 'Dry the ropes', 'the refused one is lost');
      await page.keyboard.press('Escape');
      await form.waitFor({ state: 'detached' });
      await bar(page).click();
      await page.keyboard.type('/poll Who paints?');
      await page.keyboard.press('Enter');
      same(await page.getByRole('dialog').getByRole('textbox', { name: 'Question' }).inputValue(), 'Who paints?', 'the question');
      await page.keyboard.press('Escape');
      same(await sent(), before, 'messages');
    },
  },
  {
    name: 'chat: what happens in the folder stands between the messages, if an Admin wants it', at: `${CREW}/general?beside&me=dana`, on: { ...desktop, ...still },
    async run(page) {
      await open(page);
      const notes = page.locator('.nb-noted');
      await notes.getByText('changed packing list.md, 3 times').waitFor();
      // Only the very same is one line.
      for (const title of ['Dry the ropes', 'Paint the small one']) must(await notes.getByText(`added ${title} in season`).count() === 1, `no line of its own for ${title}`);
      const order = await page.locator('.nb-thread .nb-said, .nb-thread .nb-noted').allInnerTexts();
      const at = (words: string) => order.findIndex((one) => one.includes(words));
      must(at('own hook now') < at('Lift the pontoons') && at('Lift the pontoons') < at('Closed between the years') && at('launch call to 15:00') < at('packing list'), `the order: ${order.join(' / ')}`);
      await notes.getByRole('link', { name: 'packing list.md' }).click();
      await page.waitForURL(/packing/);
      await page.goBack();
      await open(page);
      // Only until they do not want it any more.
      await page.getByRole('button', { name: 'About' }).click();
      await page.getByRole('switch', { name: 'Show what happens in the folder' }).click();
      await until(page, async () => (await notes.count()) === 0, 'the lines are still there');
      // The last line is not a message, and what was read still counts.
      await page.getByRole('switch', { name: 'Show what happens in the folder' }).click();
      await notes.first().waitFor();
      await call(page, 'lee', 'send', { text: 'Seen?' }, null, 'node:general');
      await page.getByText('Seen?').waitFor();
      await until(page, async () => ((await wire<{ stats: { id: string; count: number }[] }>(page, 'get_status', { ref: 'node:general' })).stats.find((one) => one.id === 'unread')?.count ?? 1) === 0, 'it was not read');
    },
  },
  {
    name: 'chat: a path becomes a link while somebody writes, and when it goes out', at: `${CREW}/weather?beside`, on: { ...desktop, ...still },
    async run(page) {
      await bar(page).click();
      await page.keyboard.type('It is in /projects/crew/packing list.md, I think. More in /projects/crew');
      await until(page, async () => !(await bar(page).innerText()).includes('/projects/crew/packing'), 'the path is still there');
      await page.waitForTimeout(500);
      await page.keyboard.press('Enter');
      await until(page, async () => (await messages(page, 'node:weather')).length > 0, 'it did not go out');
      same((await messages(page, 'node:weather')).at(-1)?.fields.text, 'It is in [packing list.md](node:packing), I think. More in [crew](node:crew)', 'what went out');
      await page.locator('[data-message]').last().getByRole('list', { name: 'Things in this message' }).getByText('packing list.md').waitFor();
    },
  },
  {
    name: 'chats: what is shared from another app goes where somebody says, and not out by itself', at: APP, on: { ...phone, ...still },
    async run(page) {
      await row(page, 'weather').waitFor();
      await page.evaluate(() => {
        (window as unknown as { share: (id: string, it: { text: string; files: File[] }) => void }).share('chat', { text: 'Look at this', files: [new File(['wind,3'], 'wind.csv', { type: 'text/csv' })] });
        history.pushState(null, '', '/apps/chat?new');
        dispatchEvent(new PopStateEvent('popstate'));
      });
      const where = page.getByRole('dialog');
      await where.getByText('Send to').waitFor();
      await where.getByRole('searchbox', { name: 'Find a conversation' }).fill('wea');
      await where.getByRole('button', { name: 'weather' }).click();
      await open1(page, 'weather');
      await page.locator('.nb-compose-files').getByText('wind.csv').waitFor();
      await until(page, async () => (await bar(page).innerText()).includes('Look at this'), 'the text is not in the bar');
      same((await messages(page, 'node:weather')).length, 0, 'messages before they press Send');
      await page.getByRole('button', { name: 'Send', exact: true }).click();
      await line(page, 'Look at this').getByText('wind.csv').waitFor();
      // The keyboard of a phone stays open for the next one.
      must(await bar(page).evaluate((el) => el === document.activeElement), 'the cursor is not in the bar any more');
    },
  },
  {
    name: 'chats: 300 channels in one folder', at: `${APP}?large`, on: { ...desktop, ...still }, alone: true,
    async run(page) {
      await row(page, 'Dana').waitFor();
      const drawn = await page.locator('.nb-browse-row').count();
      must(drawn > 5 && drawn < 80, `${drawn} rows are drawn`);
      await page.getByRole('treegrid', { name: 'Conversations' }).focus();
      await page.keyboard.press('End');
      await page.keyboard.press('Enter');
      await open1(page, 'room 300');
      return `${drawn} rows drawn`;
    },
  },
  {
    name: 'chats: fits a small phone', at: APP, on: { ...phone, viewport: { width: 320, height: 568 } },
    async run(page) {
      await row(page, 'harbor').waitFor();
      same(await page.evaluate(() => document.documentElement.scrollWidth), 320, 'width');
    },
  },
];
