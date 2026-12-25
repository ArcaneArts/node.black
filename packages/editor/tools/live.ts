// Several people in one text, with the real server in Rust. First without a
// browser and with everything that goes wrong, then in two browsers.
//   pnpm live
//   ROUNDS=1000 SEED=5 pnpm live storm      looks further, and only at storms

import { mkdir } from 'node:fs/promises';
import { history } from '@codemirror/commands';
import { EditorState, type Extension, Transaction, type TransactionSpec } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import type { BrowserContext, Page } from 'playwright';
import { Live, type LiveNow, type Page as Place, type Wire } from '../src/live/live.ts';
import { shared } from '../src/live/text.ts';
import { dice } from '../test/dice.ts';
import { Server } from './live-server.ts';
import { DESKTOP, type Site, start } from './site.ts';
import { type Bench, goTo, must, press, same, text } from './try.ts';

const pause = (ms: number) => new Promise((done) => setTimeout(done, ms));

/** An editor without a browser. */
class Bare implements Place {
  state: EditorState;
  constructor(text: string, extension: Extension) {
    this.state = EditorState.create({ doc: text, extensions: [history(), extension, EditorState.lineSeparator.of('\n')] });
  }
  /** Called with everything that is done to the text. */
  watch: (tr: Transaction) => void = () => {};
  dispatch = (spec: TransactionSpec) => {
    const tr = this.state.update(spec);
    this.watch(tr);
    const startState = this.state;
    this.state = tr.state;
    const update = { docChanged: tr.docChanged, selectionSet: tr.selection !== undefined, focusChanged: false, state: tr.state, startState, transactions: [tr] };
    for (const hear of this.state.facet(EditorView.updateListener)) hear(update as unknown as Parameters<typeof hear>[0]);
  };
  get text(): string {
    return this.state.doc.toString();
  }
}

/** Somebody with a laptop. */
class Person {
  readonly name: string;
  private readonly server: Server;
  private kept: string | null = null;
  private live!: Live;
  private wire: (Wire & { cut: () => void }) | null = null;
  page!: Bare;
  /** What the server said last, and when a word went away. */
  heard = '';
  gone: string[] = [];
  /** Whether there is a connection to be had. */
  online = true;
  constructor(name: string, server: Server) {
    this.name = name;
    this.server = server;
    this.open();
  }
  /** Opens the page, as after starting the computer. */
  open(): void {
    this.live = new Live({
      waits: [5, 15, 30],
      connect: (hears) => {
        if (!this.online) {
          setTimeout(hears.close);
          return { send: () => {}, close: () => {} };
        }
        this.wire = this.server.connect(this.name, { ...hears, message: (text) => {
          this.heard = text;
          hears.message(text);
        } });
        setTimeout(hears.open);
        return this.wire;
      },
      store: { read: () => Promise.resolve(this.kept), write: async (text) => void (this.kept = text) },
    });
    const { text, extension } = this.live.start('', this.kept);
    this.page = new Bare(text, extension);
    this.page.watch = (tr) => {
      if (!tr.docChanged) return;
      const [old, now] = [tr.startState.doc.toString(), tr.newDoc.toString()];
      const tell = (this.heard ? JSON.parse(this.heard) : {}) as { type?: string; text?: string | null };
      const { known, mine } = tr.startState.field(shared) ?? {};
      const note = (word: string, how: string) => this.gone.push(`${word} ${how} ${this.name}: ${JSON.stringify({ changes: tr.changes.toJSON(), old, known: known?.toString(), mine: mine?.map(({ change, sent }) => [change.toJSON(), sent]), heard: this.heard }).slice(0, 8000)}`);
      const wordsOf = (text: string) => text.match(/<[A-Za-z]+\d+[^\w<>]?>/gu) ?? [];
      // Coming back with the whole text, words in it may be split by one's own.
      if (tell.type === 'welcome' && tell.text && tr.annotation(Transaction.remote)) for (const word of wordsOf(tell.text)) if (!now.includes(word)) note(word, 'came split to');
      for (const word of wordsOf(old)) if (!now.includes(word)) note(word, 'went from');
    };
    this.live.attach(this.page);
  }
  /** Closes it and opens it again. */
  restart(): void {
    this.live.end();
    this.open();
  }
  cut(): void {
    this.wire?.cut();
  }
  get now(): LiveNow {
    return this.live.now;
  }
  end(): void {
    this.live.end();
  }
}

