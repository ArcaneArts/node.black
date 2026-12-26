// Plays the server in memory, for tests and until there is one to talk to. It
// follows the same rules for access, names and revisions as `nbk-core`. What it
// leaves out says so with "unsupported".

import { openedIn, type PlayedConnection } from './accounts.ts';
import type { Access, Answer, BackupPlace, CallNow, Change, Connection, Entry, Event, Happened, Has, Input, Kind, Level, Look, Manifest, NodeRecord, Notice, NoticeSettings, OpenLink, OpId, Present, Said, Share, Thread, What, Who, Wrong } from '../generated.ts';
import { isRef, nodeOf, partOf, refInto, refOf, refToRecord } from '../refs.ts';
import { Problem, type RunOptions, Unreachable, type Wire } from '../wire.ts';
import { find, tally } from './query.ts';
import { type Findable, search } from './search.ts';

/** Some bytes of a text. They may begin or end in the middle of a letter. */
function partAddress(text: string, from: number, to: number | undefined): string {
  const bytes = new TextEncoder().encode(text).subarray(from, to);
  return `data:application/octet-stream,${Array.from(bytes, (byte) => `%${byte.toString(16).padStart(2, '0')}`).join('')}`;
}

/** What the driver of files says about a log, see `drivers/files/src/log.rs`. */
function logBelow(path: string, text: string): string | undefined {
  const long = (part: string) => new TextEncoder().encode(part).length;
  if (path === 'log.json') return JSON.stringify({ bytes: long(text), done: true, packed: null, wrong: null });
  const found = /^log\/find(-exact)?\/(\d+)\/(\d+)\/(.+)$/.exec(path);
  if (!found) return undefined;
  const words = decodeURIComponent(found[4] ?? '');
  const as = (part: string) => (found[1] ? part : part.toLowerCase());
  const hits: number[] = [];
  let at = 0;
  for (const line of text.split('\n')) {
    const hit = as(line).indexOf(as(words));
    if (hit >= 0 && at >= Number(found[2]) && at < Number(found[3])) hits.push(at + long(line.slice(0, hit)));
    at += long(line) + 1;
  }
  return JSON.stringify({ hits, looked: Number(found[3]) });
}

const RANK: Record<Level, number> = { read: 1, write: 2, admin: 3 };

export interface Seed {
  id: string;
  name: string;
  kind: string;
  parent: string | null;
  by?: string | undefined;
  at?: number | undefined;
  /** When it was made, if that was long before it last changed. */
  made?: number | undefined;
  bytes?: number | undefined;
  text?: string | undefined;
  /** What a search finds in a file that is no text, such as a PDF. A form feed
   * starts a new page, and the line after it is what that is called. */
  scraped?: string | undefined;
  /** Where a browser finds its contents. */
  picture?: string | undefined;
  shares?: Record<string, Share> | undefined;
  limited?: boolean | undefined;
  /** Nobody signs in to this avatar, so the Admins of its folder look after it. */
  free?: boolean | undefined;
  /** Since when it is the person who signs in to it now. */
  came?: number | undefined;
  /** What people call a user. The name of the node is their handle. */
  called?: string | undefined;
  status?: Answer<'get_status'> | undefined;
  records?: readonly NodeRecord[] | undefined;
  /** Records of a personal type, by the user they belong to. */
  personal?: Readonly<Record<string, readonly NodeRecord[]>> | undefined;
  settings?: unknown;
  quota?: number | undefined;
  /** What its driver lists in it and does not store as nodes, such as the files
   * of a repository: a path, and the text of that file. */
  lists?: Readonly<Record<string, string>> | undefined;
  /** Every earlier version, oldest first. The last is what it is now. */
  versions?: readonly { by: string; at: number; said: string; text?: string; picture?: string; bytes?: number }[] | undefined;
}

/** What the action of a driver gets to work with. */
export interface Acting {
  node: string;
  me: string;
  now: number;
  /** What everybody sees, and of the personal types only this person's. */
  records: readonly NodeRecord[];
  /** What it says, for a kind that is one text. */
  text: string | undefined;
  newId: () => string;
}
/** A driver, played by a few lines of TypeScript. */
export interface PlayedDriver {
  manifest: Manifest;
  /** Returns what should change, like a real one. */
  act?: (does: { action: string; on: NodeRecord | undefined; input: Record<string, unknown>; /** The path of something it lists. */ at?: string }, cx: Acting) => { changes?: readonly Change[]; text?: string; said?: string; values?: Record<string, unknown>; reply?: unknown };
  /** What is in a new node, from what its kind asks for. */
  create?: (made: { kind: string; input: Record<string, unknown> }, cx: Acting) => { changes?: readonly Change[] };
  /** How a node is doing, for whoever asks, such as how much they have not
   * read. Without it a node says what its seed says. */
  status?: (cx: Acting) => Answer<'get_status'>;
  /** The ID of what was uploaded and is listed below its node under a path. */
  blobAt?: (path: string, cx: Acting) => string | undefined;
  /** The text of something below its node, such as a file in a repository. */
  read?: (path: string, cx: Acting) => string | undefined;
}

export interface World {
  nodes: readonly Seed[];
  drivers: readonly PlayedDriver[];
  /** More lines for the activity list. */
  happened?: readonly { on: string; who: string; through?: string; at: number; said: string }[];
  threads?: readonly { on: string; id: string; place?: unknown; rev?: number; remarks: readonly { who: string; at: number; text: string }[] }[];
  here?: readonly { on: string; who: string; place?: unknown }[];
  notices?: readonly { to: string; what: Notice['what']; on?: string; /** Which part of it: `#event/call`. */ about?: string; /** For one in a node that is closed to them, the kind that is. */ kind?: string; who?: string; at: number; said: string; times?: number; seen?: boolean; /** Which sentence of its driver it is. */ id?: string; /** What came with it, as text. */ file?: string }[];
  /** What acts as somebody: AIs, scripts and devices. */
  connections?: readonly PlayedConnection[];
  /** Makes what is in a node when somebody first looks, for very large ones. */
  inside?: (id: string) => readonly Seed[] | undefined;
}

interface Version {
  rev: number;
  by: string;
  at: number;
  text: string | undefined;
  picture: string | undefined;
  bytes: number | undefined;
}
interface Node {
  id: string;
  name: string;
  kind: string;
  parent: string | null;
  made: number;
  changed: number;
  by: string;
  rev: number;
  inside: number;
  shares: Map<string, Share>;
  limited: boolean;
  free: boolean;
  came?: number | undefined;
  off?: boolean;
  /** Was removed. History still says their name. */
  gone?: boolean;
  called: string | undefined;
  link: string | undefined;
  look?: Look | undefined;
  trashed: { by: string; at: number } | undefined;
  records: Map<string, NodeRecord>;
  /** The same for what only one person sees, by user. */
  own: Map<string, Map<string, NodeRecord>>;
  versions: Version[];
  scraped: string | undefined;
  settings: unknown;
  lists: Readonly<Record<string, string>> | undefined;
  quota: number | null;
  status: Answer<'get_status'>;
}

export interface StandIn extends Wire {
  /** Pulls the plug, or puts it back. */
  plug(on: boolean): void;
  /** Every answer takes this long from now on, in ms. */
  slow(by: number): void;
  /** Says that searching has not read everything yet, or that it has. */
  behind(on: boolean): void;
  /** Looks through somebody else's eyes from now on. */
  as(user: string): void;
  /** Does something as somebody else, as if from another computer. */
  other<O extends OpId>(user: string, op: O, input: Input<O>): Promise<Answer<O>>;
  /** How many times each operation was asked for. */
  readonly asked: ReadonlyMap<OpId, number>;
}

