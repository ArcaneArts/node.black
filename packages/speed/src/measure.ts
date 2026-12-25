// Measures a running server from the outside, through the doors people use, on
// the large organization that `nbk demo --large` makes.
//
//   node packages/speed/src/measure.ts --nbk target/release/nbk --folder store --out results
//
// It asks what the screens ask, as Dana, who can open everything, and as Vera,
// who was given some hundred small things. What opens something is measured twice:
// right after a start with nothing in the memory of the computer (`--cold`, which
// needs sudo), and again and again after that.
//
// `--minutes 3` is how long the fifty people stay, and `--only search` measures
// what has that in its name.

import { execFileSync } from 'node:child_process';
import { closeSync, fsyncSync, mkdirSync, openSync, rmSync, writeFileSync, writeSync } from 'node:fs';
import { arch, cpus, loadavg, platform, release, totalmem } from 'node:os';
import { join } from 'node:path';
import { parseArgs } from 'node:util';
import { at, type Limit, type Row, shown, table } from './numbers.ts';
import { type Answer, type Input, Person, Server, sleep, type Watch } from './server.ts';

const { values: args } = parseArgs({
  options: {
    nbk: { type: 'string', default: 'nbk' }, folder: { type: 'string', default: 'store' }, out: { type: 'string', default: 'results' },
    cold: { type: 'boolean', default: false }, minutes: { type: 'string', default: '3' }, only: { type: 'string', default: '' },
  },
});
const PASSWORD = 'low tide at six';
/** How often something is done, and for how long at most. */
const TIMES = 200;
const PATIENCE = 8_000;

const server = new Server(args.nbk, args.folder);
const rows: Row[] = [];
const notes: string[] = [];
const say = (text: string) => console.log(`${new Date().toISOString().slice(11, 19)} ${text}`);

/** What opens something, to be tried again with nothing in memory. */
const opens: { row: Row; who: string; run: Measure['run'] }[] = [];

class Took {
  readonly ms: number;
  constructor(ms: number) { this.ms = ms; }
}

interface Measure {
  what: string;
  size: string;
  limit: Limit;
  who: Person;
  /** Gives how long it took, if that is not until it ends. As `Took` and not as
   * a number, or a step that counts something gives its count for a time. */
  run: (who: Person, n: number) => Promise<unknown>;
  times?: number;
  /** Also right after a start. */
  cold?: boolean;
}

const wanted = (what: string) => what.toLowerCase().includes(args.only.toLowerCase());
const named = (who: Person) => who.handle.replace(/^./, (c) => c.toUpperCase());

async function measure({ what, size, limit, who, run, times = TIMES, cold = false }: Measure): Promise<void> {
  if (!wanted(what)) return;
  const row: Row = { what, size, who: named(who), limit, times: [] };
  rows.push(row);
  try {
    // Once before, so that this is what comes after the first time.
    await run(who, 0);
    const began = performance.now();
    for (let n = 1; n <= times && (performance.now() - began < PATIENCE || n <= 3); n += 1) {
      const start = performance.now();
      const took = await run(who, n);
      row.times.push(took instanceof Took ? took.ms : performance.now() - start);
    }
    if (cold) opens.push({ row, who: who.handle, run });
  } catch (e) {
    row.failed = e instanceof Error ? e.message : String(e);
  }
  say(`${what} (${row.who}): ${row.failed ?? `${shown(at(row.times, 0.5))}, ${shown(at(row.times, 0.99))}`}`);
}

/** Forgets what the system keeps of files, so that the disk has to be read. */
function forget(): void {
  if (platform() === 'linux') execFileSync('sudo', ['sh', '-c', 'sync; echo 3 > /proc/sys/vm/drop_caches']);
  if (platform() === 'darwin') execFileSync('sudo', ['purge']);
}

/** How long the disk takes to be sure of 4 KB. No change can be faster. Whatever
 * others have written goes to the disk first: a store that was just unpacked is
 * several GB on their way, and then one flush waits for some of that. */
function flush(when: string): void {
  execFileSync('sync');
  const path = join(args.folder, 'flushed');
  const file = openSync(path, 'w');
  const times = Array.from({ length: 200 }, () => {
    const start = performance.now();
    writeSync(file, Buffer.alloc(4096, 1));
    fsyncSync(file);
    return performance.now() - start;
  });
  closeSync(file);
  rmSync(path);
  notes.push(`One flush of 4 KB takes ${shown(at(times, 0.5))}, the slowest 1% ${shown(at(times, 0.99))}, ${when}. No change can be faster.`);
}