async function storms(part: number): Promise<string> {
  const roll = dice(Number(process.env['SEED'] ?? 1) * 100 + part);
  const rounds = Number(process.env['ROUNDS'] ?? 220);
  const server = new Server('# A page\r\n\r\nwith some words\r\n');
  const people = ['Dana', 'Sam', 'Lee', 'Kim'].map((name) => new Person(name, server));
  const words: string[] = [];
  const count = { cuts: 0, kills: 0, restarts: 0, ai: 0 };
  for (let round = 0; round < rounds; round++) {
    const person = people[roll(people.length)];
    if (!person) continue;
    const { page } = person;
    const did = roll(24);
    if (did < 13) {
      // Words are in brackets, and nothing goes inside of those.
      const places: number[] = [];
      let inside = false;
      for (let i = 0; i <= page.text.length; i++) {
        if (!inside && !/[\udc00-\udfff]/.test(page.text.charAt(i))) places.push(i);
        if (page.text[i] === '<') inside = true;
        if (page.text[i] === '>') inside = false;
      }
      const at = places[roll(places.length)] ?? 0;
      if (roll(4) === 0) {
        const many = /^[^<\ud800-\udfff]{0,4}/.exec(page.text.slice(at))?.[0].length ?? 0;
        if (many > 0) page.dispatch({ changes: { from: at, to: at + many }, userEvent: 'delete' });
      } else {
        const word = `<${person.name}${words.length}${['', 'é', '👍'][roll(3)]}>`;
        words.push(word);
        const insert = roll(4) === 0 ? `\n${word}` : word;
        page.dispatch({ changes: { from: at, insert }, selection: { anchor: at + insert.length }, userEvent: 'input.type' });
      }
    } else if (did < 15) {
      person.online = !person.online;
      if (!person.online) person.cut();
      count.cuts += 1;
    } else if (did === 15) {
      person.restart();
      count.restarts += 1;
    } else if (did === 16) {
      await server.kill();
      count.kills += 1;
    } else if (did === 17) {
      const { text, revision } = await server.read();
      // Reading, thinking and writing takes a moment, and others go on typing.
      await pause(roll(4) * 10);
      const word = `<ai${words.length}>`;
      if (await server.write(roll(2) === 0 ? `${word}\r\n${text}` : text + word, 'Claude', revision) !== null) {
        words.push(word);
        count.ai += 1;
      }
    } else await pause(roll(30));
  }
  for (const person of people) person.online = true;
  const end = Date.now() + 30_000;
  const calm = () => people.every((one) => one.now.how === 'live' && one.now.safe && one.page.text === people[0]?.page.text);
  let since = 0;
  while (since < 5) {
    must(Date.now() < end, `somebody still waits: ${JSON.stringify(people.map(({ now }) => now))}`);
    await pause(30);
    since = calm() ? since + 1 : 0;
  }
  const { text: file } = await server.read();
  for (const { name, page } of people) same(page.text, file.replaceAll('\r\n', '\n'), `${name} sees something else`);
  const flat = file.replaceAll('\r\n', '\n');
  const wrong = words.filter((word) => flat.split(word).length !== 2);
  // Without the words inside of it, one that was split is whole again. One that
  // is still not there is lost.
  let rest = flat;
  const found = new Set<string>();
  for (let before = -1; before < found.size; ) {
    before = found.size;
    for (const word of words) {
      if (found.has(word) || !rest.includes(word)) continue;
      rest = rest.replace(word, '');
      found.add(word);
    }
  }
  const became = wrong.map((word) => {
    const times = flat.split(word).length - 1;
    // How it happened, the start of it first.
    const how = people.flatMap((one) => one.gone).filter((one) => one.startsWith(word)).sort((a, b) => Number(b.includes(' came split ')) - Number(a.includes(' came split ')));
    // A word that was split may have lost a part to somebody who deleted a few letters.
    return [word, times > 1 ? `there ${times} times` : found.has(word) ? 'split' : 'gone', how[0] ?? ''];
  });
  same(became, [], 'words that are not there exactly once');
  must((file.match(/\r\n/g)?.length ?? 0) > 2, 'the line ends of the file changed');
  for (const person of people) person.end();
  server.stop();
  return `${words.length} words, ${count.cuts} cuts, ${count.restarts} restarts, ${count.kills} kills, ${count.ai} by an AI`;
}