const fail = (wrong: Wrong): never => {
  throw new Problem(wrong);
};
const names = new Intl.Collator('en', { numeric: true, sensitivity: 'base' });
const nameKey = (name: string) => name.normalize('NFD').toLowerCase().toUpperCase().toLowerCase().normalize('NFC');
const PAGE = 1000;
/** Markdown without its marks, near enough. */
const plain = (text: string) => text.replace(/^---\n[^]*?\n---\n/, '').replace(/\]\([^)]*\)/g, '').replace(/^\s*(?:#+|[-*]|\d+\.|>)\s+(?:\[[ x]\]\s*)?/gm, '').replace(/[*_`~[\]|]/g, '').replace(/\s+/g, ' ').trim();
/** What the driver of notes says about one. */
const noted = (text: string) => ({ text: plain(text), facts: { tag: [...text.matchAll(/(?<=^|\s)#([\p{L}\p{N}-]+)/gu)].map(([, tag = '']) => tag), done: !/^\s*[-*] \[ \]/m.test(text) } });
/** The types of record with words that a search finds. */
const FOUND: ReadonlySet<string> = new Set(['message', 'event', 'row']);

export function play(world: World, options: { me: string; now?: () => number; wait?: number } ): StandIn {
  const now = options.now ?? Date.now;
  let me = options.me;
  let plugged = true;
  const nodes = new Map<string, Node>();
  const children = new Map<string, string[]>();
  const kinds = new Map<string, { kind: Kind; driver: PlayedDriver }>();
  for (const driver of world.drivers) for (const kind of driver.manifest.kinds) kinds.set(kind.id, { kind, driver });
  const threads = new Map<string, Thread[]>();
  const log: { it: Happened; request: string | undefined; undo: (() => void) | undefined; touches: string; who: string; own?: boolean; since?: { who: string; at: number } | null }[] = [];
  const answered = new Map<string, unknown>();
  const notices: (Notice & { to: string })[] = [];
  /** What came with a notice, by its ID. */
  const brought = new Map<string, string>();
  const present = new Map<string, Present[]>();
  const calls = new Map<string, CallNow>();
  const watchers = new Set<{ who: () => string; on: readonly string[]; hear: (event: Event) => void }>();
  const onlineTells = new Set<() => void>();
  /** Servers in the network at home that an Admin allowed. */
  let allowed: string[] = [];
  /** When the last backup was made. */
  let backed = now() - 25 * 60_000;
  /** Where backups go. */
  const folderHere = { way: 'folder', server: null, user: null, region: null, server_key: null, keeps_all: false } as const;
  let copies: BackupPlace[] = [
    { ...folderHere, path: '/mnt/copies/tidewater', folder: '/mnt/copies/tidewater', same_disk: false, every: 60, good: backed, states: 41, failing: null },
    {
      way: 's3', path: 's3://s3.example.org/tidewater/backup', server: 'https://s3.example.org', folder: 'tidewater/backup', user: 'TIDE4WATER', region: 'eu-north-1', server_key: null, same_disk: false, keeps_all: true,
      every: 60, good: backed, states: 212, failing: null,
    },
    {
      way: 'sftp', path: 'sftp://dana@box.example.org/~/tidewater', server: 'box.example.org', folder: 'tidewater', user: 'dana', region: null, server_key: 'SHA256:wM8Qk2vV1hK0n3p5r7t9xAzCeGiKmOqSuWyBdFhJlNo', same_disk: false, keeps_all: false,
      every: 1440, good: now() - 9 * 86_400_000, states: 6, failing: { since: now() - 8 * 86_400_000, why: 'sftp://dana@box.example.org/~/tidewater: the server does not answer' },
    },
  ];
  /** Places that were removed a moment ago, whose passwords it still knows. */
  const gone = new Set<string>();
  const backups = () => {
    const top = [...nodes.values()].find((one) => one.parent === null && one.kind === 'folder') as Node;
    if (reach(top.id, caller) < 3) fail({ error: 'no_access', needs: 'admin' });
    return { key_saved: false, key_at: '/srv/tidewater/key', key_apart: false, encrypting: false, troubles: [], places: copies };
  };
  const settings = new Map<string, NoticeSettings>();
  /** What each of them chose for themselves, and when. */
  const choices = new Map<string, Map<string, { value: unknown; at: number }>>();
  /** What an Admin chose for everybody. */
  let defaults: Record<string, unknown> = {};
  const chosenBy = (who: string) => Object.fromEntries([...(choices.get(who) ?? [])].flatMap(([name, { value }]) => (value === null ? [] : [[name, value]])));
  const listens = (who: string): NoticeSettings => settings.get(who) ?? { hours: [], zone: zoneOf(who).zone, until: null, nodes: [] };
  /** The time zones people chose. The others follow their device. */
  const zones = new Map<string, string>();
  const zoneOf = (who: string) => ({ zone: zones.get(who) ?? Intl.DateTimeFormat().resolvedOptions().timeZone, zone_chosen: zones.has(who) });
  const askedAccess = new Map<string, Access['asked']>();
  const connections = (world.connections ?? []).map((one) => ({ ...one }));
  /** Through which connection a change was made, by its number. */
  const through = new Map<number, string>();
  const asked = new Map<OpId, number>();
  let reading = false;
  /** What each person opened, the last one first. */
  const opened = new Map<string, string[]>();
  let change = 0;
  let made = 0;
  let caller = me;

  /** Where the words are that a comment is about. The real server finds them
   * again after they were changed as well. */
  const passageOf = (node: Node, place: unknown): Thread['passage'] => {
    const { quote, from } = (place ?? {}) as { quote?: unknown; from?: unknown };
    if (typeof quote !== 'string') return null;
    const last = node.versions.at(-1);
    const text = (last?.text ?? '').replaceAll('\r\n', '\n');
    const near = typeof from === 'number' ? from : 0;
    let at = -1;
    for (let i = text.indexOf(quote); i >= 0; i = text.indexOf(quote, i + 1)) if (at < 0 || Math.abs(i - near) < Math.abs(at - near)) at = i;
    const line = (end: number) => text.slice(0, end).split('\n').length;
    return { quote, rev: last?.rev ?? null, at: at < 0 ? null : { from: at, to: at + quote.length, line: line(at), to_line: line(at + quote.length), changed: false } };
  };

  const add = (seed: Seed): Node => {
    const at = seed.at ?? now();
    const versions = seed.versions?.map((one, i): Version => ({ rev: i + 1, by: one.by, at: one.at, text: one.text, picture: one.picture, bytes: one.bytes ?? seed.bytes }))
      ?? [{ rev: 1, by: seed.by ?? me, at, text: seed.text, picture: seed.picture, bytes: seed.bytes ?? (seed.text === undefined ? undefined : new TextEncoder().encode(seed.text).length) }];
    const node: Node = {
      id: seed.id, name: seed.name, kind: seed.kind, parent: seed.parent, made: seed.made ?? versions[0]?.at ?? at, changed: at, by: seed.by ?? me, rev: versions.length, inside: seed.records ? 1 : 0,
      shares: new Map(Object.entries(seed.shares ?? {})), limited: seed.limited ?? false, free: seed.free ?? false, called: seed.called, link: undefined, trashed: undefined,
      records: new Map((seed.records ?? []).map((one) => [`${one.kind}/${one.id}`, one])), own: new Map(Object.entries(seed.personal ?? {}).map(([user, all]) => [user, new Map(all.map((one) => [`${one.kind}/${one.id}`, one]))])), versions, scraped: seed.scraped, settings: seed.settings ?? {}, lists: seed.lists, quota: seed.quota ?? null, status: seed.status ?? { health: 'fine', stats: [] },
    };
    nodes.set(node.id, node);
    if (node.parent !== null) children.set(node.parent, [...(children.get(node.parent) ?? []), node.id]);
    seed.versions?.forEach((one, i) => {
      change += 1;
      log.push({ it: { change, ref: refOf(node.id), name: node.name, who: whoIs(one.by), at: one.at, what: i === 0 ? 'made' : 'contents', rev: i + 1, said: [{ id: 'seed', text: one.said, values: {}, holds: {} }], can_undo: false }, request: undefined, undo: undefined, touches: node.id, who: one.by });
    });
    return node;
  };
  const listOf = (id: string): string[] => {
    if (!children.has(id)) {
      children.set(id, []);
      // Straight in, since one list for each of 50,000 would take a while.
      const all = world.inside?.(id) ?? [];
      const ids: string[] = [];
      for (const one of all) {
        add({ ...one, parent: null });
        const node = nodes.get(one.id);
        if (node) node.parent = id;
        ids.push(one.id);
      }
      children.set(id, ids);
      sums.clear();
    }
    return children.get(id) ?? [];
  };

  // Who may do what, as in `Reach`.
  interface Reach { here: number; below: number; beside: number }
  const live = (share: Share | undefined) => (share && (share.until === null || now() < share.until) ? RANK[share.level] : 0);
  const chain = (id: string): Node[] => {
    const out: Node[] = [];
    for (let at = nodes.get(id); at; at = at.parent === null ? undefined : nodes.get(at.parent)) out.unshift(at);
    return out;
  };
  const holds = (node: Node) => node.kind === 'folder' || node.kind === 'user';
  const reach = (id: string, user: string): number => {
    let above: Reach = { here: 0, below: 0, beside: 0 };
    for (const node of chain(id)) {
      let from = Math.max(above.below, holds(node) ? 0 : above.beside);
      if (node.kind === 'user') from = node.id === user ? 3 : 0;
      else if (node.limited) from = from === 3 ? 3 : 0;
      const share = node.shares.get(user);
      const given = live(share);
      const beside = share?.only_here ? given : 0;
      const below = share?.only_here ? from : Math.max(from, given);
      above = { below, beside, here: Math.max(below, beside) };
    }
    return above.here;
  };
  const levelOf = (id: string, user = caller): Level | null => ([null, 'read', 'write', 'admin'] as const)[reach(id, user)] ?? null;
  /** Its name can be seen by whoever can open the folder it is in. */
  const seen = (node: Node, user = caller): boolean => levelOf(node.id, user) !== null || (node.parent !== null && levelOf(node.parent, user) !== null);

  /** The node a target leads to or into, and the path of what its driver lists. */
  const aim = (target: string): { node: Node; into: string } => {
    let node: Node | undefined;
    let into = '';
    if (target.startsWith('/')) {
      node = [...nodes.values()].find((one) => one.parent === null && one.kind === 'folder');
      const names = target.split('/').filter(Boolean);
      for (const [i, name] of names.entries()) {
        if (node?.lists) {
          into = names.slice(i).join('/');
          break;
        }
        const key = nameKey(name);
        node = node && listOf(node.id).map((id) => nodes.get(id)).find((one) => one && !one.trashed && nameKey(one.name) === key);
      }
    } else {
      node = nodes.get(nodeOf(target));
      const part = partOf(target);
      if (part.kind === 'path') into = part.path;
    }
    // A driver that is played with `read` says itself what it has.
    const reads = node !== undefined && (kinds.get(node.kind)?.driver.read !== undefined || (node.kind === 'file' && /^log(?:\.json$|\/)/.test(into)));
    if (!node || !seen(node) || (into && !reads && !(node.lists && Object.keys(node.lists).some((path) => path === into || path.startsWith(`${into}/`))))) return fail({ error: 'not_found', what: target });
    return { node, into };
  };
  const find1 = (target: string): Node => {
    const { node } = aim(target);
    return node.gone ? fail({ error: 'not_found', what: target }) : node;
  };
  const need = (target: string, level: Level): Node => {
    const node = find1(target);
    if (reach(node.id, caller) < RANK[level]) fail({ error: 'no_access', needs: level });
    return node;
  };

  /** To put something in it. In the trash it can only be looked at. */
  const usable = (target: string): Node => {
    const node = need(target, 'write');
    for (let one: Node | undefined = node; one; one = one.parent ? nodes.get(one.parent) : undefined) if (one.trashed) return fail({ error: 'refused', why: `${one.name} is in the trash` });
    return node;
  };

  const userName = (id: string) => {
    const node = nodes.get(id);
    return { id, name: node?.called ?? node?.name ?? id };
  };
  function whoIs(id: string, through?: string): Who {
    return { user: userName(id), through: through ? { id: through, name: through } : null, really: null };
  }
  const crumb = (node: Node) => ({ ref: refOf(node.id), name: node.name });
  // Both are thrown away with every change.
  const sums = new Map<string, number>();
  const orders = new Map<string, Node[]>();
  const totals = (node: Node): number => {
    const had = sums.get(node.id);
    if (had !== undefined) return had;
    const sum = (node.versions.at(-1)?.bytes ?? 0) + (children.get(node.id) ?? []).reduce((all, id) => all + (nodes.has(id) ? totals(nodes.get(id) as Node) : 0), 0);
    sums.set(node.id, sum);
    return sum;
  };
  const inOrder = (id: string): Node[] => {
    const all = orders.get(id) ?? sorted(listOf(id).flatMap((one) => nodes.get(one) ?? []).filter((one) => !one.trashed));
    orders.set(id, all);
    return all;
  };
  /** A conversation has the names of the others for whoever cannot see its folder. */
  const calledFor = (node: Node, user: string): string => {
    if (!kinds.get(node.kind)?.kind.tucked || (node.parent !== null && levelOf(node.parent, user) !== null)) return node.name;
    const owner = chain(node.id).findLast((one) => one.kind === 'user')?.id;
    const others = [...new Set([...node.shares.keys(), ...(owner ? [owner] : [])])].filter((id) => id !== user).map((id) => nodes.get(id)?.called ?? id);
    return others.sort().join(', ') || node.name;
  };
  const entryOf = (node: Node, user = caller): Entry & { total: number | null } => {
    const level = levelOf(node.id, user);
    const way = chain(node.id).slice(0, -1);
    const from = way.findIndex((one) => levelOf(one.id, user) !== null);
    const empty = { rev: null, inside: null, bytes: null, hash: null, made: null, changed: null, changed_by: null, link: null, look: null, filled: null, trashed: null, total: null, away: null };
    const base = { ref: refOf(node.id), name: node.name, kind: node.kind, holds_nodes: holds(node), level, above: from < 0 ? [] : way.slice(from).map(crumb), limited: node.limited, facts: {} };
    if (level === null) return { ...base, ...empty };
    return {
      ...base, name: calledFor(node, user), rev: node.rev, inside: node.records.size > 0 || node.inside > 0 ? node.inside : null, bytes: holds(node) ? null : (node.versions.at(-1)?.bytes ?? null), total: totals(node),
      hash: holds(node) || node.versions.at(-1)?.bytes === undefined ? null : `${node.id}-${node.versions.at(-1)?.rev}`,
      made: node.made, changed: node.changed, changed_by: whoIs(node.by), link: node.link ? refOf(node.link) : null, look: node.look ?? null, filled: holds(node) ? inOrder(node.id).length > 0 : null, trashed: node.trashed ? { by: whoIs(node.trashed.by), at: node.trashed.at } : null, away: null,
    };
  };

  /** Something a driver lists in a node. */
  const listed = (node: Node, path: string): Entry => {
    const entry = entryOf(node);
    if (entry.level === null) return fail({ error: 'no_access', needs: 'read' });
    const names = path.split('/');
    const text = node.lists?.[path];
    const up = names.slice(0, -1).map((name, i) => ({ ref: refInto(node.id, names.slice(0, i + 1).join('/')), name }));
    return { ...entry, look: null, filled: null, ref: refInto(node.id, path), name: names.at(-1) ?? '', kind: text === undefined ? 'folder' : 'file', above: [...entry.above, { ref: entry.ref, name: entry.name }, ...up], rev: null, inside: null, bytes: text === undefined ? null : new TextEncoder().encode(text).length };
  };
  const inLists = (node: Node, path: string): Entry[] => {
    const start = path && `${path}/`;
    return [...new Set(Object.keys(node.lists ?? {}).filter((one) => one.startsWith(start)).map((one) => start + one.slice(start.length).split('/')[0]))].map((one) => listed(node, one));
  };

  const tellAll = (event: Event, about: string, only?: string) => {
    for (const watcher of watchers) {
      if (only !== undefined && watcher.who() !== only) continue;
      const before = caller;
      caller = watcher.who();
      const node = nodes.get(about);
      const may = node ? levelOf(about) !== null || node.trashed !== undefined : true;
      const named = watcher.on.length === 0 || chain(about).some((one) => watcher.on.includes(one.id));
      caller = before;
      if (may && named && !(watcher.on.length === 0 && (event.type === 'here' || event.type === 'live'))) queueMicrotask(() => plugged && watcher.hear(event));
    }
  };
  let request: string | undefined;
  /** Writes down what was done, and tells whoever is watching. */
  const did = (node: Node, what: What, text: string, values: Record<string, unknown> = {}, undo?: () => void, ref: string = refOf(node.id), own = false) => {
    change += 1;
    sums.clear();
    orders.clear();
    if (what !== 'records') node.rev += 1;
    const at = now();
    for (const one of own ? [] : chain(node.id)) {
      one.changed = at;
      one.by = caller;
    }
    const said: Said = { id: what, text, values, holds: {} };
    const it: Happened = { change, ref: ref as Happened['ref'], name: node.name, who: whoIs(caller), at, what, rev: what === 'contents' || what === 'made' ? (node.versions.at(-1)?.rev ?? null) : null, said: [said], can_undo: undo !== undefined };
    log.push({ it, request, undo, touches: node.id, who: caller, own });
    tellAll({ type: 'changed', it, parent: node.parent }, node.id, own ? caller : undefined);
    // Also to whoever just lost it, so without a word about what it was.
    if (what === 'access') for (const watcher of watchers) queueMicrotask(() => plugged && watcher.hear({ type: 'access' }));
    return change;
  };
  /** The kind of node a notice is about, for the app that is about that kind. */
  const aboutKind = (one: Notice & { to: string }): string | null => {
    if (one.kind !== null) return one.kind;
    const node = one.ref === null ? undefined : nodes.get(nodeOf(one.ref));
    return node && one.what !== 'asked' && (one.what === 'driver' || reach(node.id, one.to) > 0) ? node.kind : null;
  };
  const tells = (one: Notice & { to: string }, unseen: boolean | undefined, of: string[] | null | undefined) => one.to === caller && !(unseen && one.seen) && (!of || of.includes(aboutKind(one) ?? ''));
  const tellSomebody = (to: string, what: Notice['what'], text: string, node: Node | undefined, times = 1) => {
    const had = notices.find((one) => !one.seen && one.to === to && one.what === what && one.ref === (node ? refOf(node.id) : null) && one.who?.user?.id === caller);
    if (had) {
      had.times += times;
      had.at = now();
      return;
    }
    const notice = { to, id: `n${(made += 1)}`, who: whoIs(caller), ref: node ? refOf(node.id) : null, name: node?.name ?? null, kind: null, what, said: { id: what, text, values: {}, holds: {} }, at: now(), times, seen: false, file: null, quiet: false };
    notices.unshift(notice);
    for (const watcher of watchers) if (watcher.who() === to && watcher.on.length === 0) queueMicrotask(() => plugged && watcher.hear({ type: 'notice', it: { ...notice, kind: aboutKind(notice) } }));
  };

  const checkName = (name: string) => {
    if (!name.trim()) fail({ error: 'bad_input', field: 'name', why: 'cannot be empty' });
    if (name.includes('/')) fail({ error: 'bad_input', field: 'name', why: 'cannot have a slash in it' });
    if (new TextEncoder().encode(name).length > 255) fail({ error: 'bad_input', field: 'name', why: 'is too long' });
  };
  const freeName = (folder: string, name: string, rename: boolean, except?: string): string => {
    const taken = (wish: string) => listOf(folder).some((id) => id !== except && !nodes.get(id)?.trashed && nameKey(nodes.get(id)?.name ?? '') === nameKey(wish));
    if (!taken(name)) return name;
    if (!rename) return fail({ error: 'taken', name });
    const dot = name.lastIndexOf('.');
    const [stem, end] = dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ''];
    for (let n = 2; ; n++) if (!taken(`${stem} ${n}${end}`)) return `${stem} ${n}${end}`;
  };
  const place = (node: Node, to: string | null) => {
    sums.clear();
    orders.clear();
    if (node.parent !== null) children.set(node.parent, listOf(node.parent).filter((id) => id !== node.id));
    node.parent = to;
    if (to !== null) children.set(to, [...listOf(to), node.id]);
  };

  const page = <T,>(all: readonly T[], after: string | null | undefined, limit: number | null | undefined) => {
    const from = after ? Number(after) : 0;
    const to = from + Math.min(limit ?? PAGE, PAGE);
    return { items: all.slice(from, to), next: to < all.length ? String(to) : null };
  };
  const readable = (under?: string | null) => {
    const top = under ? find1(under).id : undefined;
    return [...nodes.values()].filter((one) => !one.trashed && levelOf(one.id) !== null && (!top || chain(one.id).some((up) => up.id === top)));
  };
  const sorted = (all: Node[]) => all.sort((a, b) => names.compare(a.name, b.name));
  /** What each person used, the last one first: what they had open, and before
   * that what they changed. */
  const lately = (user: string): string[] => {
    const mine = [...nodes.values()].filter((one) => one.by === user && one.changed > now() - 60 * 86_400_000 && one.kind !== 'user').sort((a, b) => b.changed - a.changed);
    return [...new Set([...(opened.get(user) ?? []), ...mine.map((one) => one.id)])].slice(0, 30);
  };
  /** Everything with words in it that the caller can open. */
  function* findable(under?: string | null): Generator<Findable> {
    const top = under ? need(under, 'read').id : undefined;
    const str = (value: unknown) => (typeof value === 'string' ? value : '');
    for (const node of readable(under)) {
      const entry = entryOf(node);
      const above = entry.above.map((one) => one.name);
      const last = node.versions.at(-1);
      if (node.id !== top) yield { ref: entry.ref, entry, title: node.called ?? node.name, text: node.scraped ?? last?.text ?? '', when: null, changed: node.changed, by: userName(node.by), from: null, facts: {}, above, ...(node.kind === 'note' && noted(last?.text ?? '')) };
      const inside = [...above, node.name];
      for (const one of [...node.records.values(), ...(node.own.get(caller)?.values() ?? [])]) {
        if (!FOUND.has(one.kind) || one.fields.gone) continue;
        const { fields } = one;
        const from = str(fields.from);
        const words = str(fields.text) || str(fields.start);
        const title = str(fields.title) || str(fields.subject) || words.slice(0, 80);
        if (!title && !words) continue;
        const when = [fields.at, fields.start].find((each) => typeof each === 'number') as number | undefined;
        const has = [...(Array.isArray(fields.has) ? fields.has.map(String) : []), ...(Array.isArray(fields.files) && fields.files.length > 0 ? ['file'] : [])];
        yield { ref: refToRecord(node.id, one.kind, one.id), entry, title, text: words, when: when ?? null, changed: when ?? node.changed, by: nodes.has(from) ? userName(from) : null, from: from && !nodes.has(from) ? `${str(fields.name)} <${from}>`.trim() : null, facts: { ...fields, has }, above: inside };
      }
      for (const path of Object.keys(node.lists ?? {})) {
        const folders = path.split('/');
        const name = folders.pop() ?? '';
        if (folders[0] === 'main') yield { ref: refInto(node.id, path), entry, title: name, text: '', when: null, changed: 0, by: null, from: null, facts: {}, above: [...inside, ...folders] };
      }
      for (const thread of threads.get(node.id) ?? []) for (const one of thread.remarks) {
        yield { ref: refToRecord(node.id, '_talk', thread.id), entry, title: `Comment on ${node.name}`, untitled: true, text: one.text.replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1'), when: one.at, changed: one.at, by: one.who.user, from: null, facts: { comment: true }, above: inside };
      }
    }
  }
  const accessOf = (node: Node): Access => {
    const way = chain(node.id);
    const users = [...nodes.values()].filter((one) => one.kind === 'user');
    const share = (user: string, at: Node) => at.shares.get(user) ?? null;
    const out: Has[] = [];
    const keptOut: Has[] = [];
    for (const user of users) {
      const here = share(user.id, node);
      let above: Has['above'] = null;
      const personal = way.findLastIndex((one) => one.kind === 'user');
      for (const up of way.slice(Math.max(personal, 0), -1)) {
        const found = share(user.id, up);
        if (found && !(found.only_here && holds(node)) && (!above || RANK[found.level] >= RANK[above.share.level])) above = { share: found, from: levelOf(up.id) ? crumb(up) : null };
      }
      const connects = user.free ? [...user.shares].filter(([, one]) => one.level === 'admin').map(([id]) => userName(id)) : [];
      const has = { user: userName(user.id), owner: way.some((one) => one.id === user.id), here, above, connects };
      const level = levelOf(node.id, user.id);
      if (level) out.push({ ...has, level });
      else if (above && node.limited) keptOut.push({ ...has, level: above.share.level });
    }
    out.sort((a, b) => RANK[b.level] - RANK[a.level]);
    return { ref: refOf(node.id), rev: node.rev, users: out, limited: node.limited, kept_out: keptOut, asked: levelOf(node.id) === 'admin' ? (askedAccess.get(node.id) ?? []) : [], links: levelOf(node.id) === 'admin' ? openLinks.filter((one) => one.on && way.some((up) => refOf(up.id) === one.to?.ref)).map(({ on: _, ...one }) => one) : [] };
  };
  const openLinks: (OpenLink & { on: boolean })[] = [];
  const statuses = new Map<string, NonNullable<Answer<'me'>['user']['status']>>();
  /** What is connected to an avatar over MCP. There is one, or none. */
  const mcpOf = (user: string) => connections.find((one) => one.user === user && one.kind === 'mcp' && one.on);
  const userOf = (node: Node): Answer<'me'>['user'] => {
    const status = statuses.get(node.id);
    return {
      id: node.id, handle: node.name, name: node.called ?? node.name, person: !node.free, since: node.free ? null : (node.came ?? 0), mcp: mcpOf(node.id) !== undefined, state: node.gone ? 'gone' : node.off ? 'off' : node.free && !mcpOf(node.id) ? 'new' : 'on', picture: null, made: node.made,
      status: status && (status.until === null || now() < status.until) ? status : null, quiet: (listens(node.id).until ?? 0) > now(),
      connects: node.free ? [...node.shares].filter(([, share]) => share.level === 'admin').map(([id]) => userName(id)) : [],
    };
  };
  const peopleChanged = () => { for (const watcher of watchers) queueMicrotask(() => watcher.hear({ type: 'people' })); };
  const top = () => [...nodes.values()].find((one) => one.parent === null && one.kind === 'folder') as Node;

  const isPersonal = (node: Node, type: string) => kinds.get(node.kind)?.kind.records.some((one) => one.id === type && one.personal) ?? false;
  /** Where records of a type are. A personal type has a place for each user. */
  const recordsOf = (node: Node, type: string, user = caller): Map<string, NodeRecord> => {
    if (!isPersonal(node, type)) return node.records;
    const own = node.own.get(user) ?? new Map<string, NodeRecord>();
    node.own.set(user, own);
    return own;
  };
  const acting = (node: Node): Acting => ({ node: refOf(node.id), me: caller, now: now(), records: [...node.records.values(), ...(node.own.get(caller)?.values() ?? [])], text: node.versions.at(-1)?.text, newId: () => `r${(made += 1)}` });
  const apply = (node: Node, changes: readonly Change[]): (() => void) => {
    const who = caller;
    // What each of them replaces, so taking it back leaves everything else.
    const were: { type: string; key: string; had: NodeRecord | undefined }[] = [];
    const set = (type: string, key: string, to: NodeRecord | undefined) => {
      const into = recordsOf(node, type, who);
      if (to) into.set(key, to);
      else into.delete(key);
    };
    for (const one of changes) {
      const about = 'put' in one ? one.put : 'patch' in one ? one.patch : 'remove' in one ? one.remove : undefined;
      if (!about) continue;
      const key = `${about.kind}/${about.id}`;
      const had = recordsOf(node, about.kind, who).get(key);
      if ('patch' in one && !had) fail({ error: 'not_found', what: about.id });
      were.push({ type: about.kind, key, had });
      set(about.kind, key, 'put' in one ? one.put : 'patch' in one && had ? { ...had, fields: Object.fromEntries(Object.entries({ ...had.fields, ...one.patch.fields }).filter(([, value]) => value !== null)) } : undefined);
    }
    node.inside += 1;
    return () => {
      for (const { type, key, had } of were.toReversed()) set(type, key, had);
      node.inside += 1;
    };
  };
  const undoAll = (picked: typeof log, preview: boolean): Answer<'undo'> => {
    const out: Answer<'undo'> = { changes: [], by: [], skipped: [] };
    for (const one of picked.toSorted((a, b) => (b.it.change ?? 0) - (a.it.change ?? 0))) {
      const number = one.it.change ?? 0;
      const since = one.since !== undefined ? (one.since && { it: { who: whoIs(one.since.who), at: one.since.at } }) : log.find((later) => (later.it.change ?? 0) > number && later.touches === one.touches && !later.own && later.who !== one.who && later.it.what === one.it.what);
      const skip = (why: Answer<'undo'>['skipped'][number]['why']) => out.skipped.push({ change: number, ref: one.it.ref, name: one.it.name, why });
      if (since) skip({ why: 'changed_since', who: since.it.who, at: since.it.at });
      else if (!one.undo) skip({ why: 'cannot_be_undone' });
      else {
        out.changes.push(number);
        if (preview) continue;
        const { undo } = one;
        undo();
        one.undo = undefined;
        one.it.can_undo = false;
        const node = nodes.get(one.touches);
        // What a connection did never happened, so it is easy to put back.
        const back = one.since === undefined ? undefined : () => { one.undo = undo; one.it.can_undo = true; };
        if (node) out.by.push(did(node, one.it.what, 'undid a change', {}, back, refOf(node.id), one.own));
      }
    }
    return out;
  };

  const connectionOf = (one: PlayedConnection): Connection => ({ id: one.id, kind: one.kind, name: one.name, user: userName(one.user), made: one.made, made_by: userName(one.by), used: one.used, until: one.until ?? null, on: one.on, limits: { level: one.level, only: one.only } });
  /** Whoever may look after an avatar: whoever it is, and the Admins of its folder. */
  const looksAfter = (user: string): Node => {
    const node = nodes.get(user) ?? [...nodes.values()].find((one) => one.kind === 'user' && one.name === user);
    if (!node || node.kind !== 'user' || node.gone) return fail({ error: 'not_found', what: user });
    const users = node.parent;
    if (node.id !== caller && reach(node.id, caller) < 3 && (users === null || reach(users, caller) < 3)) return fail({ error: 'no_access', needs: 'admin' });
    return node;
  };
  /** Turning an avatar off, and letting somebody in, is for whoever manages all of them. */
  const managed = (user: string): Node => {
    const node = looksAfter(user);
    if (node.parent === null || reach(node.parent, caller) < 3) fail({ error: 'no_access', needs: 'admin' });
    return node;
  };
  const played = (id: string): PlayedConnection => {
    const one = connections.find((each) => each.id === id) ?? fail({ error: 'not_found', what: id });
    looksAfter(one.user);
    return one;
  };
  const crumbsOf = (id: string) => {
    const way = [...chain(id)];
    const from = way.findIndex((one) => levelOf(one.id) !== null);
    return from < 0 ? [] : way.slice(from).map(crumb);
  };

  /** Every operation it knows, by name. */
  /** What was uploaded and is mentioned by a record. */
  const blobs = new Map<string, { text: string; size: number; picture: string | undefined }>();
  const does: { [O in OpId]?: (input: Input<O>, options: RunOptions, bytes: { text: string; size: number; picture: string | undefined } | undefined) => Answer<O> } = {
    // Whoever sees a name in a list cannot ask about it if they may not open it.
    get: ({ ref }) => { const { node, into } = aim(ref); need(ref, 'read'); return into ? listed(node, into) : entryOf(node); },
    describe: ({ ref }) => {
      const node = need(ref, 'read');
      const kind = kinds.get(node.kind)?.kind ?? null;
      const level = RANK[levelOf(node.id) ?? 'read'];
      return { entry: entryOf(node), kind, operations: [], actions: (kind?.actions ?? []).filter((one) => RANK[one.needs] <= level).map((one) => one.id) };
    },
    list: ({ ref, after, limit }) => {
      const { node, into } = aim(ref);
      if (node.lists && levelOf(node.id)) return page(inLists(node, into), after, limit);
      const { items, next } = page(inOrder(need(ref, 'read').id), after, limit);
      return { items: items.map((one) => entryOf(one)), next };
    },
    find: ({ kind, shape, under, after, limit }) => page(sorted(readable(under).filter((one) => (!kind || one.kind === kind) && (!shape || kinds.get(one.kind)?.kind.provides.some((each) => each.shape === shape)))).map((one) => entryOf(one)), after, limit),
    search: (input) => ({ ...page(search(findable(input.under), input, now()), input.after, input.limit ?? 50), reading }),
    suggest: ({ text, what, under, kind, kinds: of, limit }) => {
      const like = text.trim().toLowerCase();
      const all = what ?? 'all';
      const offer = (one: Node, name: string, person: boolean): Answer<'suggest'> => {
        const at = like ? name.toLowerCase().search(new RegExp(`(?<![\\p{L}\\p{N}])${like.replace(/[^\p{L}\p{N} ]/gu, '\\$&')}`, 'u')) : 0;
        if (at < 0) return [];
        const { ref, above, look, filled } = entryOf(one);
        return [{ ref, name, look, filled, kind: person ? '' : one.kind, user: person ? userName(one.id) : null, above: person ? [] : above, marks: like ? [[at, at + like.length]] : [] }];
      };
      const people = all === 'all' || all === 'people' ? [...nodes.values()].filter((one) => one.kind === 'user').flatMap((one) => offer(one, one.called ?? one.name, true)) : [];
      const inTree = all === 'people' ? [] : readable(under).filter((one) => one.kind !== 'user' && (!kind || one.kind === kind) && (!of || of.includes(one.kind)) && (all !== 'folders' || holds(one))).flatMap((one) => offer(one, one.name, false));
      const last = lately(caller);
      const used = (one: Answer<'suggest'>[number]) => { const at = last.indexOf(nodeOf(one.ref)); return at < 0 ? last.length : at; };
      if (!like) return [...people, ...inTree].filter((one) => used(one) < last.length).sort((a, b) => used(a) - used(b)).slice(0, limit ?? 8);
      // Whatever starts with it comes first, then what was used last, then the
      // shorter name.
      const first = (one: Answer<'suggest'>[number]) => Math.min(1, one.marks[0]?.[0] ?? 0);
      return [...people, ...inTree].sort((a, b) => first(a) - first(b) || used(a) - used(b) || a.name.length - b.name.length).slice(0, limit ?? 8);
    },
    backlinks: ({ ref, after, limit }) => {
      const to = refOf(need(ref, 'read').id);
      return page(readable().filter((one) => refOf(one.id) !== to && (one.versions.at(-1)?.text ?? '').includes(`(${to})`)).sort((a, b) => b.changed - a.changed).map((one) => ({ ref: refOf(one.id), entry: entryOf(one) })), after, limit);
    },
    kinds: () => world.drivers.map((one) => one.manifest),
    create: ({ in: into, id, name, kind, text, rename, input }, _, bytes) => {
      const folder = usable(into);
      if (id && nodes.has(id)) fail({ error: 'refused', why: 'something else has this ID' });
      if (!holds(folder)) fail({ error: 'unsupported', what: `putting something in a ${folder.kind}` });
      checkName(name);
      const free = freeName(folder.id, name, rename ?? false);
      const ending = free.slice(free.lastIndexOf('.') + 1).toLowerCase();
      const node = add({ id: id ?? `made${(made += 1)}`, name: free, kind: kind ?? [...kinds.values()].find((one) => one.kind.extensions.includes(ending))?.kind.id ?? 'file', parent: folder.id, by: caller, at: now(), text: bytes?.text ?? text ?? undefined, bytes: bytes?.size, picture: bytes?.picture });
      node.rev = 0;
      apply(node, kinds.get(node.kind)?.driver.create?.({ kind: node.kind, input: input ?? {} }, acting(node)).changes ?? []);
      // As the real one says it: the thing is in the line itself, and never in the words.
      did(node, 'made', 'added it', {}, () => { node.trashed = { by: caller, at: now() }; });
      return { entry: entryOf(node), reply: null };
    },
    link: ({ to, in: into, name, rename }) => {
      const target = need(to, 'read');
      const folder = need(into, 'write');
      const node = add({ id: `made${(made += 1)}`, name: freeName(folder.id, name ?? target.name, rename ?? false), kind: 'link', parent: folder.id, by: caller, at: now() });
      node.link = target.id;
      did(node, 'made', 'added it');
      return entryOf(node);
    },
    move: ({ ref, to, name, base, rename }) => {
      const node = need(ref, 'write');
      if (node.parent === null || node.kind === 'user') fail({ error: 'refused', why: 'this cannot be moved or renamed here' });
      if (base !== undefined && base !== null && base !== node.rev) fail({ error: 'conflict', what: node.name, current: node.rev });
      const folder = to ? need(to, 'write') : (nodes.get(node.parent ?? '') as Node);
      if (chain(folder.id).some((one) => one.id === node.id)) fail({ error: 'refused', why: 'a folder cannot go inside itself' });
      if (!holds(folder)) fail({ error: 'refused', why: `${folder.name} is not a folder` });
      if (name) checkName(name);
      const next = freeName(folder.id, name ?? node.name, rename ?? false, node.id);
      const was = { name: node.name, parent: node.parent };
      node.name = next;
      if (folder.id !== node.parent) place(node, folder.id);
      did(node, 'place', folder.id === was.parent ? 'renamed it from {name}' : was.name === next ? 'moved it here' : 'moved it here, and renamed it', { name: was.name }, () => {
        node.name = was.name;
        if (was.parent !== node.parent) place(node, was.parent);
      });
      return entryOf(node);
    },
    customize: ({ ref, color, emoji, picture }) => {
      const node = need(ref, 'write');
      if (node.kind === 'user') fail({ error: 'refused', why: 'an avatar has a picture of its own. Change it with set_avatar' });
      const was = node.look;
      const next: Look = { color: null, emoji: null, picture: null, ...was };
      if (color) next.color = color.saturation > 0 ? color : null;
      if (typeof emoji === 'string') Object.assign(next, { emoji: emoji || null, ...(emoji && { picture: null }) });
      if (typeof picture === 'string') Object.assign(next, { picture: picture || null, ...(picture && { emoji: null }) });
      node.look = next.color || next.emoji || next.picture ? next : undefined;
      did(node, 'look', 'changed how it looks', {}, () => { node.look = was; });
      return entryOf(node);
    },
    trash: ({ ref, base }) => {
      const node = need(ref, 'write');
      if (base !== undefined && base !== null && base !== node.rev) fail({ error: 'conflict', what: node.name, current: node.rev });
      if (node.parent === null || node.kind === 'user') fail({ error: 'refused', why: 'this cannot go in the trash' });
      node.trashed = { by: caller, at: now() };
      did(node, 'trashed', 'put it in the trash', {}, () => { node.trashed = undefined; });
      return {};
    },
    list_trash: ({ kinds: of, after, limit }) => page([...nodes.values()].filter((one) => one.trashed && reach(one.id, caller) >= 2 && (!of || of.includes(one.kind))).sort((a, b) => (b.trashed?.at ?? 0) - (a.trashed?.at ?? 0)).map((one) => entryOf(one)), after, limit),
    restore: ({ ref, to }) => {
      const node = need(ref, 'write');
      if (to) place(node, need(to, 'write').id);
      node.name = freeName(node.parent ?? '', node.name, true, node.id);
      node.trashed = undefined;
      did(node, 'restored', 'took it out of the trash', {}, () => { node.trashed = { by: caller, at: now() }; });
      return entryOf(node);
    },
    delete: ({ ref }) => {
      const node = need(ref, 'admin');
      if (!node.trashed) fail({ error: 'refused', why: 'only what is in the trash can be deleted' });
      did(node, 'deleted', 'deleted {name}', { name: node.name });
      place(node, null);
      nodes.delete(node.id);
      return {};
    },
    get_settings: ({ ref }) => {
      const node = find1(ref);
      if (node.kind === 'user' && levelOf(node.id) === null) looksAfter(node.id);
      else need(ref, 'read');
      return { rev: node.rev, quota: node.quota, servers: node.parent === null && reach(node.id, caller) === 3 ? allowed : [], own: node.settings };
    },
    get_backups: backups,
    backup_now: () => {
      backed = now();
      copies = copies.map((one) => (one.failing ? one : { ...one, good: backed }));
      return {};
    },
    add_backup: ({ way, folder, server, user, password, key, region, server_key, every }) => {
      backups();
      // It tries the place first, as a real one does.
      if (way === 'folder' && !folder.startsWith('/')) fail({ error: 'bad_input', field: 'folder', why: 'has to be the whole path on the server, such as /mnt/copies' });
      const host = (server || `https://s3.${region ?? 'us-east-1'}.amazonaws.com`).replace(/^https?:\/\//, '');
      const path = way === 'folder' ? folder : way === 's3' ? `s3://${host}/${folder}` : `sftp://${user}@${host}/${folder.startsWith('/') ? folder.slice(1) : `~/${folder}`}`;
      const before = copies.find((one) => one.path === path);
      if (way !== 'folder' && !before && !gone.has(path) && !password && !key) fail({ error: 'bad_input', field: 'password', why: 'is missing' });
      if (password === 'wrong') fail({ error: 'bad_input', field: 'password', why: way === 's3' ? 'the secret does not belong to this key' : 'the server does not know this name and password, or this key' });
      if (host.startsWith('gone')) fail({ error: 'bad_input', field: 'server', why: 'does not answer' });
      const place: BackupPlace = {
        way, path, folder, server: way === 'folder' ? null : server ?? null, user: user ?? null, region: region ?? null, server_key: way === 'sftp' ? server_key || before?.server_key || 'SHA256:wM8Qk2vV1hK0n3p5r7t9xAzCeGiKmOqSuWyBdFhJlNo' : null,
        same_disk: way === 'folder' && !folder.startsWith('/mnt') && !folder.startsWith('/Volumes'), keeps_all: before?.keeps_all ?? false, every: every ?? 60, good: now(), states: before?.states ?? 1, failing: null,
      };
      copies = before ? copies.map((one) => (one === before ? place : one)) : [...copies, place];
      return backups();
    },
    remove_backup: ({ path }) => {
      backups();
      if (!copies.some((one) => one.path === path)) fail({ error: 'not_found', what: 'this place for backups' });
      copies = copies.filter((one) => one.path !== path);
      gone.add(path);
      return backups();
    },
    allow_servers: ({ servers }) => {
      const top = [...nodes.values()].find((one) => one.parent === null && one.kind === 'folder') as Node;
      if (reach(top.id, caller) < 3) fail({ error: 'no_access', needs: 'admin' });
      const was = allowed;
      allowed = servers;
      did(top, 'settings', 'changed which servers may be reached', {}, () => { allowed = was; });
      return { rev: top.rev, quota: top.quota, servers: allowed, own: top.settings };
    },
    set_settings: ({ ref, own }) => {
      const node = need(ref, 'admin');
      const was = node.settings;
      node.settings = own;
      did(node, 'settings', 'changed the settings', {}, () => { node.settings = was; });
      return { rev: node.rev, quota: node.quota, servers: node.parent === null ? allowed : [], own };
    },
    read: ({ ref, rev, from, to }) => {
      const node = need(ref, 'read');
      const { into } = aim(ref);
      const file = into ? node.lists?.[into] : undefined;
      if (file !== undefined) return { name: into.split('/').at(-1) ?? '', rev: 1, blob: { id: `${node.id}-${into}`, bytes: file.length }, bytes: file.length, text: file.slice(from ?? 0, to ?? undefined) };
      const played = into ? kinds.get(node.kind)?.driver.read?.(into, acting(node)) : undefined;
      if (played !== undefined) return { name: into.split('/').at(-1) ?? '', rev: null, blob: null, bytes: played.length, text: played };
      const log = into && node.kind === 'file' ? logBelow(into, node.versions.at(-1)?.text ?? '') : undefined;
      if (log !== undefined) return { name: into.split('/').at(-1) ?? '', rev: null, blob: null, bytes: log.length, text: log };
      if (into || (isRef(ref) && partOf(ref).kind === 'record')) fail({ error: 'unsupported', what: 'reading a part of something here' });
      const version = rev ? node.versions.findLast((one) => one.rev <= rev) : node.versions.at(-1);
      if (!version) return fail({ error: 'not_found', what: `revision ${rev} of ${node.name}` });
      const some = version.text?.slice(from ?? 0, to ?? undefined);
      return { name: node.name, rev: version.rev, blob: { id: `${node.id}-${version.rev}`, bytes: version.bytes ?? 0 }, bytes: version.bytes ?? null, text: some ?? null };
    },
    write: ({ ref, text, base, blob }, _, sent) => {
      const node = usable(ref);
      const latest = node.versions.at(-1);
      if (base !== undefined && base !== null && latest && latest.rev > base) fail({ error: 'conflict', what: node.name, current: latest.rev });
      const bytes = blob ? (blobs.get(blob) ?? fail({ error: 'bad_input', field: 'blob', why: 'upload it first' })) : sent;
      const next = bytes?.text ?? text ?? undefined;
      node.versions.push({ text: next, picture: bytes?.picture, bytes: bytes?.size ?? new TextEncoder().encode(next ?? '').length, rev: node.rev + 1, by: caller, at: now() });
      const mine = node.versions.length;
      did(node, 'contents', 'changed it', {}, () => {
        const before = node.versions[mine - 2];
        if (before) node.versions.push({ ...before, rev: (node.rev += 1), by: caller, at: now() });
      });
      return entryOf(node);
    },
    upload: (_, __, bytes) => {
      const id = `blob${(made += 1)}`;
      if (bytes) blobs.set(id, bytes);
      return { id, bytes: bytes?.size ?? 0 };
    },
    get_record: ({ ref }) => {
      const node = need(ref, 'read');
      const part = partOf(ref);
      const record = part.kind === 'record' ? recordsOf(node, part.type).get(`${part.type}/${part.id}`) : undefined;
      return record ? { record, rev: node.inside } : fail({ error: 'not_found', what: ref });
    },
    query: ({ ref, query }) => {
      const node = need(ref, 'read');
      return { ...find(query, recordsOf(node, query.kind ?? '').values()), rev: node.inside };
    },
    tally: ({ ref, query, by, sums }) => tally(query, recordsOf(need(ref, 'read'), query.kind ?? '').values(), by, sums ?? []),
    call: ({ ref, action, on, input, base }) => {
      const node = need(ref, 'read');
      const played = kinds.get(node.kind);
      const def = played?.kind.actions.find((one) => one.id === action);
      if (!played || !def) return fail({ error: 'not_found', what: `action ${action}` });
      if (reach(node.id, caller) < RANK[def.needs]) fail({ error: 'no_access', needs: def.needs });
      if (base !== undefined && base !== null && base !== node.inside) fail({ error: 'conflict', what: node.name, current: node.inside });
      const missing = def.input.find((one) => one.required && (input?.[one.id] ?? null) === null);
      if (missing) fail({ error: 'bad_input', field: missing.id, why: 'is required' });
      const record = on ? recordsOf(node, def.on ?? '').get(`${def.on}/${on}`) : undefined;
      if (on && !record) fail({ error: 'not_found', what: on });
      const out = played.driver.act?.({ action, on: record, input: input ?? {}, at: aim(ref).into }, acting(node)) ?? {};
      if (out.text !== undefined) {
        const before = node.versions.at(-1);
        node.versions.push({ rev: node.rev + 1, by: caller, at: now(), text: out.text, picture: undefined, bytes: new TextEncoder().encode(out.text).length });
        const change = did(node, 'contents', out.said ?? def.name.toLowerCase(), out.values, () => { if (before) node.versions.push({ ...before, rev: (node.rev += 1), by: caller, at: now() }); });
        return { reply: out.reply ?? null, rev: node.inside, change };
      }
      if (!out.changes?.length) return { reply: out.reply ?? null, rev: node.inside, change: null };
      const undo = apply(node, out.changes);
      // What is somebody's own is nobody else's news.
      const own = out.changes.every((one) => isPersonal(node, 'put' in one ? one.put.kind : 'patch' in one ? one.patch.kind : 'remove' in one ? one.remove.kind : ''));
      const number = did(node, 'records', out.said ?? def.name.toLowerCase(), out.values, def.undo === 'automatic' ? undo : undefined, on && def.on ? refToRecord(node.id, def.on, on) : refOf(node.id), own);
      return { reply: out.reply ?? null, rev: node.inside, change: number };
    },
    // One after the other. One request takes all of them back, as with a real one.
    // It knows nothing of `@name`, and one that fails leaves the ones before it.
    call_all: ({ ref, calls }, options, bytes) => {
      const all = calls.map(({ action, on, input }) => does.call!({ ref, action, on, input }, options, bytes));
      return { replies: all.map((one) => one.reply), rev: need(ref, 'read').inside, change: all.findLast((one) => one.change !== null)?.change ?? null };
    },
    merge: ({ ref, changes }) => {
      const node = need(ref, 'write');
      did(node, 'records', 'changed it', {}, apply(node, changes));
      return { rev: node.inside, replaced: [], kept: [] };
    },
    get_status: ({ ref }) => {
      const node = need(ref, 'read');
      return kinds.get(node.kind)?.driver.status?.(acting(node)) ?? node.status;
    },
    get_access: ({ ref }) => accessOf(need(ref, 'read')),
    share: ({ ref, user, level, only_here, until }) => {
      const node = need(ref, 'admin');
      const who = nodes.get(user) ?? [...nodes.values()].find((one) => one.kind === 'user' && one.name === user);
      if (!who || who.kind !== 'user') return fail({ error: 'not_found', what: user });
      const was = node.shares.get(who.id);
      node.shares.set(who.id, { level, only_here: only_here ?? false, until: until ?? null });
      if (reach(node.id, caller) < 3 && who.id === caller) {
        if (was) node.shares.set(who.id, was);
        fail({ error: 'refused', why: 'the last Admin of something cannot step down' });
      }
      askedAccess.set(node.id, (askedAccess.get(node.id) ?? []).filter((one) => one.user.id !== who.id));
      did(node, 'access', 'gave {user} access', { user: who.called ?? who.name }, () => (was ? node.shares.set(who.id, was) : node.shares.delete(who.id)));
      if (!was && !kinds.get(node.kind)?.kind.tucked) tellSomebody(who.id, 'shared', 'shared {name} with you'.replace('{name}', node.name), node);
      return accessOf(node);
    },
    unshare: ({ ref, user }) => {
      const node = need(ref, 'admin');
      const was = node.shares.get(user);
      if (!was) return accessOf(node);
      node.shares.delete(user);
      did(node, 'access', 'took back the access of {user}', { user: userName(user).name }, () => node.shares.set(user, was));
      return accessOf(node);
    },
    limit: ({ ref, on }) => {
      const node = need(ref, 'admin');
      if (!holds(node)) fail({ error: 'unsupported', what: `limiting a ${node.kind}` });
      node.limited = on;
      did(node, 'access', on ? 'limited {name} to its own list' : 'opened {name} to people from above', { name: node.name }, () => { node.limited = !on; });
      return accessOf(node);
    },
    make_link: ({ ref, name, until }) => {
      const node = need(ref, 'admin');
      const one = { id: `open${(made += 1)}`, name: name ?? 'A link', to: crumb(node), by: userName(caller), made: now(), used: null, until: until ?? null, on: true };
      openLinks.push(one);
      return { connection: { id: one.id, name: one.name, kind: 'link', user: one.by, made: one.made, made_by: one.by, used: null, until: one.until, on: true, limits: { level: 'read', only: [refOf(node.id)] } }, key: `link_${'7hQ2nVx9TzKp4WcR8sLb3YdMf6GjEa5U'}` };
    },
    end_link: ({ ref, id }) => {
      const node = need(ref, 'admin');
      const one = openLinks.find((each) => each.id === id && each.to?.ref === refOf(node.id));
      if (!one) return fail({ error: 'not_found', what: 'that link' });
      one.on = false;
      return {};
    },
    ask_access: ({ ref, level, message }) => {
      const node = find1(ref);
      const all = askedAccess.get(node.id) ?? [];
      const had = all.find((one) => one.user.id === caller);
      askedAccess.set(node.id, had ? all.map((one) => (one === had ? { ...one, times: one.times + 1, at: now() } : one)) : [...all, { user: userName(caller), level: level ?? 'read', message: message ?? '', at: now(), times: 1 }]);
      for (const user of nodes.values()) if (user.kind === 'user' && user.id !== caller && reach(node.id, user.id) === 3) tellSomebody(user.id, 'asked', `wants access to ${node.name}`, node);
      return {};
    },
    refuse_access: ({ ref, user }) => {
      const node = need(ref, 'admin');
      askedAccess.set(node.id, (askedAccess.get(node.id) ?? []).filter((one) => one.user.id !== user));
      return accessOf(node);
    },
    given: ({ user, after, limit }) => {
      const id = user ? ([...nodes.values()].find((one) => one.kind === 'user' && (one.id === user || one.name === user))?.id ?? fail({ error: 'not_found', what: `user ${user}` })) : caller;
      const all = [...nodes.values()].filter((one) => !one.trashed && !kinds.get(one.kind)?.kind.tucked && live(one.shares.get(id)) > 0 && levelOf(one.id) !== null);
      const way = (one: Node) => entryOf(one).above.map((up) => up.name).concat(one.name).join('/');
      return page(all.sort((a, b) => (way(a) < way(b) ? -1 : 1)).map((one) => ({ entry: entryOf(one), share: one.shares.get(id) as Share })), after, limit);
    },
    shared: ({ after, limit }) => page(sorted([...nodes.values()].filter((one) => !one.trashed && one.kind !== 'user' && !kinds.get(one.kind)?.kind.tucked && one.shares.has(caller) && levelOf(one.id) !== null && (one.parent === null || levelOf(one.parent) === null))).map((one) => entryOf(one)), after, limit),
    me: () => {
      const users = [...nodes.values()].find((one) => one.kind === 'folder' && listOf(one.id).some((id) => nodes.get(id)?.kind === 'user'));
      return { user: userOf(nodes.get(caller) as Node), through: null, really: null, top: crumb(top()), level: levelOf(top().id), users: refOf(users?.id ?? 'users'), unseen: notices.filter((one) => one.to === caller && !one.seen).length, ...zoneOf(caller), ssh: { port: 4722, fingerprint: 'SHA256:jT8GDMZybA61kbQadQhRvMy2iXW6rmYht1x7xMkqWDs', key: 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIArpYcwiQykRbGP6U4W4mYTlxO7Ns1Glr6jhit85WZmJ' } };
    },
    avatars: ({ text, gone, after, limit }) => page(sorted([...nodes.values()].filter((one) => one.kind === 'user' && (gone || !one.gone) && (!text || (one.called ?? one.name).toLowerCase().includes(text.toLowerCase())))).map(userOf), after, limit),
    history: ({ ref, after, limit }) => {
      const node = need(ref, 'read');
      const [first] = node.versions;
      // The seeds do not say who made each of 50,000 pictures.
      if (first && !log.some((one) => one.touches === node.id && one.it.what === 'made')) {
        log.unshift({ it: { change: 0, ref: refOf(node.id), name: node.name, who: whoIs(first.by), at: first.at, what: 'made', rev: first.rev, said: [{ id: 'seed', text: 'added it', values: {}, holds: {} }], can_undo: false }, request: undefined, undo: undefined, touches: node.id, who: first.by });
      }
      return page(log.filter((one) => !one.own && one.touches === node.id && (partOf(ref).kind === 'node' || one.it.ref === ref)).map((one) => one.it).toReversed(), after, limit);
    },
    activity: ({ under, user, after, limit, through: by }) => {
      const id = under ? find1(under).id : undefined;
      return page(log.filter((one) => !one.own && levelOf(one.touches) !== null && (!user || one.who === user) && (!by || through.get(one.it.change ?? -1) === by) && (!id || chain(one.touches).some((up) => up.id === id)))
        // Numbers are in the history of a node. This is only what was said.
        .map(({ it }) => ({ ...it, change: null, what: 'nothing' as const, rev: null, can_undo: false })).sort((a, b) => b.at - a.at), after, limit);
    },
    connections: ({ user }) => connections.filter((one) => !one.over && one.user === looksAfter(user ?? caller).id).map(connectionOf),
    connect: ({ name, kind, level, only, until, user }) => {
      const on = looksAfter(user ?? caller);
      if (kind === 'mcp' && (level || only)) fail({ error: 'bad_input', field: 'level', why: 'is only for a key. For less, make another avatar' });
      const one: PlayedConnection = { id: `with${(made += 1)}`, user: on.id, name, kind, by: caller, level: level ?? 'admin', only: only?.map((each) => find1(each).id) ?? null, made: now(), used: null, on: true, until: until ?? null };
      const before = kind === 'mcp' ? mcpOf(on.id) : undefined;
      if (before) before.on = false;
      connections.push(one);
      did(on, 'account', 'connected {name}', { name }, () => { one.on = false; });
      peopleChanged();
      return { connection: connectionOf(one), key: `nbk_${'4mT9wQzL7vXc2RkEo8JhYs5BnAf3UdPg'}` };
    },
    take_way_in: ({ user, way, to: other }) => {
      const from = looksAfter(user ?? caller);
      const to = other ? looksAfter(other) : undefined;
      const mcp = mcpOf(from.id);
      if (way === 'mcp' ? !mcp : from.free) fail({ error: 'refused', why: `${from.called ?? from.name} has no such way in` });
      if (to && (way === 'mcp' ? mcpOf(to.id) : !to.free)) fail({ error: 'refused', why: `${to.called ?? to.name} has one already. Take that off first` });
      if (way === 'mcp' && mcp) {
        const { over: _, ...same } = mcp;
        Object.assign(mcp, { on: false, over: true });
        if (to) connections.push({ ...same, id: `with${(made += 1)}`, user: to.id, by: caller, on: true, opened: {}, changed: [] });
      } else {
        for (const one of connections) if (one.user === from.id && (one.kind === 'device' || one.kind === 'browser')) one.on = false;
        from.free = true;
        if (to) {
          to.free = false;
          to.came = now();
          to.shares.clear();
          from.shares.set(to.id, { level: 'admin', only_here: false, until: null });
        }
      }
      did(from, 'account', way === 'mcp' ? 'took off what was connected over MCP' : 'took off what a person signs in with', {}, () => {});
      peopleChanged();
      return userOf(from);
    },
    add_ssh_key: ({ public_key, name, level, only, until, user }) => {
      const on = looksAfter(user ?? caller);
      const [kind, body, ...comment] = public_key.trim().split(' ');
      if (!/^(ssh-(ed25519|rsa)|ecdsa-sha2-)/.test(kind ?? '')) return fail({ error: 'bad_input', field: 'public_key', why: 'is not a kind of key that works here. `ssh-keygen -t ed25519` makes a good one' });
      if (!body) return fail({ error: 'bad_input', field: 'public_key', why: 'is not whole. Copy all of the line' });
      const one: PlayedConnection = { id: `with${(made += 1)}`, user: on.id, name: name || comment.join(' ') || 'SSH key', kind: 'key', by: caller, level: level ?? 'write', only: only?.map((each) => find1(each).id) ?? null, made: now(), used: null, on: true, until: until ?? null };
      connections.push(one);
      did(on, 'account', 'connected {name}', { name: one.name }, () => { one.on = false; });
      return connectionOf(one);
    },
    set_connection: ({ id, name, level, only, on }) => {
      const one = played(id);
      if (one.kind === 'mcp' && (level || only)) fail({ error: 'bad_input', field: 'level', why: 'is only for a key' });
      if (on && one.kind === 'mcp' && mcpOf(one.user) && mcpOf(one.user) !== one) fail({ error: 'refused', why: 'something else is connected over MCP, or this was taken off for good' });
      const was = { ...one };
      if (name) one.name = name;
      if (level) one.level = level;
      // Left out it stays as it is. The top is everything.
      if (only) one.only = only.some((each) => each === '/' || find1(each).parent === null) ? null : only.map((each) => find1(each).id);
      if (on !== undefined && on !== null) one.on = on;
      did(nodes.get(one.user) as Node, 'account', one.on === was.on ? 'changed what {name} may do' : one.on ? 'let {name} back in' : 'cut off {name}', { name: one.name }, () => Object.assign(one, was));
      return connectionOf(one);
    },
    opened_by: ({ user, through: by, since, after, limit }) => {
      const on = looksAfter(user ?? caller);
      const all = connections.filter((one) => one.user === on.id && (!by || one.id === by)).flatMap((one) => openedIn(one, now()).map((each) => ({
        at: each.last - 86_400_000, last: each.last, name: each.name, times: each.times, did: null, who: whoIs(one.user, one.kind === 'mcp' ? undefined : one.name),
        ref: refOf([...nodes.values()].find((node) => node.parent === each.in && node.name === each.name)?.id ?? each.in),
        ...(nodes.has(each.in) && { above: crumbsOf(each.in) }),
      }))).filter((one) => !since || one.last >= since).sort((a, b) => b.last - a.last);
      return page(all, after, limit);
    },
    add_avatar: ({ name, handle }) => {
      const folder = [...nodes.values()].find((one) => one.kind === 'folder' && listOf(one.id).some((id) => nodes.get(id)?.kind === 'user')) as Node;
      checkName(name);
      const free = freeName(folder.id, handle ?? name.toLowerCase().replace(/[^a-z0-9]+/g, '-'), false);
      const node = add({ id: `made${(made += 1)}`, name: free, called: name, kind: 'user', parent: folder.id, by: caller, at: now(), free: true, shares: { [caller]: { level: 'admin', only_here: false, until: null } } });
      did(node, 'made', 'made the avatar {name}', { name });
      return userOf(node);
    },
    remove_avatar: ({ user, to: other, preview }) => {
      const [node, to] = [looksAfter(user), looksAfter(other)];
      if (reach(top().id, caller) < 3) fail({ error: 'no_access', needs: 'admin' });
      if (node.id === caller) fail({ error: 'refused', why: 'somebody else has to remove you' });
      if (to.id === node.id || to.off) fail({ error: 'bad_input', field: 'to', why: 'choose another avatar, which can be used' });
      const inside = listOf(node.id).map((id) => nodes.get(id) as Node);
      const shared = [...nodes.values()].filter((one) => one.id !== node.id && one.shares.has(node.id));
      // Not at the top, and not in what belongs to somebody else.
      const ran = shared.filter((one) => one.parent !== null && one.shares.get(node.id)?.level === 'admin' && !chain(one.id).some((up) => up.kind === 'user'));
      const open = ran.filter((one) => reach(one.id, caller) > 0);
      const cut = connections.filter((one) => one.on && (one.user === node.id || one.by === node.id));
      const answer = {
        user: userName(node.id), to: userName(to.id), folder: null as Entry | null, things: inside.length, bytes: totals(node), admin_of: open.map(crumb), closed: ran.length - open.length, shares: shared.length, connections: cut.length,
        avatars: [...new Set(cut.map((one) => one.user))].filter((id) => id !== node.id).map(userName),
      };
      if (preview) return answer;
      const [parent, was] = [node.parent, shared.map((one) => new Map(one.shares))];
      const folder = inside.length === 0 ? undefined : add({ id: `made${(made += 1)}`, name: freeName(to.id, `From ${node.called ?? node.name}`, true), kind: 'folder', parent: to.id, by: caller, at: now(), limited: true });
      did(node, 'account', 'removed the avatar {name}', { name: node.called ?? node.name }, () => {
        node.gone = false;
        place(node, parent);
        for (const one of inside) place(one, node.id);
        if (folder) folder.trashed = { by: caller, at: now() };
        shared.forEach((one, i) => { one.shares = was[i] ?? one.shares; });
      });
      if (folder) for (const one of inside) place(one, folder.id);
      for (const one of shared) one.shares.delete(node.id);
      for (const one of ran) one.shares.set(to.id, { level: 'admin', only_here: false, until: null });
      // They stay off, also if this is undone.
      for (const one of cut) one.on = false;
      node.gone = true;
      place(node, null);
      return { ...answer, folder: folder ? entryOf(folder) : null };
    },
    invite: ({ user, days }) => ({ user: userOf(managed(user)), code: 'q7m2-hx9c-41vt-zr8k', until: now() + (days ?? 7) * 86_400_000 }),
    set_avatar: ({ user, name, handle, zone }) => {
      const node = nodes.get(user ?? caller) ?? fail({ error: 'not_found', what: 'this user' });
      if (node.id !== caller && levelOf(node.id) !== 'admin') fail({ error: 'no_access', needs: 'admin' });
      if (zone) {
        try { new Intl.DateTimeFormat('en', { timeZone: zone }); } catch { fail({ error: 'bad_input', field: 'zone', why: 'is not one we know. One looks like Europe/Berlin' }); }
      }
      if (name) node.called = name;
      if (handle) node.name = handle;
      if (zone === '') zones.delete(node.id);
      else if (zone) zones.set(node.id, zone);
      did(node, 'nothing', 'changed their account');
      return userOf(node);
    },
    turn_avatar: ({ user, on }) => {
      const node = managed(user);
      node.off = !on;
      did(node, 'account', on ? 'turned the account on' : 'turned the account off', {}, () => { node.off = on; });
      return userOf(node);
    },
    set_quota: ({ ref, bytes }) => {
      const node = find1(ref);
      if (node.parent === null || reach(node.parent, caller) < 3) fail({ error: 'no_access', needs: 'admin' });
      const was = node.quota;
      node.quota = bytes ?? null;
      did(node, 'settings', 'changed the quota', {}, () => { node.quota = was; });
      return { rev: node.rev, quota: node.quota, servers: [], own: node.settings };
    },
    undo: (input) => {
      const { changes = [], requests = [], preview } = input;
      return undoAll(log.filter((one) => changes.includes(one.it.change ?? -1) || (one.request !== undefined && requests.includes(one.request))), preview ?? false);
    },
    undo_since: ({ since, user, under, preview, through: by }) => {
      const id = under ? find1(under).id : undefined;
      return undoAll(log.filter((one) => one.it.at >= since && one.who === (user ?? caller) && one.undo && (!by || through.get(one.it.change ?? -1) === by) && (!id || chain(one.touches).some((up) => up.id === id))), preview ?? false);
    },
    get_usage: ({ ref }) => {
      const node = need(ref, 'admin');
      const old = (one: Node): number => one.versions.slice(0, -1).reduce((sum, each) => sum + (each.bytes ?? 0), 0) + listOf(one.id).reduce((sum, id) => sum + old(nodes.get(id) as Node), 0);
      return { ref: refOf(node.id), now: totals(node), old: old(node), trash: 0, labels: [], quota: node.quota, inside: listOf(node.id).map((id) => nodes.get(id) as Node).map((one) => ({ ref: refOf(one.id), name: one.name, bytes: totals(one) })).sort((a, b) => b.bytes - a.bytes) };
    },
    comments: ({ ref, resolved, after, limit }) => {
      const node = need(ref, 'read');
      const part = partOf(ref);
      // One conversation by itself, also if it is done.
      const only = part.kind === 'record' && part.type === '_talk' ? part.id : undefined;
      const all = (threads.get(node.id) ?? []).filter((one) => (only !== undefined ? one.id === only : (resolved || !one.resolved) && (part.kind === 'node' || one.ref === ref)));
      if (only !== undefined && all.length === 0) fail({ error: 'not_found', what: 'this conversation' });
      return page(all.map((one) => ({ ...one, passage: passageOf(node, one.place) })), after, limit);
    },
    comment: ({ ref, text, thread, place: where }) => {
      const node = need(ref, 'write');
      const remark = { id: `c${(made += 1)}`, who: whoIs(caller), at: now(), edited: null, text, cannot_open: [], reactions: [] };
      const all = threads.get(node.id) ?? [];
      const had = all.find((one) => one.id === thread);
      if (thread && !had) fail({ error: 'not_found', what: 'this conversation' });
      const next: Thread = had ? { ...had, remarks: [...had.remarks, remark] } : { id: `t${(made += 1)}`, ref: ref.startsWith('node:') ? (ref as Thread['ref']) : refOf(node.id), place: where ?? null, passage: passageOf(node, where), rev: node.versions.at(-1)?.rev ?? null, remarks: [remark], resolved: null };
      threads.set(node.id, had ? all.map((one) => (one === had ? next : one)) : [...all, next]);
      did(node, 'nothing', had ? 'answered a comment' : 'commented', {}, () => threads.set(node.id, all));
      return next;
    },
    set_comment: ({ ref, id, text }) => {
      const node = need(ref, 'write');
      threads.set(node.id, (threads.get(node.id) ?? []).flatMap((one) => {
        const remarks = one.remarks.flatMap((each) => (each.id !== id ? [each] : text === null || text === undefined ? [] : [{ ...each, text, edited: now() }]));
        return remarks.length > 0 ? [{ ...one, remarks }] : [];
      }));
      did(node, 'nothing', 'changed a comment');
      return {};
    },
    react: ({ ref, id, emoji, on }) => {
      const node = need(ref, 'write');
      const all = threads.get(node.id) ?? [];
      const had = all.find((one) => one.remarks.some((each) => each.id === id)) ?? fail({ error: 'not_found', what: 'this comment' });
      const mine = userName(caller);
      const next: Thread = { ...had, remarks: had.remarks.map((each) => {
        if (each.id !== id) return each;
        const there = each.reactions.some((one) => one.emoji === emoji) ? each.reactions : [...each.reactions, { emoji, who: [] }];
        const others = (who: Thread['remarks'][number]['reactions'][number]['who']) => who.filter((one) => one.id !== mine.id);
        return { ...each, reactions: there.map((one) => (one.emoji === emoji ? { emoji, who: on ? [...others(one.who), mine] : others(one.who) } : one)).filter((one) => one.who.length > 0) };
      }) };
      threads.set(node.id, all.map((one) => (one === had ? next : one)));
      did(node, 'nothing', 'reacted to a comment', {}, () => threads.set(node.id, all));
      return next;
    },
    resolve: ({ ref, thread, on }) => {
      const node = need(ref, 'write');
      const all = threads.get(node.id) ?? [];
      const had = all.find((one) => one.id === thread) ?? fail({ error: 'not_found', what: 'this conversation' });
      const next: Thread = { ...had, resolved: on ? { who: whoIs(caller), at: now() } : null };
      threads.set(node.id, all.map((one) => (one === had ? next : one)));
      did(node, 'nothing', on ? 'marked a comment as done' : 'opened a comment again', {}, () => threads.set(node.id, all));
      return next;
    },
    notices: ({ unseen, kinds: of, after, limit }) => page(notices.filter((one) => tells(one, unseen, of)).map((one) => { const { to: _, ...its } = one; return { ...its, kind: aboutKind(one) }; }), after, limit),
    read_notice: ({ id }) => {
      const text = notices.some((one) => one.to === caller && one.id === id) ? brought.get(id) : undefined;
      if (text === undefined) return fail({ error: 'refused', why: 'nothing came with this notice' });
      return { name: 'file', rev: null, blob: { id: `${id}-file`, bytes: text.length }, bytes: text.length, text };
    },
    see_notices: ({ ids, kinds: of }) => {
      for (const one of notices) if (tells(one, true, of) && (!ids || ids.includes(one.id))) one.seen = true;
      return {};
    },
    visit: ({ ref }) => { const { id } = need(ref, 'read'); opened.set(caller, [id, ...(opened.get(caller) ?? []).filter((one) => one !== id)].slice(0, 60)); return {}; },
    get_choices: () => ({ values: chosenBy(caller), defaults }),
    set_defaults: ({ values }) => {
      const top = [...nodes.values()].find((one) => one.parent === null && one.kind === 'folder') as Node;
      if (reach(top.id, caller) < 3) fail({ error: 'no_access', needs: 'admin' });
      const before = defaults;
      defaults = Object.fromEntries(Object.entries({ ...defaults, ...values }).filter(([, value]) => value !== null));
      const tell = () => { for (const watcher of watchers) queueMicrotask(() => plugged && watcher.hear({ type: 'choices' })); };
      tell();
      did(top, 'settings', 'changed the settings', {}, () => { defaults = before; tell(); });
      return { values: chosenBy(caller), defaults };
    },
    set_choices: ({ values, ago }) => {
      const mine = choices.get(caller) ?? new Map<string, { value: unknown; at: number }>();
      choices.set(caller, mine);
      for (const [name, value] of Object.entries(values)) {
        const at = now() - (ago ?? 0);
        if (ago == null || at >= (mine.get(name)?.at ?? 0)) mine.set(name, { value, at });
      }
      const whose = caller;
      for (const watcher of watchers) if (watcher.who() === whose) queueMicrotask(() => plugged && watcher.hear({ type: 'choices' }));
      return { values: chosenBy(caller), defaults };
    },
    get_notice_settings: () => listens(caller),
    set_quiet: ({ hours, until }) => { settings.set(caller, { ...listens(caller), hours: hours ?? [], until: until ?? null }); peopleChanged(); did(nodes.get(caller) as Node, 'nothing', 'changed what they hear about'); return listens(caller); },
    set_status: ({ text = '', emoji = '', until }) => {
      if (text || emoji) statuses.set(caller, { text, emoji, until: until ?? null });
      else statuses.delete(caller);
      peopleChanged();
      return userOf(nodes.get(caller) as Node);
    },
    silence: ({ ref, tell }) => {
      const node = need(ref, 'read');
      const now = listens(caller);
      settings.set(caller, { ...now, nodes: [...now.nodes.filter((one) => one.node.ref !== refOf(node.id)), ...(tell ? [{ node: crumb(node), tell }] : [])] });
      did(nodes.get(caller) as Node, 'nothing', 'changed what they hear about');
      return listens(caller);
    },
    here: ({ ref }) => present.get(need(ref, 'read').id) ?? [],
    arrive: ({ ref, screen, place: where }) => {
      const node = need(ref, 'read');
      const all = (present.get(node.id) ?? []).filter((one) => one.screen !== screen);
      const next = [...all, { user: userName(caller), through: null, screen, place: where ?? null, since: now() }];
      present.set(node.id, next);
      tellAll({ type: 'here', ref: refOf(node.id), who: next }, node.id);
      return next;
    },
    leave: ({ ref, screen }) => {
      const node = find1(ref);
      const next = (present.get(node.id) ?? []).filter((one) => one.screen !== screen);
      present.set(node.id, next);
      tellAll({ type: 'here', ref: refOf(node.id), who: next }, node.id);
      return {};
    },
    signal: ({ ref, message, values }) => {
      const node = need(ref, 'read');
      tellAll({ type: 'live', ref: refOf(node.id), who: whoIs(caller), message, values: values ?? {} }, node.id);
      return {};
    },
    calls: () => [...calls.values()].filter((one) => levelOf(nodeOf(one.ref)) !== null),
    join_call: ({ ref, screen, id, sound, camera, sharing }) => {
      const node = need(ref, 'read');
      const had = calls.get(node.id);
      if (id && had?.id !== id) return fail({ error: 'not_found', what: 'that call' });
      const mine = had?.who.find((one) => one.user.id === caller);
      const call: CallNow = had ?? { ref: refOf(node.id), id: `call${change}x${now()}`, turn: 0, by: caller, started: now(), rings: node.kind === 'direct' ? now() + 30_000 : null, who: [], away: [] };
      const me = { user: userName(caller), through: null, screen, since: mine?.since ?? now(), sound: sound ?? false, camera: camera ?? false, sharing: sharing ?? false };
      const next = { ...call, turn: call.turn + 1, rings: had && !mine ? null : call.rings, who: mine ? call.who.map((one) => (one === mine ? me : one)) : [...call.who, me], away: call.away.filter((one) => one !== caller) };
      calls.set(node.id, next);
      if (JSON.stringify({ ...next, turn: 0 }) !== JSON.stringify({ ...had, turn: 0 })) tellAll({ type: 'call', ref: next.ref, call: next }, node.id);
      return { call: next, relay: null };
    },
    leave_call: ({ ref, screen }) => {
      const node = find1(ref);
      const had = calls.get(node.id);
      if (!had) return {};
      const who = had.who.filter((one) => one.user.id !== caller || (screen != null && one.screen !== screen));
      const next = who.length > 0 ? { ...had, turn: had.turn + 1, who, away: [...new Set([...had.away, caller])] } : null;
      if (next) calls.set(node.id, next);
      else calls.delete(node.id);
      tellAll({ type: 'call', ref: had.ref, call: next }, node.id);
      return {};
    },
    signal_call: ({ ref, screen, to, values }) => {
      const node = need(ref, 'read');
      const them = calls.get(node.id)?.who.find((one) => one.screen === to);
      if (!them) return fail({ error: 'not_found', what: 'that screen' });
      tellAll({ type: 'live', ref: refOf(node.id), who: whoIs(caller), message: 'call', values: { ...values, from: screen, to } }, node.id, them.user.id);
      return {};
    },
  };

  for (const one of world.nodes) add(one);
  for (const one of world.happened ?? []) log.push({ it: { change: null, ref: refOf(one.on), name: nodes.get(one.on)?.name ?? one.on, who: whoIs(one.who, one.through), at: one.at, what: 'nothing', rev: null, said: [{ id: 'seed', text: one.said, values: {}, holds: {} }], can_undo: false }, request: undefined, undo: undefined, touches: one.on, who: one.who });
  for (const [i, one] of (world.notices ?? []).entries()) if (one.file !== undefined) brought.set(`seed${i}`, one.file);
  for (const [i, one] of (world.notices ?? []).entries()) notices.push({ to: one.to, id: `seed${i}`, who: one.who ? whoIs(one.who) : null, ref: one.on ? (`${refOf(one.on)}${one.about ?? ''}` as Notice['ref']) : null, name: one.on ? (nodes.get(one.on)?.name ?? null) : null, kind: one.kind ?? null, what: one.what, said: { id: one.id ?? one.what, text: one.said, values: {}, holds: {} }, at: one.at, times: one.times ?? 1, seen: one.seen ?? false, quiet: false, file: one.file === undefined ? null : { id: `seed${i}-file`, bytes: one.file.length } });
  for (const one of world.threads ?? []) {
    // About the node, or a record in it: `code#pull/12`.
    threads.set(nodeOf(one.on), [...(threads.get(nodeOf(one.on)) ?? []), { id: one.id, ref: refOf(one.on), place: one.place ?? null, passage: null, rev: one.rev ?? null, remarks: one.remarks.map((each, i) => ({ id: `${one.id}-${i}`, who: whoIs(each.who), at: each.at, edited: null, text: each.text, cannot_open: [], reactions: [] })), resolved: null }]);
  }
  for (const one of world.here ?? []) present.set(one.on, [...(present.get(one.on) ?? []), { user: userName(one.who), through: null, screen: `seed-${one.who}`, place: one.place ?? null, since: now() }]);

  for (const one of connections) {
    for (const each of one.changed ?? []) {
      const node = [...nodes.values()].find((it) => it.parent === each.in && it.name === each.name) ?? nodes.get(each.in);
      if (!node) continue;
      change += 1;
      through.set(change, one.id);
      log.push({ it: { change, ref: refOf(node.id), name: each.name, who: whoIs(one.user, one.kind === 'mcp' ? undefined : one.name), at: each.at, what: 'contents', rev: null, said: [{ id: 'seed', text: `changed ${each.name}`, values: {}, holds: {} }], can_undo: true }, request: undefined, undo: () => {}, touches: node.id, who: one.user, since: each.since ?? null });
    }
  }

  const answer = <O extends OpId>(who: string, op: O, input: Input<O>, sent: RunOptions, bytes: { text: string; size: number; picture: string | undefined } | undefined): Answer<O> => {
    const run = does[op];
    if (!run) return fail({ error: 'unsupported', what: `${op} in the stand-in` });
    if (sent.request && answered.has(sent.request)) return answered.get(sent.request) as Answer<O>;
    const before = caller;
    caller = who;
    request = sent.request;
    try {
      const out = structuredClone(run(input, sent, bytes));
      if (sent.request) answered.set(sent.request, out);
      return out;
    } finally {
      caller = before;
      request = undefined;
    }
  };
  let slow = options.wait ?? 0;
  const wait = () => new Promise<void>((resolve) => (slow ? setTimeout(resolve, slow) : queueMicrotask(resolve)));

  return {
    asked,
    slow: (by) => { slow = by; },
    async run(op, input, sent = {}) {
      asked.set(op, (asked.get(op) ?? 0) + 1);
      const who = me;
      await wait();
      if (!plugged) throw new Unreachable();
      let bytes: { text: string; size: number; picture: string | undefined } | undefined;
      if (sent.bytes) {
        const { size, type } = sent.bytes;
        for (let part = 1; part <= 5; part++) {
          sent.onProgress?.((size * part) / 5, size);
          await wait();
          if (!plugged) throw new Unreachable();
        }
        bytes = { size, text: type.startsWith('image/') ? '' : await sent.bytes.text(), picture: type.startsWith('image/') && typeof URL.createObjectURL === 'function' ? URL.createObjectURL(sent.bytes) : undefined };
      }
      return answer(who, op, input, sent, bytes);
    },
    async other(user, op, input) {
      await wait();
      return answer(user, op, input, {}, undefined);
    },
    address({ ref, rev, blob, from, to }) {
      const below = isRef(ref) ? partOf(ref) : undefined;
      const holder = below?.kind === 'path' ? nodes.get(nodeOf(ref)) : undefined;
      if (holder && below?.kind === 'path') blob ??= kinds.get(holder.kind)?.driver.blobAt?.(below.path, acting(holder));
      const listed = below?.kind === 'path' ? holder?.lists?.[below.path] : undefined;
      if (listed !== undefined) return `data:${/\.svg$/i.test(ref) ? 'image/svg+xml' : 'text/plain'};charset=utf-8,${encodeURIComponent(listed)}`;
      if (blob) return blobs.get(blob)?.picture ?? `data:text/plain;charset=utf-8,${encodeURIComponent(blobs.get(blob)?.text ?? '')}`;
      let node = isRef(ref) ? nodes.get(nodeOf(ref)) : undefined;
      if (!isRef(ref)) try { node = find1(ref); } catch { /* a picture that is not there */ }
      const version = rev ? node?.versions.findLast((one) => one.rev <= rev) : node?.versions.at(-1);
      if (from !== undefined || to !== undefined) return partAddress(version?.text ?? '', from ?? 0, to ?? undefined);
      return version?.picture ?? `data:text/plain;charset=utf-8,${encodeURIComponent(version?.text ?? '')}`;
    },
    watch(input, hear) {
      const watcher = { who: () => me, on: (input.on ?? []).map((one) => nodeOf(one)), hear };
      watchers.add(watcher);
      return () => watchers.delete(watcher);
    },
    online: {
      get: () => plugged,
      subscribe(tell) {
        onlineTells.add(tell);
        return () => onlineTells.delete(tell);
      },
    },
    plug(on) {
      plugged = on;
      for (const tell of onlineTells) tell();
      if (on) for (const watcher of watchers) queueMicrotask(() => watcher.hear({ type: 'behind' }));
    },
    behind(on) {
      reading = on;
    },
    as(user) {
      me = user;
      caller = user;
      for (const watcher of watchers) queueMicrotask(() => watcher.hear({ type: 'behind' }));
    },
  };
}
