// Uses mail the way a person would. A part of `pnpm check mail`.

import { boxOf, type Check, desktop, must, phone, rest, same, scrollFrames, touch } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const FRIDAY = 'Is the harbor closed on Friday?';
const row = (page: Page, name: string) => page.locator(`[role=row]:has(b:text-is("${name}"))`);
const gone = (page: Page, name: string) => row(page, name).waitFor({ state: 'detached' });
const title = (page: Page, name: string) => page.getByRole('heading', { name, exact: true }).first().waitFor();
const paper = (page: Page) => page.locator('.nb-write');
const undo = (page: Page) => page.getByRole('button', { name: 'Undo' }).click();
type Wire = { run: (op: string, input: unknown) => Promise<unknown>; plug: (on: boolean) => void; other: (who: string, op: string, input: unknown) => Promise<unknown> };
const run = (page: Page, op: string, input: unknown) => page.evaluate(([what, sent]) => (window as unknown as { wire: Wire }).wire.run(what, sent), [op, input] as const);
const plug = (page: Page, on: boolean) => page.evaluate((to) => (window as unknown as { wire: Wire }).wire.plug(to), on);
type Rec = { id: string; fields: Record<string, unknown> };
/** What the made-up server really has. */
const kept = async (page: Page, kind: string) => ((await run(page, 'query', { ref: 'node:support', query: { kind, limit: 100 } })) as { items: Rec[] }).items;
const until = async (page: Page, what: string, test: () => Promise<boolean>) => {
  for (let i = 0; i < 60; i++) { if (await test()) return; await page.waitForTimeout(50); }
  must(false, what);
};
/** Tab until the list has it. */
const toList = async (page: Page) => {
  const list = page.getByRole('treegrid').or(page.getByRole('grid')).first();
  for (let i = 0; i < 40 && !(await list.evaluate((el) => el === document.activeElement)); i++) await page.keyboard.press('Tab');
  must(await list.evaluate((el) => el === document.activeElement), 'Tab never reached the list');
};