const refOf = (it: Answer): string => it.ref as string;
const isAbout = (ref: string) => (event: Answer) => event.type === 'changed' && event.it.ref === ref;
let unique = 0;
/** A request ID, to take back what was done with it. */
const request = () => `speed-${process.pid}-${(unique += 1)}`;

// ---- what is there

const LARGE = {
  files: 'one folder', nodes: 'many folders', table: 'many rows', channel: 'a long talk', calendar: 'many events', inbox: 'much mail', code: 'much code',
} as const;
type Large = Record<keyof typeof LARGE, string>;

async function find(dana: Person): Promise<Large> {
  const { items } = await dana.ask('list', { ref: '/large', limit: 1000 });
  const ref = (name: string) => refOf(items.find((one: Answer) => one.name === name) ?? {});
  return Object.fromEntries(Object.entries(LARGE).map(([id, name]) => [id, ref(name)])) as Large;
}

/** How many of something there are, in words. */
const many = (count: number, what: string) => `${count.toLocaleString('en')} ${what}`;

async function counts(dana: Person, large: Large): Promise<Record<keyof Large, string>> {
  const tally = async (ref: string, kind: string) => {
    const [all] = await dana.ask('tally', { ref, query: { kind, limit: 0 } });
    return (all?.count ?? 0) as number;
  };
  const { reply } = await dana.ask('call', { ref: large.code, action: 'commits', input: { limit: 1 } });
  const newest = String(reply?.rows?.[0]?.commit?.title ?? '');
  return {
    files: many(await dana.all('list', { ref: large.files, limit: 1000 }), 'files'),
    nodes: 'everything',
    table: many(await tally(large.table, 'row'), 'rows'),
    channel: many(await tally(large.channel, 'message'), 'messages'),
    calendar: many(await tally(large.calendar, 'event'), 'events'),
    inbox: many(await tally(large.inbox, 'message'), 'letters'),
    code: many(Number(/\d+$/.exec(newest)?.[0] ?? 0), 'commits'),
  };
}

// ---- opening things

const there = (field: string) => ({ field, is: 'there', value: null });
const look = (ref: string, input: Input = {}) => ['call', { ref, action: 'look', input }] as const;

/** The first question, whose answer decides what a folder shows, and the rest. */
async function openFolder(who: Person, ref: string): Promise<void> {
  const [, page] = await who.screen([
    ['get', { ref }], ['list', { ref }], ['get_access', { ref }], ['activity', { under: ref, limit: 20 }], ['here', { ref }],
  ]);
  // What each row says is going on.
  const open = page.items.filter((one: Answer) => one.level !== null && one.kind !== 'folder').slice(0, 300);
  await who.screen(open.flatMap((one: Answer) => [['get_status', { ref: one.ref }], ...(one.kind === 'file' ? [['here', { ref: one.ref }]] : [])]));
}

