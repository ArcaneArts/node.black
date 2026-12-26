// The vaults of the made-up organization, for trying the screens without a server.
// The driver is played by a few lines. Everything about encryption is the real
// thing, because it happens in the browser.

import type { Change, Manifest, NodeRecord } from '@node-black/client';
import { type Acting, type PlayedDriver, Problem, type Seed, type World } from '@node-black/client/stand-in';
import { type Entry, hiddenIn, join, type Seen, split } from '../src/entries.ts';
import manifest from './manifest.json' with { type: 'json' };

type Fields = Record<string, unknown>;
const text = (value: unknown): string => (typeof value === 'string' ? value : '');
const record = (kind: string, id: string, fields: Fields): NodeRecord => ({ kind, id, fields: fields as NodeRecord['fields'] });

const DAY = 86_400_000;
const ENTRIES: readonly Entry[] = [
  { sort: 'login', title: 'Harbor office', user: 'crew@tidewater.example', addresses: ['https://harbor.example/crew', 'https://tides.example'], password: 'correct-horse-battery-staple', totp: 'JBSWY3DPEHPK3PXP', notes: 'Ask for Noor if the gate is closed.', fields: [{ name: 'Berth', value: '12', hidden: false }, { name: 'Gate', value: '4071', hidden: true }] },
  { sort: 'login', title: 'Bank of the bay', user: 'dana', addresses: ['https://bank.example'], password: 'k!7Tq-eW2pXm.9sLh_4r' },
  { sort: 'login', title: 'Weather stations', section: 'Boats', user: 'tidewater', password: 'x' },
  { sort: 'login', title: 'A site with a name that goes on for so long that nobody would ever type it by hand into any list', user: 'somebody.with.a.very.long.address@a-long-subdomain.harbor-association.example', password: 'y' },
  { sort: 'passkey', title: 'Boat register', user: 'sam', passkey: { site: 'register.example', rpId: 'register.example', userName: 'sam', keyValue: 'MIGHAgEAMBMGByqGSM49AgEG' } },
  { sort: 'note', title: 'Alarm of the boathouse', section: 'Boats', notes: 'The panel is behind the oars. Thirty seconds.' },
  { sort: 'variable', title: 'DATABASE_URL', section: 'Booking service', value: 'postgres://harbor:tide@db.example/boats' },
  { sort: 'variable', title: 'PORT', section: 'Booking service', value: '4747' },
  { sort: 'variable', title: 'MAIL_KEY', section: 'Booking service', value: 'mk_live_51' },
];
const SERVER: readonly Entry[] = [
  { sort: 'variable', title: 'DATABASE_URL', value: 'postgres://harbor:tide@db.example/boats?sslmode=require' }, { sort: 'variable', title: 'EMPTY', value: '' }, { sort: 'variable', title: 'LOG_LEVEL', value: 'info' }, { sort: 'variable', title: 'PORT', value: '4747' },
];