export const MAIL: Check[] = [
  {
    name: 'mail: through the inbox with nothing but the keyboard', at: '/apps/mail', on: desktop,
    async run(page) {
      await row(page, FRIDAY).waitFor();
      await toList(page);
      const at = () => page.locator('[role=row][aria-selected=true] b').innerText();
      const first = await at();
      await page.keyboard.press('ArrowDown');
      const second = await at();
      must(first !== second, 'the arrow did not move');
      await page.keyboard.press('Enter');
      await title(page, second);
      await toList(page);
      await page.keyboard.press('e');
      await gone(page, second);
      await page.getByRole('button', { name: 'Undo' }).waitFor();
      await page.keyboard.press('ControlOrMeta+z');
      await row(page, second).waitFor();
      await row(page, FRIDAY).click();
      await toList(page);
      await page.keyboard.press('r');
      await paper(page).waitFor();
      must(await paper(page).evaluate((el) => el.contains(document.activeElement)), 'writing did not get the keyboard');
      await page.keyboard.type('Ten is fine.');
      await page.keyboard.press('ControlOrMeta+Enter');
      await paper(page).waitFor({ state: 'detached' });
      await until(page, 'the answer never reached the outbox', async () => (await kept(page, 'outgoing')).some((one) => String(one.fields.text).startsWith('Ten is fine.')));
    },
  },
  {
    name: 'mail: an answer goes to the right one, waits, and can be taken back', at: '/apps/mail/inbox/support/t1', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Reply', exact: true }).last().click();
      await paper(page).getByText('Noor Aziz').first().waitFor();
      await page.keyboard.type('See you at ten.');
      await paper(page).getByText('Saved').waitFor();
      const [draft] = await kept(page, 'draft');
      same([draft?.fields.answers, draft?.fields.to], ['m3', ['Noor Aziz <noor@aziz.example>']], 'draft');
      await paper(page).getByRole('button', { name: 'Send', exact: true }).click();
      await page.getByText(/^Goes out /).waitFor();
      same((await kept(page, 'draft')).length, 0, 'drafts left');
      await undo(page);
      await page.getByText(/^Goes out /).waitFor({ state: 'detached' });
      await until(page, 'it still goes out', async () => !(await kept(page, 'outgoing')).some((one) => one.fields.text === 'See you at ten.'));
      same((await kept(page, 'draft')).map((one) => one.fields.text), ['See you at ten.'], 'the draft is back');
    },
  },
  {
    name: 'mail: the list says what a message is about, right below the tabs', at: '/apps/mail', on: desktop,
    async run(page) {
      await row(page, FRIDAY).getByText('Then we come at ten.').waitFor();
      await rest(page);
      const [tabs, head] = [await page.getByRole('tab', { name: 'More' }).boundingBox(), await page.getByRole('heading', { name: 'Today' }).boundingBox()];
      must(tabs !== null && head !== null && head.y - (tabs.y + tabs.height) < 20, `${head?.y} is far below ${tabs?.y}`);
      // Every row starts where the one above it ends, also around the headings.
      const all = await page.locator('[role=rowgroup] > *').evaluateAll((some) => some.map((one) => [(one as HTMLElement).offsetTop, (one as HTMLElement).offsetHeight] as const).toSorted((a, b) => a[0] - b[0]));
      must(all.length > 6 && all.every(([top], i) => i === 0 || top === (all[i - 1]?.[0] ?? 0) + (all[i - 1]?.[1] ?? 0)), `rows at ${JSON.stringify(all)}`);
    },
  },
  {
    name: 'mail: an answer says its subject once, until somebody changes it', at: '/apps/mail/inbox/support/t1', on: phone,
    async run(page) {
      await page.getByRole('button', { name: 'Reply', exact: true }).last().click();
      const field = paper(page).getByRole('textbox', { name: 'Subject' });
      await paper(page).getByRole('heading', { name: `Re: ${FRIDAY}` }).waitFor();
      const body = paper(page).getByRole('textbox', { name: 'Message' });
      await until(page, 'reply did not focus the message', () => body.evaluate((el) => document.activeElement === el));
      await paper(page).getByRole('button', { name: 'Show original message' }).click();
      await paper(page).getByRole('button', { name: 'Hide original message' }).click();
      same(await field.count(), 0, 'fields for the subject');
      await paper(page).getByRole('button', { name: 'Subject' }).click();
      same([await field.inputValue(), await field.evaluate((el) => el === document.activeElement)], [`Re: ${FRIDAY}`, true], 'the field');
    },
  },
  ...[desktop, phone].map((on): Check => ({
    name: `mail: ?new begins a letter, once, on a ${on === phone ? 'phone' : 'desktop'}`, at: '/apps/mail?new', on,
    async run(page) {
      await paper(page).waitFor();
      must(!page.url().includes('new'), `it stays in the address: ${page.url()}`);
      // With the signature, which is asked for at the same time.
      const text = paper(page).getByRole('textbox', { name: 'Message' });
      await until(page, 'there is no signature in it', async () => (await text.innerText()).includes('sam@sams.example'));
      must(await text.evaluate((el) => el === document.activeElement), 'the message did not get focus');
      await page.keyboard.type('Hi!');
      must((await text.innerText()).startsWith('Hi!'), 'typing did not start before the signature');
      await paper(page).getByRole('button', { name: 'Close' }).click();
      await paper(page).waitFor({ state: 'detached' });
      await page.reload();
      await row(page, FRIDAY).waitFor();
      must(await paper(page).count() === 0, 'it began another one after loading the page again');
    },
  })),
  {
    name: 'mail: a new letter comes from your own address, unless you choose another', at: '/apps/mail', on: desktop,
    async run(page) {
      const drafts = async (inbox: string) => ((await run(page, 'query', { ref: `node:${inbox}`, query: { kind: 'draft', limit: 100 } })) as { items: Rec[] }).items.filter((one) => one.fields.subject === 'Ropes');
      await row(page, FRIDAY).getByText(/^support: /).waitFor();
      await page.getByRole('button', { name: 'Write' }).first().click();
      const from = paper(page).getByRole('button', { name: /^From/ });
      await from.getByText('sam@sams.example').waitFor();
      await paper(page).getByRole('textbox', { name: 'Subject' }).fill('Ropes');
      await until(page, 'it is not kept in the own inbox', async () => (await drafts('sams-mail')).length === 1);
      await from.click();
      await page.getByRole('option').getByText('support@tidewater.example').click();
      await until(page, 'it did not move to the other inbox', async () => (await drafts('support')).length === 1 && (await drafts('sams-mail')).length === 0);
      same(await paper(page).getByRole('textbox', { name: 'Subject' }).inputValue(), 'Ropes', 'subject');
    },
  },
  {
    name: 'mail: what is not finished is kept, and goes on where it was', at: '/apps/mail', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Write' }).first().click();
      await paper(page).getByRole('textbox', { name: 'Subject' }).fill('The long table');
      await paper(page).getByRole('button', { name: 'Close' }).click();
      await paper(page).waitFor({ state: 'detached' });
      await page.getByRole('tab', { name: 'More' }).click();
      await page.getByRole('menuitem', { name: 'On its way out' }).click();
      await page.getByRole('list', { name: 'Drafts' }).getByRole('button', { name: /^The long table/ }).click();
      same(await paper(page).getByRole('textbox', { name: 'Subject' }).inputValue(), 'The long table', 'subject');
    },
  },
  {
    name: 'mail: archiving shows at once, for one and for several, and one undo brings all back', at: '/apps/mail', on: desktop,
    async run(page) {
      await row(page, 'Crane on Friday').click();
      await row(page, 'Cannot sign in').click({ modifiers: ['ControlOrMeta'] });
      await row(page, 'Cannot sign in').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Archive' }).click();
      await gone(page, 'Crane on Friday');
      await gone(page, 'Cannot sign in');
      await page.getByText('Archived: 2 conversations').waitFor();
      await undo(page);
      await row(page, 'Crane on Friday').waitFor();
      await row(page, 'Cannot sign in').waitFor();
    },
  },
  {
    name: 'mail: snoozing, moving and answering for somebody, each from its question', at: '/apps/mail', on: desktop,
    async run(page) {
      const ask = async (what: string) => {
        await row(page, 'Crane on Friday').click({ button: 'right' });
        await page.getByRole('menuitem', { name: new RegExp(`^${what}(?! to)`) }).click();
        return page.getByRole('dialog');
      };
      const thread = async () => (await kept(page, 'thread')).find((one) => one.id === 't3')?.fields ?? {};
      await (await ask('Snooze')).getByRole('button', { name: 'Next week' }).click();
      await gone(page, 'Crane on Friday');
      must(Number((await thread()).snoozed) > 0, 'it is not snoozed');
      await undo(page);
      await row(page, 'Crane on Friday').waitFor();
      await (await ask('Move')).getByRole('button', { name: 'Storage' }).click();
      await gone(page, 'Crane on Friday');
      same((await thread()).folders, ['f-storage'], 'folders');
      await undo(page);
      await row(page, 'Crane on Friday').waitFor();
    },
  },
  {
    name: 'mail: a conversation is given to somebody who can open it, and back to nobody', at: '/apps/mail', on: desktop,
    async run(page) {
      const ask = async () => {
        await row(page, 'Crane on Friday').click({ button: 'right' });
        await page.getByRole('menuitem', { name: /^Assign/ }).click();
        return page.getByRole('dialog', { name: 'Who answers this?' });
      };
      const who = async () => (await kept(page, 'thread')).find((one) => one.id === 't3')?.fields.assigned ?? null;
      // The list is there at once, and says who could not answer.
      const first = await ask();
      await first.getByText('Cannot open this inbox').first().waitFor();
      must(await first.getByRole('button', { name: 'Nobody' }).count() === 0, 'it is nobody\'s already');
      await first.getByRole('option').getByText('Lee', { exact: true }).click();
      await row(page, 'Crane on Friday').getByText('for Lee').waitFor();
      same(await who(), 'lee', 'who answers');
      await (await ask()).getByRole('button', { name: 'Nobody' }).click();
      await until(page, 'it still belongs to somebody', async () => (await who()) === null);
    },
  },
  {
    name: 'mail: colleagues talk below a conversation, and nothing of it is sent', at: '/apps/mail/inbox/support/t1', on: desktop,
    async run(page) {
      const sent = (await kept(page, 'outgoing')).length;
      await page.locator('.nb-compose [contenteditable=true]').click();
      await page.keyboard.type('Are ten people too many?');
      await page.keyboard.press('Enter');
      const talk = page.locator('.nb-talk', { hasText: 'Are ten people too many?' });
      await talk.waitFor();
      // This conversation has several messages, and it is about one of them.
      same(await talk.count(), 1, 'times it is there');
      same((await kept(page, 'outgoing')).length, sent, 'mail on its way');
    },
  },
  {
    name: 'mail: what came with a message opens', at: '/apps/mail/inbox/support/t8', on: desktop,
    async run(page) {
      await title(page, 'Winter storage, the list');
      // The made-up server has no bytes, so what matters is that it is asked for.
      await page.evaluate(() => { window.open = (to) => { Object.assign(window, { opened: String(to) }); return null; }; });
      await page.getByRole('list', { name: 'Files' }).getByRole('button').first().click();
      must(Boolean(await page.evaluate(() => (window as unknown as { opened?: string }).opened)), 'nothing opened');
    },
  },
  {
    name: 'mail: a rule opens from the settings', at: '/apps/mail/settings?open=node:support', on: desktop,
    async run(page) {
      await page.getByRole('list', { name: 'Rules' }).getByRole('button', { name: /^Shops/ }).click();
      await page.getByRole('dialog').getByText('Shops').or(page.getByRole('dialog').getByRole('textbox').first()).first().waitFor();
    },
  },
  {
    name: 'mail: an inbox is connected, and says what is wrong until it is', at: '/apps/mail/settings', on: phone,
    async run(page) {
      const inboxes = async () => ((await run(page, 'find', { kind: 'inbox' })) as { items: { name: string }[] }).items.map((one) => one.name);
      const before = await inboxes();
      const ask = page.getByRole('dialog', { name: 'New inbox' });
      const field = (name: string) => ask.getByLabel(name, { exact: true });
      const connect = () => ask.getByRole('button', { name: 'Make the inbox' }).click();
      const begin = async () => {
        await page.getByRole('button', { name: 'Make another inbox' }).click();
        await ask.getByText('One I have elsewhere').click();
        await field('Address').fill('sam@nowhere.example');
        await field('Password').fill('wrong');
        await connect();
        // The field it is about is not on the screen yet.
        await ask.getByText('could not be found').waitFor();
      };
      await begin();
      await ask.getByRole('button', { name: 'Cancel' }).click();
      await until(page, 'an inbox that was never connected stays', async () => (await inboxes()).length === before.length);
      await begin();
      await ask.getByText('Type in the servers').click();
      await field('Incoming server').fill('mail.nowhere.example');
      await field('Outgoing server').fill('mail.nowhere.example');
      await connect();
      await ask.getByText('The password was not accepted.').waitFor();
      await field('Password').fill('right');
      await connect();
      await ask.waitFor({ state: 'detached' });
      same((await inboxes()).filter((one) => !before.includes(one)), ['sam@nowhere.example'], 'the new inbox, once');
      await page.getByRole('heading', { name: 'sam@nowhere.example' }).waitFor();
    },
  },
  {
    name: 'mail: what was brought in says so, can be sorted, and nothing is sent from there', at: '/apps/mail/archive/old-mail/v1?old&open=node:old-mail', on: desktop,
    async run(page) {
      await title(page, 'The first boat');
      await page.getByText('Brought in from Google by Sam.').first().waitFor();
      const off = (button: ReturnType<Page['getByRole']>) => button.evaluate((el) => el.getAttribute('aria-disabled') === 'true' || (el as HTMLButtonElement).disabled);
      must(await off(page.getByRole('button', { name: 'Reply', exact: true }).last()), 'an answer can be written');
      must(await off(page.getByRole('button', { name: 'Write' }).first()), 'a new letter can be written');
      await row(page, 'The first boat').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Move to inbox' }).click();
      await gone(page, 'The first boat');
      await page.goto(page.url().replace(/\/apps.*/, '/apps/mail/settings?old&open=node:old-mail'));
      await page.getByText('12,408 messages, by Sam').waitFor();
      await page.getByText('keeps what was brought in').waitFor();
      // With an inbox of their own beside it, a letter comes from there.
      await page.goto(page.url().replace(/\/apps.*/, '/apps/mail?old&new'));
      await paper(page).getByRole('button', { name: /^From/ }).getByText('sam@sams.example').waitFor();
    },
  },
  {
    name: 'mail: a new inbox gets an address on a domain here, and asks for nothing else', at: '/apps/mail/settings', on: phone,
    async run(page) {
      const inboxes = async () => ((await run(page, 'find', { kind: 'inbox' })) as { items: { name: string; ref: string }[] }).items;
      const before = (await inboxes()).length;
      const ask = page.getByRole('dialog', { name: 'New inbox' });
      const make = () => ask.getByRole('button', { name: 'Make the inbox' }).click();
      await page.getByRole('button', { name: 'Make another inbox' }).click();
      // The first choice, so nobody has to choose it. No password, no servers.
      await ask.getByLabel('Address', { exact: true }).fill('support');
      same(await ask.getByLabel('Password').count(), 0, 'fields for a password');
      await make();
      await ask.getByText('taken: support@tidewater.example').waitFor();
      await ask.getByLabel('Address', { exact: true }).fill('Harbor.Crew@tidewater.example');
      await make();
      await ask.waitFor({ state: 'detached' });
      await page.getByText('harbor.crew@tidewater.example is here', { exact: false }).first().waitFor();
      const after = await inboxes();
      const made = after.find((one) => one.name === 'harbor.crew@tidewater.example');
      same(after.length, before + 1, 'inboxes, one more');
      const { items } = (await run(page, 'query', { ref: 'node:domain', query: { kind: 'address', limit: 50 } })) as { items: { fields: Record<string, unknown> }[] };
      same(items.find((one) => one.fields.address === 'harbor.crew@tidewater.example')?.fields.to, made?.ref, 'where the address leads');
    },
  },
  {
    name: 'mail: an inbox of our own says why a letter is spam, and who still has to get one', at: '/apps/mail/spam/own-mail/v2?own', on: desktop,
    async run(page) {
      await page.getByText('It is not from harbor-bank.example, whatever it says. That is why it is among the spam.').waitFor();
      await page.goto(page.url().replace('/spam/own-mail/v2', '/inbox/own-mail/v1'));
      await page.getByText('It reached the others. pat@olsen.example does not have it yet', { exact: false }).first().waitFor();
      await page.goto(page.url().replace(/\/inbox\/.*$/, '/settings?own&open=node:own-mail'));
      await page.getByText('are on a domain that is kept here', { exact: false }).waitFor();
      await page.getByRole('list', { name: 'Sender addresses' }).getByText('boats@tidewater.example').first().click({ button: 'right' });
      must(await page.getByRole('menuitem', { name: 'Remove' }).getAttribute('aria-disabled') === 'true', 'an address of a domain can be removed here');
    },
  },
  {
    name: 'mail: without a connection it can still be sorted, and that arrives later', at: '/apps/mail', on: desktop,
    async run(page) {
      await row(page, 'Crane on Friday').waitFor();
      await plug(page, false);
      await page.getByText('No connection.').waitFor();
      await row(page, 'Crane on Friday').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Archive' }).click();
      await gone(page, 'Crane on Friday');
      await plug(page, true);
      await until(page, 'the server never heard of it', async () => (await kept(page, 'thread')).find((one) => one.id === 't3')?.fields.inbox === undefined);
      same(await row(page, 'Crane on Friday').count(), 0, 'it came back');
    },
  },
  {
    name: 'mail: an answer written without a connection goes out later, once', at: '/apps/mail/inbox/support/t1', on: desktop,
    async run(page) {
      await page.getByRole('button', { name: 'Reply', exact: true }).last().waitFor();
      // Opening it marks it as read, which would otherwise wait as well.
      await until(page, 'it was never marked as read', async () => !(await kept(page, 'message')).some((one) => one.fields.thread === 't1' && one.fields.unread));
      await plug(page, false);
      await page.getByText('No connection.').waitFor();
      await page.getByRole('button', { name: 'Reply', exact: true }).last().click();
      await paper(page).getByText('Noor Aziz').first().waitFor();
      await page.keyboard.type('Written on a train.');
      await paper(page).getByText('Kept on this device').waitFor();
      await page.keyboard.type(' Twice.');
      await page.waitForTimeout(900);
      await paper(page).getByRole('button', { name: 'Send', exact: true }).click();
      await paper(page).waitFor({ state: 'detached' });
      await page.getByText('Goes out when you are back online').waitFor();
      await page.getByText('2 changes go out when you are back.').waitFor();
      await plug(page, true);
      await until(page, 'it never arrived', async () => (await kept(page, 'outgoing')).some((one) => String(one.fields.text).startsWith('Written on a train. Twice.')));
      const out = (await kept(page, 'outgoing')).filter((one) => String(one.fields.text).startsWith('Written on a train.'));
      same([out.length, out[0]?.fields.to, out[0]?.fields.answers], [1, ['Noor Aziz <noor@aziz.example>'], 'm3'], 'outbox');
      same((await kept(page, 'draft')).length, 0, 'drafts left');
    },
  },
  {
    name: 'mail: search finds a person and a word, and filters narrow it', at: '/apps/mail', on: desktop,
    async run(page) {
      const find = page.getByRole('searchbox', { name: 'Search mail' });
      await find.fill('mika');
      await row(page, 'Two bookings, one boat').waitFor();
      await row(page, 'Thank you!').waitFor();
      same(await row(page, FRIDAY).count(), 0, 'somebody else');
      await page.getByRole('button', { name: 'Filter' }).click();
      await page.getByRole('menuitem', { name: 'Is' }).click();
      await page.getByRole('menuitem', { name: 'Unread' }).click();
      await gone(page, 'Thank you!');
      await row(page, 'Two bookings, one boat').waitFor();
      await page.getByRole('button', { name: 'Any is' }).click();
      await row(page, 'Thank you!').waitFor();
      // The same words and choices as in the search over everything.
      await find.fill('');
      await find.pressSequentially('from:mika ');
      await page.getByRole('button', { name: 'From mika' }).waitFor();
      same(await find.inputValue(), '', 'field');
      await row(page, 'Two bookings, one boat').waitFor();
      await gone(page, FRIDAY);
      await find.fill('"second booking"');
      await gone(page, 'Thank you!');
      await row(page, 'Two bookings, one boat').waitFor();
      await page.getByRole('button', { name: 'Any from' }).click();
      await find.fill('nothing has this');
      await page.getByText('Nothing found').waitFor();
      await find.fill('');
      await row(page, FRIDAY).waitFor();
    },
  },
  {
    name: 'mail: an AI is stopped before its mail goes out', at: '/apps/mail', on: desktop,
    async run(page) {
      await page.getByText(/sends "Re: Two bookings, one boat"/).waitFor();
      await page.getByRole('button', { name: 'Do not send' }).click();
      await page.getByText(/sends "Re: Two bookings, one boat"/).waitFor({ state: 'detached' });
      same((await kept(page, 'outgoing')).map((one) => one.fields.state), ['stopped'], 'outbox');
    },
  },
  {
    name: 'mail: a message cannot run or fetch anything until somebody asks for its pictures', at: '/apps/mail/inbox/support/t5', on: desktop,
    async run(page) {
      const frame = page.locator('iframe').last();
      await frame.waitFor();
      const sandbox = await frame.getAttribute('sandbox');
      must(sandbox !== null && !sandbox.includes('allow-scripts') && !sandbox.includes('allow-forms'), `the frame may ${sandbox}`);
      const pictures = () => frame.contentFrame().locator('img').count();
      same(await pictures(), 0, 'pictures before');
      await page.getByRole('button', { name: 'Show pictures' }).click();
      await until(page, 'the pictures never came', async () => (await pictures()) === 1);
      // Where it would come from. A request to anywhere else fails every check.
      const from = await frame.contentFrame().locator('img').getAttribute('src');
      must(from !== null && !/^(https?:)?\/\//.test(from), `a picture from ${from}`);
    },
  },
  {
    name: 'mail: a letter is shown to its last line', at: '/apps/mail/spam/support/t7', on: desktop,
    async run(page) {
      const frame = page.locator('iframe').first();
      await frame.contentFrame().getByRole('link').waitFor();
      await until(page, 'the frame is shorter than the letter', async () => frame.evaluate((el) => {
        const inside = (el as HTMLIFrameElement).contentDocument?.querySelector('a')?.getBoundingClientRect();
        return inside !== undefined && inside.height > 0 && inside.bottom <= el.clientHeight;
      }));
    },
  },
  {
    name: 'mail: a simple page looks like ours, with what it quotes folded away', at: '/apps/mail/inbox/support/t3', on: desktop,
    async run(page) {
      const frame = page.locator('iframe').last();
      await frame.waitFor();
      const inside = frame.contentFrame();
      const quoted = inside.getByText('Can we have the crane on Friday?');
      await inside.getByText('The crane is yours until noon.').waitFor();
      same([await quoted.isVisible(), await inside.getByText('Dana wrote:').isVisible(), await inside.locator('body.rich').count()], [false, false, 0], 'before');
      const low = (await frame.boundingBox())?.height ?? 0;
      await inside.locator('summary').click();
      await quoted.waitFor();
      await until(page, 'the frame did not grow with it', async () => ((await frame.boundingBox())?.height ?? 0) > low + 20);
    },
  },
  {
    name: 'mail: a message becomes an event with a way back', at: '/apps/mail/inbox/support/t3', on: desktop,
    async run(page) {
      await title(page, 'Crane on Friday');
      await row(page, 'Crane on Friday').click({ button: 'right' });
      await page.getByRole('menuitem', { name: 'Make an event' }).click();
      const ask = page.getByRole('dialog');
      await ask.getByRole('button', { name: 'Make the event' }).click();
      await page.getByText(/^Crane on Friday is in /).waitFor();
      const calendars = ((await run(page, 'find', { shape: 'events' })) as { items: { ref: string }[] }).items;
      const said = await Promise.all(calendars.map(async ({ ref }) => ((await run(page, 'comments', { ref })) as { items: unknown[] }).items));
      must(JSON.stringify(said).includes('node:support#message/m5'), 'nothing leads back to the message');
    },
  },
  {
    name: 'mail: a message becomes a task, with a day or a time as the list keeps it', at: '/apps/mail/inbox/support/t3?tasks', on: desktop,
    async run(page) {
      const ask = page.getByRole('dialog', { name: 'Make a task' });
      const add = async (list: string, pick: () => Promise<void>) => {
        await row(page, 'Crane on Friday').click({ button: 'right' });
        await page.getByRole('menuitem', { name: /^Make a task/ }).click();
        await ask.getByRole('radio', { name: list }).click();
        const due = ask.getByRole('button', { name: 'Due', exact: true });
        await due.click();
        await pick();
        // Where the time of day can be set too, it stays open.
        if (await due.getAttribute('aria-expanded') === 'true') await page.keyboard.press('Escape');
        await ask.getByRole('button', { name: 'Make the task' }).click();
        await page.getByText(`Crane on Friday is in ${list}`).waitFor();
      };
      const day = () => page.getByRole('button', { name: 'Thu 31 Dec' }).click();
      const rows = async (ref: string) => ((await run(page, 'query', { ref, query: { kind: 'row', limit: 10 } })) as { items: Rec[] }).items.map((one) => one.fields);
      await add('Harbor work', day);
      const days = await rows('node:by-day');
      same(days.map((one) => [one.title, one.done, one.deadline]), [['Crane on Friday', false, '2026-12-31']], 'a list of days');
      await add('Today', day);
      const [task] = await rows('node:by-time');
      must(typeof task?.due === 'number', `a list of moments has ${JSON.stringify(task)}`);
      must(JSON.stringify(await run(page, 'comments', { ref: 'node:by-day' })).includes('node:support#message/m5'), 'nothing leads back to the message');
    },
  },
  {
    name: 'mail: who may only read can look, and nothing more', at: '/apps/mail/inbox/sams-mail/u1?me=lee', on: desktop,
    async run(page) {
      await title(page, 'Dinner on Saturday');
      must(await page.getByRole('button', { name: 'Reply', exact: true }).last().evaluate((el) => el.getAttribute('aria-disabled') === 'true' || (el as HTMLButtonElement).disabled), 'Reply can be pressed');
      await page.waitForTimeout(1200);
      const { items } = (await run(page, 'query', { ref: 'node:sams-mail', query: { kind: 'message', limit: 10 } })) as { items: Rec[] };
      same(items.find((one) => one.id === 's1')?.fields.unread, true, 'unread');
    },
  },
  {
    name: 'mail: on a phone, a swipe archives, a tap opens, and back returns', at: '/apps/mail', on: phone,
    async run(page) {
      await row(page, 'Crane on Friday').waitFor();
      const box = await boxOf(page, '[role=row]:has(b:text-is("Crane on Friday"))');
      await touch(page, box.x + box.width - 40, box.y + box.height / 2, { dx: -260 });
      await gone(page, 'Crane on Friday');
      await undo(page);
      await row(page, 'Crane on Friday').waitFor();
      // At once. On a busy machine a tap in steps takes as long as holding it.
      const other = await boxOf(page, `[role=row]:has(b:text-is("${FRIDAY}"))`);
      await touch(page, other.x + other.width / 3, other.y + other.height / 2);
      await title(page, FRIDAY);
      same(await row(page, 'Crane on Friday').isVisible(), false, 'the list is still there');
      await page.goBack();
      await row(page, 'Crane on Friday').waitFor();
    },
  },
  ...['/apps/mail', '/apps/mail/inbox/support/t1', '/apps/mail/inbox/support/t5', '/apps/mail/out', '/apps/mail/settings?open=node:support'].map((at): Check => ({
    name: `mail: fits a small phone: ${at}`, at, on: { ...phone, viewport: { width: 320, height: 568 } },
    async run(page) {
      await page.waitForTimeout(300);
      same(await page.evaluate(() => document.documentElement.scrollWidth), 320, 'width');
    },
  })),
  {
    name: 'mail: 100,000 conversations, scrolling', at: '/apps/mail?big=100000', on: { ...desktop, deviceScaleFactor: 2 }, alone: true,
    async run(page) {
      await page.locator('[role=rowgroup] [role=row]').first().waitFor({ timeout: 20_000 });
      await page.mouse.move(300, 500);
      const { typical, slow, frames } = await scrollFrames(page);
      const drawn = await page.locator('[role=rowgroup] [role=row]').count();
      must(drawn > 0 && drawn < 120, `${drawn} rows are drawn`);
      return `${drawn} drawn, ${frames} frames, ${typical} ms typical, ${slow} ms slowest 1%`;
    },
  },
];