async function openings(who: Person, large: Large, size: Record<keyof Large, string>): Promise<void> {
  const open = (what: string, size: string, run: Measure['run'], more: Partial<Measure> = {}) => measure({ what, size, limit: 'open', who, run, cold: true, ...more });

  await open('Start the web app', 'all of it', async (me) => {
    await me.screen([['me'], ['users'], ['kinds'], ['find', { kind: 'inbox' }], ['find', { kind: 'channel' }], ['find', { kind: 'direct' }]]);
  });
  await open('Open a folder, first page as a list', size.files, (me) => me.ask('list', { ref: large.files }));
  await open('Open a folder, everything on its screen', size.files, (me) => openFolder(me, large.files));
  await open('Scroll a folder to its end', size.files, (me) => me.all('list', { ref: large.files }), { times: 5, cold: false });
  await open('Sort a folder by date', size.files, async (me) => {
    // The app brings all of it and sorts it there.
    const all: Answer[] = [];
    await me.all('list', { ref: large.files, limit: 1000 }, (page) => all.push(...page.items));
    all.sort((a, b) => b.changed - a.changed);
  }, { times: 5 });
  await open('Open what was shared with me', 'as many as there are', (me) => me.ask('shared', {}));
  await open('Open the notices', 'the newest 100', (me) => me.screen([['notices', { limit: 100 }], ['get_notice_settings']]));
  await open('Open the activity of everything', 'the newest 30', (me) => me.ask('activity', { limit: 30 }));

  const month = (ahead: number) => {
    const day = new Date();
    return new Date(Date.UTC(day.getUTCFullYear(), day.getUTCMonth() + ahead, 1)).toISOString().slice(0, 10);
  };
  await open('Open the calendar at this week', size.calendar, async (me) => {
    const { items } = await me.ask('find', { shape: 'events' });
    const ours = items.filter((one: Answer) => one.kind === 'calendar');
    await me.screen(ours.map((one: Answer) => look(one.ref, { from: month(0), to: month(1), zone: 'Europe/Berlin' })));
  });
  await open('Open the inbox', size.inbox, async (me) => {
    const { items } = await me.ask('find', { kind: 'inbox' });
    await me.screen(items.flatMap(({ ref }: Answer) => [
      ['query', { ref, query: { kind: 'folder', limit: 500 } }],
      ['query', { ref, query: { kind: 'identity', limit: 50 } }],
      ['query', { ref, query: { kind: 'thread', only: [there('inbox')], sort: [{ field: 'inbox', down: true }], limit: 60 } }],
      ['get_status', { ref }],
    ]));
  });
  await open('Open a table, first rows', size.table, async (me) => {
    const { ref } = { ref: large.table };
    await me.screen([
      ['query', { ref, query: { kind: 'field', limit: 1000 } }], ['query', { ref, query: { kind: 'view', limit: 1000 } }],
      ['query', { ref, query: { kind: 'my_view', limit: 1000 } }], look(ref, { limit: 1 }), look(ref, { limit: 100 }),
    ]);
  });
  await open('Open a table, until every row can be reached', size.table, (me) => me.ask(...look(large.table, { order: true })), { times: 30, cold: false });
  await open('Sort a table by a formula', size.table, (me) => me.ask(...look(large.table, { sort: [{ field: 'cost', down: true }], limit: 100 })), { times: 10, cold: false });
  await open('Search in a table', size.table, (me) => me.ask(...look(large.table, { search: 'harbor', limit: 100 })), { times: 10, cold: false });
  await open('Open a channel at its end', size.channel, async (me) => {
    const ref = large.channel;
    const { items: [last] } = await me.ask('query', { ref, query: { kind: 'message', limit: 1, sort: [{ field: 'line', down: true }], only: [there('line')] } });
    const block = Math.floor(last.fields.line / 50);
    const part = (field: string, of: number) => [{ field, is: 'at_least', value: of * 50 }, { field, is: 'below', value: (of + 1) * 50 }];
    await me.screen([block - 1, block].flatMap((of) => [
      ['query', { ref, query: { kind: 'message', limit: 50, sort: [{ field: 'line' }], only: part('line', of) } }],
      ['query', { ref, query: { kind: 'reaction', limit: 1000, sort: [{ field: 'n' }], only: part('n', of) } }],
    ] as const).concat([['get_status', { ref }] as never, ['get_access', { ref }] as never]));
  });

  const code = large.code;
  const ask = (action: string, input: Input = {}, ref = code) => ['call', { ref, action, input }] as const;
  await open('Open a repository', size.code, (me) => me.screen([ask('branches', { limit: 50 }), ['list', { ref: `${code}/main` }], ask('commits', { from: ['main'], limit: 1 }), ask('last_changes', { at: 'main' })]), { times: 50 });
  await open('Open the commits of a repository', size.code, (me) => me.ask(...ask('commits', { from: ['main'], limit: 50 })), { times: 50, cold: false });
  await open('Open a file in a repository', size.code, (me) => me.ask('read', { ref: `${code}/main/dir1/sub1/file1.rs` }), { times: 50, cold: false });
}

/** What somebody from outside sees, who was given one folder. Almost everything
 * that happens is none of their business, and has to be passed over. */
