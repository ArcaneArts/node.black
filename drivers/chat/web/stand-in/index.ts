// Plays the chat driver in memory, for building the screens, their pictures and
// their checks. The real one is `drivers/chat/src`. This does only what the
// screens show, and its manifest is written by the real one.

import type { Manifest, NodeRecord } from '@node-black/client';
import type { Acting, PlayedDriver, Seed, World } from '@node-black/client/stand-in';
import manifest from './manifest.json' with { type: 'json' };
import { besides, happened, seeds } from './seeds.ts';

export { LARGE } from './seeds.ts';

const list = (value: unknown): string[] => (Array.isArray(value) ? value.map(String) : []);
const num = (value: unknown): number => Number(value ?? 0);
/** Whom a text mentions, and whether it calls everyone. */
function callsIn(text: string): { mentions: string[]; calls: string[] } {
  const mentions = [...new Set([...text.matchAll(/\[@[^\]\n]*\]\(node:([a-z0-9_-]+)\)/g)].map((one) => one[1] ?? ''))];
  if (/(^|\s)@everyone\b/.test(text)) return { mentions, calls: ['everyone'] };
  return { mentions, calls: /(^|\s)@here\b/.test(text) ? [...mentions, 'here'] : mentions };
}
const spot = (thread: string, n: number) => `${thread}/${String(n).padStart(12, '0')}`;
/** `{ mentions: […] }`, or nothing where there are none. */
const some = (name: string, all: readonly string[]) => (all.length > 0 ? { [name]: all } : {});

type Does = Parameters<NonNullable<PlayedDriver['act']>>[0];
type Out = ReturnType<NonNullable<PlayedDriver['act']>>;

function send(input: Record<string, unknown>, { records, me, now, newId }: Acting): Out {
  const id = String(input.id ?? newId());
  const messages = records.filter((one) => one.kind === 'message');
  const had = messages.find((one) => one.id === id);
  if (had) return { reply: { id, n: had.fields.n, at: had.fields.at } };
  const n = messages.reduce((most, one) => Math.max(most, num(one.fields.n)), 0) + 1;
  const text = String(input.text ?? '').trim();
  const { mentions, calls } = callsIn(text);
  const answered = messages.find((one) => one.id === input.answers);
  const inside = messages.find((one) => one.id === (input.thread ?? answered?.fields.thread));
  const root = inside?.fields.thread ? messages.find((one) => one.id === inside.fields.thread) : inside;
  const fields = {
    from: me, at: now, n, text, ...some('mentions', mentions), ...some('calls', calls), ...(answered && { answers: answered.id }),
    ...some('options', list(input.options)), ...(input.many === true && { many: true }), ...(input.until !== undefined && { until: input.until }),
    ...some('files', list(input.files)), ...some('blobs', list(input.blobs)), ...(Array.isArray(input.attached) && { attached: input.attached }), ...(list(input.files).length + list(input.blobs).length > 0 && { filed: n }),
    ...(root ? { thread: root.id, spot: spot(root.id, n) } : { line: n }),
  };
  const people = root && [...new Set([...list(root.fields.people), String(root.fields.from), me, ...mentions])];
  return {
    changes: [
      { put: { kind: 'message', id, fields } },
      ...(root ? [{ patch: { kind: 'message', id: root.id, fields: { replies: num(root.fields.replies) + 1, last_n: n, last_at: now, people } } }] : []),
    ],
    said: root ? 'replied in a thread' : 'wrote a message', reply: { id, n, at: now },
  };
}

const mark = (records: readonly NodeRecord[], id: string) => records.find((one) => one.kind === 'read' && one.id === id);
const put = (kind: string, id: string, fields: Record<string, unknown>) => ({ put: { kind, id, fields } });
const patch = (kind: string, id: string, fields: Record<string, unknown>) => ({ patch: { kind, id, fields } });