/** `proved` is when whoever is there last showed who they are. */
const play = (proved: () => number | undefined, clock: () => number): PlayedDriver => ({
  manifest: manifest as unknown as Manifest,
  create: ({ input }, cx) => {
    const sealed = input.sealed === true;
    const about = record('about', 'about', { sealed, asks: input.ask !== false, within: Number(input.within ?? 60), ...(sealed && { gen: 1, people: input.people }) });
    return { changes: [{ put: about }, ...(sealed ? [{ put: record('holder', cx.me, { user: cx.me, key: input.key, box: input.box, gen: 1 }) }] : [])] };
  },
  act: ({ action, on, input }, { records, me, now, newId }: Acting) => {
    const all = (kind: string) => records.filter((one) => one.kind === kind);
    const about = all('about')[0]!;
    const sealed = about.fields.sealed === true;
    const within = Number(about.fields.within) * 1000;
    const since = proved();
    const isThem = since !== undefined && clock() - since <= within;
    const prove = (): never => { throw new Problem({ error: 'prove' }, undefined, true); };
    if (about.fields.asks !== false && !isThem) prove();
    const conflict = (what: string): never => { throw new Problem({ error: 'conflict', what, current: null }); };
    const partsOf = (one: NodeRecord) => ({ show: one.fields.show, hide: one.fields.hide });
    const saved = (id: string, parts: { show: unknown; hide: unknown }, before?: NodeRecord): Change[] => [
      ...(before ? [{ put: record('past', `${id}-${text(before.fields.stamp)}`, { ...before.fields, entry: id }) }] : []),
      { put: record('entry', id, { ...parts, stamp: newId(), changed: now, made: before?.fields.made ?? now, by: me, ...(sealed && { gen: about.fields.gen }) }) },
    ];
    const seen = (one: NodeRecord) => ({ id: one.id, show: one.fields.show, stamp: one.fields.stamp, made: one.fields.made, changed: one.fields.changed, by: one.fields.by, earlier: all('past').filter((past) => past.fields.entry === one.id).length });
    const whole = (one: NodeRecord): Entry => join(one.fields.show as unknown as Seen, one.fields.hide as never);
    const add = (entries: readonly Entry[]) => {
      const asks = about.fields.asks === false && entries.some((one) => one.sort !== 'variable');
      if (asks && !isThem) prove();
      return { changes: [...entries.flatMap((one) => saved(newId(), split(one))), ...(asks ? [{ put: { ...about, fields: { ...about.fields, asks: true } } }] : [])], said: 'added something' };
    };
    const patch = (fields: Fields): Change => ({ put: { ...about, fields: { ...about.fields, ...fields } as NodeRecord['fields'] } });
    const holder = (user: string) => all('holder').find((one) => one.id === user);
    switch (action) {
      case 'open': {
        const holders = all('holder');
        const mine = holder(me);
        const keys = sealed && {
          gen: about.fields.gen, people: about.fields.people, me: mine ? { key: mine.fields.key, box: mine.fields.box ?? null, gen: mine.fields.gen ?? null } : null,
          holders: holders.map((one) => ({ user: one.id, key: one.fields.key, gen: one.fields.box ? one.fields.gen : null, had: one.fields.gen ?? null })), links: all('link').map((one) => one.fields),
          file: about.fields.file_key ? { key: about.fields.file_key, box: about.fields.file_box } : null,
        };
        return { reply: { sealed, asks: about.fields.asks !== false, within: within / 1000, left: about.fields.asks === false ? null : Math.max(0, (since ?? 0) + within - clock()), entries: all('entry').map(seen), ...(keys && { keys }) } };
      }
      case 'reveal': {
        const from = input.past ? all('past').find((one) => one.id === input.past)! : on!;
        if (sealed) return { reply: { hide: from.fields.hide, gen: from.fields.gen } };
        if (input.field === 'all') return { reply: { entry: whole(from) } };
        if (input.field === 'code') return { reply: { value: String(Math.floor(clock() / 30_000) * 7919 % 1_000_000).padStart(6, '0'), left: 30_000 - (clock() % 30_000), every: 30_000 } };
        return { reply: { value: hiddenIn(from.fields.hide as never, text(input.field)) } };
      }
      case 'past': return { reply: { versions: all('past').filter((one) => one.fields.entry === on!.id).toReversed().map((one) => ({ ...seen(one), id: one.id })) } };
      case 'export': {
        const some = all('entry').filter((one) => !input.entries || (input.entries as string[]).includes(one.id));
        return { reply: { entries: some.map((one) => (sealed ? { id: one.id, ...partsOf(one) } : { id: one.id, entry: whole(one) })) } };
      }
      case 'add': return add([input as unknown as Entry]);
      case 'add_all': return add(input.entries as Entry[]);
      case 'change': {
        const { seen: stamp, ...changes } = input;
        if (stamp && stamp !== on!.fields.stamp) conflict('this entry');
        return { changes: saved(on!.id, split({ ...whole(on!), ...Object.fromEntries(Object.entries(changes).map(([name, value]) => [name, value ?? undefined])) } as Entry), on), said: 'changed something' };
      }
      case 'write': {
        if (input.gen !== about.fields.gen) conflict('the key of this vault');
        return { changes: (input.entries as { id: string; show: string; hide: string; seen?: string }[]).flatMap((one) => { const before = all('entry').find((it) => it.id === one.id); if ((before?.fields.stamp ?? undefined) !== one.seen) conflict('this entry'); return saved(one.id, { show: one.show, hide: one.hide }, before); }), said: 'changed something' };
      }
      case 'remove': return { changes: [on!.id, ...((input.also as string[] | undefined) ?? [])].map((id): Change => ({ remove: { kind: 'entry', id } })), said: 'removed something' };
      case 'rules': return { changes: [patch({ ...(input.within ? { within: input.within } : {}), ...(input.ask ? { asks: true } : {}) })], said: 'changed how it asks' };
      case 'knock': return { changes: [{ put: record('holder', me, { user: me, key: input.key, ...(input.box ? { box: input.box, gen: input.gen } : {}) }) }], said: 'asked to be let in' };
      case 'let_in': return { changes: [{ put: record('holder', text(input.user), { user: input.user, key: input.key, box: input.box, gen: input.gen }) }, patch({ people: input.people })], said: 'let somebody in' };
      case 'keep_file': return { changes: [patch({ file_key: input.key, file_box: input.box, people: input.people })], said: 'made a file that opens it' };
      case 'turn': {
        const boxes = input.boxes as Record<string, string>;
        const gen = Number(input.gen) + 1;
        return { changes: [...all('holder').map((one): Change => (boxes[one.id] ? { put: { ...one, fields: { ...one.fields, box: boxes[one.id]!, gen } } } : { remove: { kind: 'holder', id: one.id } })), { put: record('link', `g${gen}`, { gen, link: input.link }) }, patch({ gen, people: input.people, ...(input.file_box ? { file_box: input.file_box } : {}) })], said: 'changed its key' };
      }
      default: return {};
    }
  },
});

/** Adds three vaults: one with a bit of everything, one with only variables that
 * does not ask, and one that is empty. */
export const withVaults = (now: number, proved: () => number | undefined = () => undefined, clock: () => number = () => Date.now()) => (world: World): World => {
  const about = (fields: Fields) => record('about', 'about', { sealed: false, asks: true, within: 60, ...fields });
  const entry = (one: Entry, i: number) => record('entry', `e${i + 1}`, { ...split(one), stamp: `s${i}`, made: now - (40 + i) * DAY, changed: now - (i + 1) * DAY, by: i % 2 ? 'dana' : 'sam' });
  const old = record('past', 'e1-old', { ...split({ ...ENTRIES[0]!, password: 'the-old-one', title: 'Harbor' }), entry: 'e1', stamp: 'old', changed: now - 30 * DAY, by: 'dana' });
  const nodes: Seed[] = [
    { id: 'vault', name: 'Team', kind: 'vault', parent: 'projects', by: 'dana', at: now - DAY, records: [about({}), ...ENTRIES.map(entry), old] },
    { id: 'server-vault', name: 'Booking server', kind: 'vault', parent: 'projects', by: 'sam', at: now - 2 * DAY, records: [about({ asks: false }), ...SERVER.map(entry)] },
    { id: 'empty-vault', name: 'New vault', kind: 'vault', parent: 'projects', by: 'sam', at: now - 2 * DAY, records: [about({ within: 300 })] },
  ];
  return { ...world, nodes: [...world.nodes, ...nodes], drivers: [...world.drivers, play(proved, clock)] };
};