async function outside(noor: Person): Promise<void> {
  const open = (what: string, size: string, run: Measure['run'], more: Partial<Measure> = {}) => measure({ what, size, limit: 'open', who: noor, run, cold: true, times: 20, ...more });
  await open('Start the web app', 'all of it', (me) => me.screen([['me'], ['users'], ['kinds'], ['find', { kind: 'inbox' }], ['find', { kind: 'channel' }], ['find', { kind: 'direct' }]]));
  await open('Open what was shared with me', 'one folder', (me) => me.ask('shared', {}));
  await open('Open the activity of everything', 'the newest 30', (me) => me.ask('activity', { limit: 30 }));
  await open('Open the notices', 'the newest 100', (me) => me.ask('notices', { limit: 100 }));
  const { last } = await noor.ask('changes', {});
  await open('A device was away for 1,000 changes', 'nothing of it is for them', (me) => me.ask('changes', { after: last - 1000, limit: 500 }), { cold: false });
  await open('Find every file', 'one page', (me) => me.ask('find', { kind: 'file' }), { cold: false, times: 3 });
}

// ---- searching

async function searching(dana: Person, vera: Person, abel: Person | undefined, closed: string): Promise<void> {
  const search = async (what: string, who: Person, text: string, size: string, cold = false) => {
    const { items } = await who.ask('search', { text, limit: 8 }).catch(() => ({ items: [] }));
    await measure({ what, size: `${size}, ${items.length === 8 ? '8 or more' : items.length} found`, limit: 'press', who, cold, run: (me) => me.ask('search', { text, limit: 8 }) });
  };
  for (const who of [dana, vera]) {
    await search('Search for a common word', who, 'harbor', 'in a third of the texts', true);
    await search('Search for two common words', who, 'harbor budget', 'both are everywhere');
    await search('Search for a rare word', who, closed, 'in a few of all things');
    await search('Search with a typing mistake', who, 'harbro', 'for harbor');
    await search('Search while typing', who, 'har', 'three letters');
    await measure({ what: 'Get names while typing', size: 'three letters', limit: 'press', who, run: (me) => me.ask('suggest', { text: 'har' }) });
  }
  if (!abel) return;
  const secret = `quozzle${Date.now().toString(36)}`;
  const { user } = await abel.ask('me');
  await abel.ask('create', { in: `node:${user.id}`, name: `${secret}.md`, text: `Nobody else can open ${secret}.` });
  for (let n = 0; n < 60 && (await abel.ask('search', { text: secret })).items.length === 0; n += 1) await sleep(500);
  for (const who of [dana, vera]) await search('Search for what only somebody else can open', who, secret, 'in a closed folder');
}

// ---- changing things

/** From the click until another browser has heard. */
async function heard(watch: Watch, is: (event: Answer) => boolean, act: () => Promise<unknown>): Promise<Took> {
  const start = performance.now();
  const there = watch.next(is);
  await Promise.all([act(), there]);
  return new Took((await there) - start);
}

async function changing(dana: Person, vera: Person, large: Large, size: Record<keyof Large, string>, listeners: string): Promise<void> {
  const change = (what: string, of: string, who: Person, run: Measure['run'], more: Partial<Measure> = {}) => measure({ what, size: of, limit: 'press', who, run, times: 100, ...more });
  const { items: [file] } = await dana.ask('list', { ref: large.files, limit: 1 });
  for (const [who, other] of [[dana, vera], [vera, dana]] as const) {
    const watch = await other.watch();
    const to = `${named(other)} listens${listeners}`;
    await change('Rename a file until somebody else hears', `${size.files}, ${to}`, who, (me) => heard(watch, isAbout(file.ref), () => me.ask('move', { ref: file.ref, name: `renamed ${request()}.md` })));
    await change('Send a message until somebody else hears', `${size.channel}, ${to}`, who, (me, n) => heard(watch, isAbout(large.channel), () => me.ask('call', { ref: large.channel, action: 'send', input: { text: `Is anybody there? ${n}` } })));
    watch.close();
    if (listeners) continue;
    await change('Make a file', size.files, who, (me) => me.ask('create', { in: large.files, name: `new ${request()}.md`, text: 'Something short.' }));
    await change('Write a file', size.files, who, (me, n) => me.ask('write', { ref: file.ref, text: `Something else ${n}.` }));
    const { items } = await who.ask('query', { ref: large.table, query: { kind: 'row', limit: 100 } });
    await change('Change a cell of a table', size.table, who, (me, n) => me.ask('call', { ref: large.table, action: 'change', input: { cells: [{ row: items[n % items.length].id, set: { hours: n } }] } }));
    await change('Add an event', size.calendar, who, (me, n) => me.ask('call', { ref: large.calendar, action: 'add', input: { title: `Lunch ${n}`, start: '2026-12-28T12:00', end: '2026-12-28T13:00', zone: 'Europe/Berlin' } }));
    const { items: talks } = await who.ask('query', { ref: large.inbox, query: { kind: 'thread', only: [there('inbox')], sort: [{ field: 'inbox', down: true }], limit: 100 } });
    await change('Archive a conversation', size.inbox, who, (me, n) => me.ask('call', { ref: large.inbox, action: n % 2 === 0 ? 'to_inbox' : 'archive', on: talks[n >> 1]?.id }));
  }
}