type Shown = Bench & { live: LiveNow; liveHears: Record<number, { message: (text: string) => void; close: () => void }> };

/** One page in a browser, connected to the server through this program. */
async function seat(site: Site, server: Server, name: string, who: string, wrong: string[], context: BrowserContext | null = null, away = { yes: false }) {
  const wires = new Map<number, Wire & { cut: () => void }>();
  const page = await site.open(name, 'live', context ?? DESKTOP, wrong, undefined, async (made) => {
    const hearsOf = (id: number) => ({
      open: () => {},
      message: (said: string) => void made.evaluate(([one, words]) => (window as unknown as Shown).liveHears[one]?.message(words), [id, said] as const).catch(() => {}),
      close: () => void made.evaluate((one) => (window as unknown as Shown).liveHears[one]?.close(), id).catch(() => {}),
    });
    await made.exposeFunction('liveSend', (id: number, said: string) => {
      if (away.yes) return hearsOf(id).close();
      if ('client' in (JSON.parse(said) as object)) wires.set(id, server.connect(who, hearsOf(id)));
      wires.get(id)?.send(said);
    });
    await made.exposeFunction('liveLeave', (id: number) => wires.get(id)?.close());
  });
  const how = (want: LiveNow['how']) => page.waitForFunction((one) => (window as unknown as Shown).live?.how === one, want);
  await how(away.yes ? 'away' : 'live');
  return {
    page,
    how,
    cut: async () => {
      away.yes = true;
      for (const wire of wires.values()) wire.cut();
      await how('away');
    },
    back: async () => {
      away.yes = false;
      // Browsers say it more than once.
      await page.evaluate(() => [1, 2].forEach(() => dispatchEvent(new Event('online'))));
      await how('live');
    },
  };
}

/** One person with the same file in two tabs, and no connection. */
async function tabs(name: string): Promise<string> {
  const server = new Server('Boats');
  const site = await start([name]);
  const wrong: string[] = [];
  const type = async (page: Page, words: string) => {
    await page.locator('.cm-content').click();
    await press(page, 'ControlOrMeta+End');
    await page.keyboard.type(words);
  };
  const first = await seat(site, server, name, 'Dana', wrong);
  const context = first.page.context();
  await first.cut();
  await type(first.page, ' first');
  await pause(600);
  // This one cannot have the words of the other, and says so before it closes.
  const second = await seat(site, server, name, 'Dana', wrong, context, { yes: true });
  same(await text(second.page), '');
  await type(second.page, 'second');
  await pause(600);
  const asked = second.page.waitForEvent('dialog');
  await second.page.close({ runBeforeUnload: true });
  const dialog = await asked;
  same(dialog.type(), 'beforeunload');
  await dialog.dismiss();
  // The first one asks nothing: its words are on the device.
  first.page.on('dialog', () => wrong.push('a question for nothing'));
  const closed = first.page.waitForEvent('close');
  await first.page.close({ runBeforeUnload: true });
  await closed;
  const third = await seat(site, server, name, 'Dana', wrong, context, { yes: true });
  same(await text(third.page), 'Boats first');
  await Promise.all([second.back(), third.back()]);
  for (const { page } of [second, third]) await page.waitForFunction(() => {
    const { live, editor } = window as unknown as Shown;
    return live.safe && live.saved && editor.text.includes('first') && editor.text.includes('second');
  });
  const { text: file } = await server.read();
  for (const { page } of [second, third]) same(await text(page), file);
  for (const word of ['Boats', 'first', 'second']) same(file.split(word).length, 2, word);
  same(wrong, []);
  await site.close();
  server.stop();
  return 'two tabs without a connection keep their own words';
}

