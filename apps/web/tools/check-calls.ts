// Calls, as far as one browser and the made-up server go. Nobody else is really
// there, so nothing is heard. `check-server-calls.ts` has three browsers that hear
// and see each other.

import { type Check, desktop, must, phone, same } from '@node-black/ui/testing';
import type { Page } from 'playwright';

const HARBOR = '/at/projects/crew/harbor';
const still = { reducedMotion: 'reduce' } as const;
const wire = <T>(page: Page, op: string, input: unknown, as?: string) => page.evaluate(([what, sent, who]) => {
  const { wire: line } = window as unknown as { wire: { run: (...all: unknown[]) => Promise<never>; other: (...all: unknown[]) => Promise<never> } };
  return who ? line.other(who, what, sent) : line.run(what, sent);
}, [op, input, as] as const) as Promise<T>;
const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true }).first();
const bar = (page: Page) => page.locator('.nb-during').getByRole('region', { name: /^Call in/ });
/** A microphone that hears nothing, and never a real one. `without` is a computer
 * that has none. */
const quiet = (page: Page, without = false) => page.evaluate((none) => {
  navigator.mediaDevices.getUserMedia = () => (none ? Promise.reject(new DOMException('none', 'NotFoundError')) : Promise.resolve(new AudioContext().createMediaStreamDestination().stream));
}, without);
interface Call { who: { user: { name: string }; sound: boolean }[] }
const names = async (page: Page) => (await wire<Call[]>(page, 'calls', {})).map((one) => one.who.map((each) => each.user.name).join(', ')).join(' | ');
const until = async (page: Page, what: () => Promise<string>, wanted: string) => {
  let got = '';
  for (let i = 0; i < 80 && got !== wanted; i++) {
    got = await what();
    await page.waitForTimeout(60);
  }
  same(got, wanted, 'after a while');
};

export const CALLS: Check[] = [
  {
    name: 'calls: one press joins, and it stays on every page', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await quiet(page);
      await button(page, 'Start a call').waitFor();
      same(await bar(page).count(), 0, 'bars without a call');
      await wire(page, 'join_call', { ref: 'node:harbor', screen: 'd1', sound: true }, 'dana');
      await page.getByText('Dana is in a call here').waitFor();
      await button(page, 'Join').click();
      await bar(page).waitFor();
      await until(page, () => names(page), 'Dana, Sam');
      same(await page.getByText('Dana is in a call here').count(), 0, 'lines about a call somebody is in');
      await button(page, 'Turn off the microphone').click();
      await until(page, async () => String((await wire<Call[]>(page, 'calls', {}))[0]?.who[1]?.sound), 'false');
      await page.locator('.nb-side').getByRole('link', { name: /^Notices/ }).click();
      await page.getByRole('heading', { name: 'Notices', level: 1 }).waitFor();
      must(await button(page, 'Turn on the microphone').isVisible(), 'the bar is gone on another page');
      // Its own page has everybody, and the same buttons only once.
      await bar(page).getByRole('link').click();
      await page.getByRole('button', { name: /^You, microphone off/ }).waitFor();
      same(await page.getByRole('button', { name: 'Leave the call', exact: true }).count(), 1, 'buttons to leave');
      await button(page, 'Leave the call').click();
      await page.getByRole('heading', { name: 'harbor' }).first().waitFor();
      await until(page, () => names(page), 'Dana');
    },
  },
  {
    name: 'calls: without a microphone somebody can still listen', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await quiet(page, true);
      await button(page, 'Start a call').click();
      await bar(page).getByRole('link').click();
      await page.getByText('There is no microphone here. You hear the others, and they do not hear you.').waitFor();
      await button(page, 'Leave the call').click();
      await until(page, () => names(page), '');
    },
  },
  {
    name: 'calls: a conversation rings on any page, and can be declined', at: '/notices', on: { ...desktop, ...still },
    async run(page) {
      await quiet(page);
      const card = page.getByRole('alertdialog', { name: 'Dana is calling' });
      await wire(page, 'join_call', { ref: 'node:d-dana', screen: 'd1' }, 'dana');
      await card.getByRole('button', { name: 'Decline' }).click();
      await card.waitFor({ state: 'detached' });
      await wire(page, 'leave_call', { ref: 'node:d-dana', screen: 'd1' }, 'dana');
      await wire(page, 'join_call', { ref: 'node:d-dana', screen: 'd2' }, 'dana');
      await card.getByRole('button', { name: 'Answer' }).click();
      await bar(page).waitFor();
      await until(page, () => names(page), 'Dana, Sam');
      // A channel never does.
      await wire(page, 'join_call', { ref: 'node:harbor', screen: 'l1' }, 'lee');
      await page.waitForTimeout(200);
      same(await page.getByRole('alertdialog').count(), 0, 'cards');
    },
  },
  {
    name: 'calls: one that the server does not know any more is over', at: HARBOR, on: { ...desktop, ...still },
    async run(page) {
      await quiet(page);
      await button(page, 'Start a call').click();
      await bar(page).waitFor();
      await wire(page, 'leave_call', { ref: 'node:harbor', screen: null });
      await page.getByText('The call is over').waitFor();
      await bar(page).waitFor({ state: 'detached' });
    },
  },
  {
    name: 'calls: on a phone the bar covers nothing', at: HARBOR, on: { ...phone, ...still },
    async run(page) {
      await quiet(page);
      await button(page, 'Start a call').click();
      await bar(page).waitFor();
      const [call, write, tabs] = await Promise.all([bar(page), page.locator('.nb-foot .nb-compose, .nb-foot form').first(), page.locator('.nb-tabbar')].map((one) => one.boundingBox()));
      if (!call || !write || !tabs) throw new Error('something is not there');
      must(write.y + write.height <= call.y + 1, `the bar for writing ends at ${write.y + write.height}, and the call begins at ${call.y}`);
      must(call.y + call.height <= tabs.y + 8, `the call ends at ${call.y + call.height}, and the tabs begin at ${tabs.y}`);
      same(await page.evaluate(() => document.documentElement.scrollWidth), 390, 'width');
    },
  },
  {
    name: 'calls: in the app for chat alone the bar covers nothing', at: '/?only=chat', on: { ...phone, ...still },
    async run(page) {
      await quiet(page);
      await page.getByRole('heading', { name: 'Chat', level: 1, exact: true }).waitFor();
      const go = (to: string) => page.evaluate((at) => (window as unknown as { go: (to: string) => void }).go(at), to);
      await go(HARBOR);
      await button(page, 'Start a call').click();
      await bar(page).waitFor();
      const boxes = (...all: string[]) => Promise.all(all.map(async (one) => {
        const box = await page.locator(one).first().boundingBox();
        if (!box) throw new Error(`${one} is not there`);
        return box;
      }));
      const [call, write] = await boxes('.nb-during', '.nb-foot .nb-compose, .nb-foot form');
      if (!call || !write) return;
      must(write.y + write.height <= call.y + 1, `the bar for writing ends at ${write.y + write.height}, and the call begins at ${call.y}`);
      must(call.y + call.height <= 844 && call.y + call.height > 820, `the call ends at ${call.y + call.height}`);
      await go('/');
      await page.getByRole('heading', { name: 'Chat', level: 1, exact: true }).waitFor();
      const [below, add] = await boxes('.nb-during', '.nb-float');
      if (!below || !add) return;
      must(add.y + add.height <= below.y + 1, `the button for a new one ends at ${add.y + add.height}, and the call begins at ${below.y}`);
    },
  },
];