/** Everything in a folder, by looking into every folder in it. */
async function countAll(who: Person, top: string): Promise<number> {
  const waiting = [top];
  let [count, busy] = [0, 0];
  await new Promise<void>((done, wrong) => {
    const more = () => {
      if (waiting.length === 0 && busy === 0) return done();
      while (waiting.length > 0 && busy < 8) {
        busy += 1;
        const ref = waiting.pop() as string;
        who.all('list', { ref, limit: 500 }, ({ items }) => {
          for (const one of items) if (one.kind === 'folder' && one.level !== null) waiting.push(one.ref);
        }).then((found) => { count += found; busy -= 1; more(); }, wrong);
      }
    };
    more();
  });
  return count;
}

async function wholeFolders(dana: Person, vera: Person, large: Large): Promise<void> {
  const { items: areas } = await dana.ask('list', { ref: large.nodes, limit: 2 });
  const [area, other] = areas as [Answer, Answer];
  const began = performance.now();
  const inside = await countAll(dana, area.ref);
  const size = `${inside.toLocaleString('en')} things in it`;
  rows.push({ what: 'Look into every folder of a large one, as a device does', size, who: 'Dana', limit: 'open', times: [performance.now() - began] });
  say(`a large folder has ${size}`);

  const watch = await vera.watch();
  const undo = (id: string) => dana.ask('undo', { requests: [id] });
  const isAccess = (event: Answer) => event.type === 'access';
  const own = (what: string, run: Measure['run'], limit: Limit = 'press') => measure({ what, size, limit, who: dana, run, times: 20 });
  const give = () => dana.ask('share', { ref: area.ref, user: 'vera', level: 'read' });
  const take = () => dana.ask('unshare', { ref: area.ref, user: 'vera' });
  const timed = async (act: () => Promise<unknown>) => { const start = performance.now(); await act(); return new Took(performance.now() - start); };

  await own('Share a large folder', async () => { const took = await timed(give); await take(); return took; });
  await own('Share a large folder until the other one hears', async () => { const took = await heard(watch, isAccess, give); await take(); return took; });
  await own('The first look into a large folder after it was shared', async () => { await give(); const took = await timed(() => vera.ask('list', { ref: area.ref })); await take(); return took; });
  await own('Search right after a large folder was shared', async () => { await give(); const took = await timed(() => vera.ask('search', { text: 'harbor', limit: 8 })); await take(); return took; });
  await own('Take a large folder back', async () => { await give(); return timed(take); });
  await own('Take a large folder back until the other one hears', async () => { await give(); await sleep(50); return heard(watch, isAccess, take); });
  watch.close();

  await own('Move a large folder', async () => { const id = request(); const took = await timed(() => dana.ask('move', { ref: area.ref, to: other.ref, request: id })); await undo(id); return took; });
  await own('Take back the move of a large folder', async () => { const id = request(); await dana.ask('move', { ref: area.ref, to: other.ref, request: id }); return timed(() => undo(id)); });
  await own('Throw away a large folder', async () => { const id = request(); const took = await timed(() => dana.ask('trash', { ref: area.ref, request: id })); await undo(id); return took; });
  await own('Take a large folder out of the trash again', async () => { const id = request(); await dana.ask('trash', { ref: area.ref, request: id }); return timed(() => undo(id)); });
}