async function browsers(name: string): Promise<string> {
  const server = new Server('# Plan\n\nThe wind is calm.\n\n| Boat | People |\n| ---- | ------ |\n| Raft | 2      |\n');
  const site = await start([name]);
  const wrong: string[] = [];
  const [dana, sam] = await Promise.all([seat(site, server, name, 'Dana', wrong), seat(site, server, name, 'Sam', wrong)]);
  const agree = async (want: string) => {
    for (const { page } of [dana, sam]) await page.waitForFunction((words) => (window as unknown as Bench).editor.text.includes(words), want, { timeout: 5000 }).catch(async () => {
      const now = await page.evaluate(() => (window as unknown as Shown).live);
      must(false, `no ${JSON.stringify(want)} in ${JSON.stringify(await text(page))}, which knows ${JSON.stringify(now)}, with ${JSON.stringify(await server.read())} on the disk`);
    });
  };
  await goTo(dana.page, 'The wind is ');
  await dana.page.keyboard.type('very ');
  await agree('The wind is very calm.');
  same(await sam.page.locator('.ed-guest i').innerText(), 'Dana');
  // Both in one word, and one of them makes it bold.
  await goTo(sam.page, 'calm', true);
  await press(sam.page, 'ControlOrMeta+b');
  await goTo(dana.page, 'very');
  await Promise.all([dana.page.keyboard.type(' very'), goTo(sam.page, 'Plan').then(() => sam.page.keyboard.type(' for Friday'))]);
  await agree('The wind is very very **calm**.');
  await agree('# Plan for Friday');
  // One in a table, the other without a connection.
  await dana.cut();
  await sam.page.locator('td').first().click();
  await press(sam.page, 'End');
  await sam.page.keyboard.type(' two');
  await goTo(dana.page, '**calm**.');
  await dana.page.keyboard.type(' Bring a coat.');
  await dana.back();
  await agree('| Raft two | 2      |');
  await agree('**calm**. Bring a coat.');
  // An AI saves the file while both have it open.
  const now = await server.read();
  must(await server.write(`${now.text}\nWritten by Claude.\n`, 'Claude', now.revision) !== null, 'the AI could not save');
  await agree('Written by Claude.');
  // Undo takes back what this person did, and nobody else's words.
  for (let i = 0; i < 12; i++) await press(dana.page, 'ControlOrMeta+z');
  must(!(await text(dana.page)).includes('coat'), 'undo did nothing');
  await agree('Written by Claude.');
  await agree('for Friday');
  await server.kill();
  await sam.page.locator('.cm-content').first().press('End');
  await Promise.all([dana.how('live'), sam.how('live')]);
  await goTo(sam.page, 'Written by Claude.');
  await sam.page.keyboard.type(' Read by Sam.');
  await agree('Read by Sam.');
  await goTo(sam.page, 'Written by', true);
  await goTo(dana.page, 'The wind');
  await dana.page.locator('.ed-guest-range').waitFor();
  const folder = new URL('../pictures/', import.meta.url).pathname;
  await mkdir(folder, { recursive: true });
  await dana.page.screenshot({ path: `${folder}live-${name}.png` });
  await dana.page.waitForFunction(() => (window as unknown as Shown).live.saved);
  same((await server.read()).text.trimEnd(), (await text(dana.page)).trimEnd(), 'the file');
  same(wrong, []);
  await site.close();
  server.stop();
  return 'two people, a table, a connection that drops, an AI and a server that dies';
}

const jobs: [string, () => Promise<string>][] = [
  ['storm 1', () => storms(1)], ['storm 2', () => storms(2)], ['storm 3', () => storms(3)],
  ['chromium', () => browsers('chromium')], ['webkit', () => browsers('webkit')],
  ['tabs in chromium', () => tabs('chromium')], ['tabs in webkit', () => tabs('webkit')],
];
const only = process.argv.slice(2);
let failed = 0;
await Promise.all(jobs.filter(([name]) => only.length === 0 || only.some((part) => name.includes(part))).map(async ([name, run]) => {
  try {
    console.log(` ok  ${name}: ${await run()}`);
  } catch (e) {
    failed += 1;
    console.log(`FAIL ${name}: ${e instanceof Error ? (e.stack ?? e.message) : String(e)}`);
  }
}));
process.exit(failed > 0 ? 1 : 0);