function act({ action, on, input }: Does, cx: Acting): Out {
  const { records, me, now } = cx;
  switch (action) {
    case 'send': return send(input, cx);
    case 'edit': {
      const text = String(input.text ?? '').trim();
      const { mentions, calls } = callsIn(text);
      return on ? { changes: [patch('message', on.id, { text, edited: now, mentions: mentions.length > 0 ? mentions : null, calls: calls.length > 0 ? calls : null })], said: 'edited a message' } : {};
    }
    case 'delete': {
      const root = records.find((one) => one.kind === 'message' && one.id === on?.fields.thread);
      return on ? { changes: [patch('message', on.id, { text: '', gone: now, gone_by: me, mentions: null, calls: null, edited: null, answers: null }), ...(root ? [patch('message', root.id, { replies: num(root.fields.replies) - 1 })] : [])], said: 'deleted a message' } : {};
    }
    case 'poll': return send({ ...input, text: input.question }, cx);
    case 'vote': {
      if (!on) return {};
      const id = `${on.id}.${me}`;
      const picks = Array.isArray(input.picks) ? input.picks : [];
      if (picks.length > 0) return { changes: [put('vote', id, { message: on.id, n: on.fields.n, user: me, picks })], said: 'voted in a poll' };
      return records.some((one) => one.kind === 'vote' && one.id === id) ? { changes: [{ remove: { kind: 'vote', id } }] } : {};
    }
    case 'close': return on ? { changes: [patch('message', on.id, { closed: now, until: null })], said: 'closed a poll' } : {};
    case 'later': { const id = cx.newId(); return { changes: [put('later', id, input)], reply: { id, at: input.at } }; }
    case 'cancel': return on ? { changes: [{ remove: { kind: 'later', id: on.id } }] } : {};
    case 'save': return on ? { changes: [put('saved', on.id, { at: now, ...input })] } : {};
    case 'pin': return on ? { changes: [patch('message', on.id, input.on === false ? { pinned: null, pinned_by: null } : { pinned: now, pinned_by: me })], said: input.on === false ? 'took down a pinned message' : 'pinned a message' } : {};
    case 'react': {
      if (!on) return {};
      const emoji = String(input.emoji);
      const id = `${on.id}.${me}.${[...emoji].map((c) => c.codePointAt(0)?.toString(16)).join('-')}`;
      const had = records.some((one) => one.kind === 'reaction' && one.id === id);
      if (had === (input.on !== false)) return {};
      return had ? { changes: [{ remove: { kind: 'reaction', id } }], said: `took back ${emoji}` } : { changes: [put('reaction', id, { message: on.id, n: on.fields.n, user: me, emoji, at: now })], said: `reacted with ${emoji}` };
    }
    case 'read': {
      const last = records.reduce((most, one) => (one.kind === 'message' ? Math.max(most, num(one.fields.n)) : most), 0);
      const what = input.threads === true ? 'threads' : String(input.thread ?? 'channel');
      const n = Math.min(num(input.to ?? last), last);
      const had = mark(records, what);
      return had && num(had.fields.n) >= n ? { reply: { n: had.fields.n } } : { changes: [put('read', what, { ...had?.fields, n, at: now })], reply: { n } };
    }
    case 'unread': return on ? { changes: [put('read', on.fields.line ? 'channel' : String(on.fields.thread), { ...mark(records, on.fields.line ? 'channel' : String(on.fields.thread))?.fields, n: num(on.fields.n) - 1, at: now })] } : {};
    case 'follow': return on ? { changes: [put('read', String(on.fields.thread ?? on.id), { ...mark(records, String(on.fields.thread ?? on.id))?.fields, follows: input.on !== false })] } : {};
    case 'hear': return { changes: [put('hear', 'hear', { ...records.find((one) => one.kind === 'hear')?.fields, ...input })] };
    case 'draft': {
      const id = String(input.thread ?? 'channel');
      if (String(input.text ?? '').trim()) return { changes: [put('draft', id, { text: input.text, at: now })] };
      return records.some((one) => one.kind === 'draft' && one.id === id) ? { changes: [{ remove: { kind: 'draft', id } }] } : {};
    }
    case 'topic':
    case 'arrange': return { changes: [put('about', 'about', { ...records.find((one) => one.kind === 'about')?.fields, ...input })], said: action === 'topic' ? 'changed the topic' : 'changed how this channel is set up' };
    default: return {};
  }
}

/** What is new to somebody, as `src/read.rs` counts it. */
function status({ records, me }: Acting): ReturnType<NonNullable<PlayedDriver['status']>> {
  const calls = (one: NodeRecord) => list(one.fields.calls).some((who) => who === me || who === 'everyone');
  const marks = new Map(records.filter((one) => one.kind === 'read').map((one) => [one.id, num(one.fields.n)]));
  const [channel, all] = [marks.get('channel') ?? 0, marks.get('threads') ?? 0];
  const inIt = new Set(records.filter((one) => one.kind === 'message' && Array.isArray(one.fields.people) && one.fields.people.includes(me)).map((one) => one.id));
  const threads = new Set<string>();
  let [unread, mentions] = [0, 0];
  for (const one of records) {
    if (one.kind !== 'message' || one.fields.from === me || one.fields.gone != null) continue;
    const thread = String(one.fields.thread ?? '');
    const isNew = num(one.fields.line) > channel;
    const isReply = inIt.has(thread) && num(one.fields.n) > Math.max(all, marks.get(thread) ?? 0);
    if (isNew) unread += 1;
    if (isReply) threads.add(thread);
    if ((isNew || isReply) && calls(one)) mentions += 1;
  }
  const quiet = records.find((one) => one.kind === 'hear')?.fields.notices === 'nothing';
  return {
    health: 'fine',
    stats: [
      { id: 'unread', name: 'Unread messages', count: unread }, { id: 'mentions', name: 'Mentions', count: mentions }, { id: 'threads', name: 'Threads with something new', count: threads.size },
      ...(quiet ? [{ id: 'quiet', name: 'Quiet for you', count: 1 }] : []),
    ],
  };
}

/** A conversation belongs to whoever starts it, too. */
const create: PlayedDriver['create'] = ({ kind, input }, { me }) =>
  ({ changes: [put('about', 'about', { ...input, ...(kind === 'direct' && { people: [...new Set([...list(input.people), me])] }) })] });

/** `files/m1/plan.png`, as the real one lists what came with a message. */
const blobAt: PlayedDriver['blobAt'] = (path, { records }) => {
  const [, message, ...name] = path.split('/');
  const fields = records.find((one) => one.kind === 'message' && one.id === message)?.fields;
  const at = ((fields?.attached ?? []) as { name: string }[]).findIndex((one) => one.name === name.join('/'));
  return list(fields?.blobs)[at];
};

export const chat: PlayedDriver = { manifest: manifest as unknown as Manifest, act, blobAt, create, status };

/** The made-up organization, with channels in it. `large` adds one with 100,000
 * messages, and `beside` a calendar and a file next to the channels of the crew. */
export const withChannels = (now: number, { large = false, beside = false } = {}) => (world: World): World => ({
  ...world, drivers: [...world.drivers, chat], nodes: [...world.nodes, ...seeds(now, large), ...(beside ? besides(now) : [])] satisfies readonly Seed[],
  happened: [...(world.happened ?? []), ...(beside ? happened(now) : [])],
});