/** What a device asks the first time, and what one asks that was away. */
async function devices(who: Person, large: Large, size: Record<keyof Large, string>): Promise<void> {
  const { last } = await who.ask('changes', {});
  await measure({ what: 'A new device asks where to begin', size: 'everything', limit: 'open', who, run: async (me) => { await me.ask('changes', {}); await me.ask('me'); await me.ask('kinds'); await me.ask('shared', {}); } });
  await measure({ what: 'A device was away for 1,000 changes', size: '2 pages', limit: 'open', who, times: 20, run: async (me) => { let after = last - 1000; for (let page = await me.ask('changes', { after, limit: 500 }); ; page = await me.ask('changes', { after, limit: 500 })) { after = page.last; if (!page.more) return; } } });
  await measure({
    what: 'A new device gets a whole channel', size: size.channel, limit: 'open', who, times: 3,
    run: async (me) => { let after = 0; for (;;) { const page = await me.ask('record_changes', { ref: large.channel, after, limit: 1000 }); if (!page.more) return; after = page.last ?? page.rev; } },
  });
}

// ---- fifty people

async function crowd(people: Person[], large: Large, minutes: number): Promise<void> {
  if (people.length === 0 || !wanted('fifty')) return;
  const size = `${people.length} people for ${minutes} minutes`;
  const kinds = new Map<string, Row>();
  const watches = await Promise.all(people.map((me) => me.watch()));
  const before = server.memory();
  const until = performance.now() + minutes * 60_000;
  const wrong = new Map<string, number>();
  let done = 0;
  await Promise.all(people.map(async (me, who) => {
    const chance = dice(who + 1);
    const { items: mine } = await me.ask('shared', {});
    let folder = refOf(mine.find((one: Answer) => one.kind === 'folder') ?? { ref: large.files });
    let files: string[] = [];
    const does: [string, Limit, () => Promise<unknown>][] = [
      ['open a folder', 'open', async () => {
        const { items } = await me.ask('list', { ref: folder });
        await me.screen([['get_access', { ref: folder }], ['activity', { under: folder, limit: 20 }]]);
        files = items.filter((one: Answer) => one.kind === 'file').map(refOf);
        const folders = items.filter((one: Answer) => one.kind === 'folder' && one.level !== null).map(refOf);
        folder = folders[Math.floor(chance() * folders.length)] ?? refOf(mine[Math.floor(chance() * mine.length)] ?? { ref: folder });
        // A channel is no folder to go on from.
        if (mine.some((one: Answer) => one.ref === folder && one.kind !== 'folder')) folder = refOf(mine.find((one: Answer) => one.kind === 'folder'));
      }],
      ['read a file', 'press', async () => { const file = files[Math.floor(chance() * files.length)]; if (file) await me.ask('read', { ref: file }); }],
      ['search', 'press', () => me.ask('search', { text: ['harbor', 'budget meeting', 'inv', 'suppiler'][Math.floor(chance() * 4)], limit: 8 })],
      ['open the channel', 'open', () => me.ask('query', { ref: large.channel, query: { kind: 'message', limit: 50, sort: [{ field: 'line', down: true }], only: [there('line')] } })],
      ['send a message', 'press', () => me.ask('call', { ref: large.channel, action: 'send', input: { text: `Number ${(done += 1)} from ${me.handle}` } })],
      ['look at the table', 'open', () => me.ask(...look(large.table, { limit: 100 }))],
      ['look at the notices', 'press', () => me.ask('notices', { limit: 100 })],
    ];
    const often = [0, 0, 0, 1, 1, 1, 2, 2, 3, 3, 4, 5, 6];
    while (performance.now() < until) {
      // Three times as fast as people do it.
      await sleep(chance() * 3000);
      const [name, limit, act] = does[often[Math.floor(chance() * often.length)] as number] as (typeof does)[number];
      const row = kinds.get(name) ?? { what: `Fifty people: ${name}`, size, who: 'All of them', limit, times: [] };
      kinds.set(name, row);
      const start = performance.now();
      try {
        await act();
        row.times.push(performance.now() - start);
      } catch (e) {
        const why = `${name}: ${(e instanceof Error ? e.message : String(e)).slice(0, 200)}`;
        wrong.set(why, (wrong.get(why) ?? 0) + 1);
      }
    }
  }));
  rows.push(...kinds.values());
  const total = [...kinds.values()].reduce((sum, row) => sum + row.times.length, 0);
  notes.push(`${size}: ${total.toLocaleString('en')} things were done, and ${watches.reduce((sum, one) => sum + one.heard, 0).toLocaleString('en')} times a browser heard of something. Memory went from ${before} to ${server.memory()} MB.`);
  for (const [why, times] of [...wrong].slice(0, 10)) notes.push(`Went wrong ${times} times: ${why}`);
  for (const one of watches) one.close();
}

/** Chance that is the same every time. */
function dice(seed: number): () => number {
  let at = seed * 2_654_435_761;
  return () => { at = (at * 1_664_525 + 1_013_904_223) % 4_294_967_296; return at / 4_294_967_296; };
}

// ---- all of it

async function starting(): Promise<void> {
  const start: Row = { what: 'Start the server until it answers', size: 'everything', who: '', limit: 'open', times: [] };
  rows.push(start);
  if (args.cold) {
    forget();
    start.first = await server.start();
    await server.stop();
  }
  for (let n = 0; n < 3; n += 1) {
    start.times.push(await server.start());
    if (n === 0) {
      const seconds = await server.rest();
      notes.push(`After the first start it was busy by itself for ${seconds} s. Making the search index is part of that, if the program is newer than the store.`);
    }
    if (n < 2) await server.stop();
  }
  say(`started in ${start.times.map(shown).join(', ')}`);
}

/** Each opening once more, right after a start and with nothing in memory. */
async function again(): Promise<void> {
  if (!args.cold) return;
  for (const { row, who, run } of opens) {
    const first: number[] = [];
    for (let n = 0; n < 3; n += 1) {
      await server.stop();
      forget();
      await server.start();
      const me = await Person.enter(server, who, PASSWORD);
      const start = performance.now();
      await run(me, 0);
      first.push(performance.now() - start);
    }
    row.first = at(first, 0.5) ?? 0;
    say(`${row.what} (${row.who}), the first time: ${shown(row.first)}`);
  }
}

async function main(): Promise<void> {
  mkdirSync(args.out, { recursive: true });
  const machine = `${platform()} ${release()} ${arch()}, ${cpus().length} × ${cpus()[0]?.model ?? 'unknown'}, ${Math.round(totalmem() / 2 ** 30)} GB`;
  const load = loadavg()[0]?.toFixed(1);
  notes.push(`Machine: ${machine}. Load at the start: ${load}.`);
  flush('before anything else');
  await starting();
  notes.push(`Memory after the start: ${server.memory()} MB.`);
  const enter = (handle: string) => Person.enter(server, handle, PASSWORD);
  const [dana, vera] = [await enter('dana'), await enter('vera')];
  const { items: users } = await dana.ask('users', { limit: 1000 });
  const known = ['dana', 'sam', 'lee', 'mika', 'ines', 'jo', 'noor', 'vera'];
  const people: Person[] = [];
  for (const user of users.filter((one: Answer) => !one.avatar && !known.includes(one.handle))) people.push(await enter(user.handle));
  const large = await find(dana);
  const size = await counts(dana, large);
  say(JSON.stringify(size));

  for (const who of [dana, vera]) await openings(who, large, size);
  await outside(await enter('noor'));
  // A word from the name of something Vera cannot open.
  const { items: [area] } = await dana.ask('list', { ref: large.nodes, limit: 1 });
  await searching(dana, vera, people[0], String(area.name).split(' ')[1] ?? 'nothing');
  for (const who of [dana, vera]) await devices(who, large, size);
  flush('right before things were changed');
  await changing(dana, vera, large, size, '');
  const listening = await Promise.all(people.map((me) => me.watch()));
  if (listening.length > 0) await changing(dana, vera, large, size, `, and ${listening.length} more`);
  for (const one of listening) one.close();
  await wholeFolders(dana, vera, large);
  notes.push(`Memory after all of that, by one person at a time: ${server.memory()} MB.`);
  await crowd(people, large, Number(args.minutes));
  await again();
  await server.stop();
}

let failed: unknown;
try {
  await main();
} catch (e) {
  failed = e;
  notes.push(`**It stopped early:** ${e instanceof Error ? e.message : String(e)}`);
} finally {
  await server.stop();
}
if (server.trouble.length > 0) notes.push(`The server said on the side: ${server.trouble.slice(0, 5).join(' / ')}`);
const text = `${notes.map((note) => `- ${note}`).join('\n')}\n\n${table(rows)}\n`;
writeFileSync(join(args.out, 'speed.md'), text);
writeFileSync(join(args.out, 'speed.json'), JSON.stringify({ notes, rows }, undefined, 1));
console.log(text);
if (failed) throw failed;
if (rows.some((row) => row.failed !== undefined)) process.exitCode = 1;
