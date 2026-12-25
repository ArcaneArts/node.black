// Channels for the made-up organization. The people, the harbor and the launch
// are the ones from `packages/client/src/stand-in/seed.ts`.

import type { NodeRecord } from '@node-black/client';
import { LONG, type Seed } from '@node-black/client/stand-in';

const MINUTE = 60_000;
const HOUR = 60;
const DAY = 24 * HOUR;
export const LARGE = 100_000;

interface Line {
  /** Minutes ago. */
  ago: number;
  who: string;
  text: string;
  id?: string;
  signs?: Readonly<Record<string, readonly string[]>>;
  replies?: readonly Line[];
  edited?: true;
  gone?: true;
  /** Written by an AI on somebody's own account. */
  through?: string;
  /** IDs of files in the tree. */
  files?: readonly string[];
  /** The ID of whoever pinned it. */
  pinned?: string;
  /** Asks everybody. The text is the question, and votes are places in the list. */
  poll?: { options: readonly string[]; many?: true; votes: Readonly<Record<string, readonly number[]>> };
  /** Written in another service, by somebody without an account. */
  brought?: { name: string; service: string; reactions?: readonly { emoji: string; count: number; names: readonly string[] }[] };
}
const say = (ago: number, who: string, text: string, more: Omit<Line, 'ago' | 'who' | 'text'> = {}): Line => ({ ago, who, text, ...more });

/** Numbers messages the way the driver does: in the order they were sent, with
 * replies among the rest. */
function talk(now: number, lines: readonly Line[]): NodeRecord[] {
  const all = lines.flatMap((line, i) => [{ line, id: line.id ?? `m${i}`, root: undefined as string | undefined }, ...(line.replies ?? []).map((reply, j) => ({ line: reply, id: reply.id ?? `m${i}r${j}`, root: line.id ?? `m${i}` }))])
    .sort((a, b) => b.line.ago - a.line.ago);
  const out: NodeRecord[] = [];
  const of = new Map<string, NodeRecord>();
  for (const [i, { line, id, root }] of all.entries()) {
    const n = i + 1;
    const at = now - line.ago * MINUTE;
    const mentions = [...line.text.matchAll(/\(node:([a-z0-9_-]+)\)/g)].filter((one) => line.text.slice(0, one.index).endsWith(']') && /\[@[^\]]*\]$/.test(line.text.slice(0, one.index))).map((one) => one[1] ?? '');
    const calls = line.text.includes('@everyone') ? ['everyone'] : mentions;
    const record: NodeRecord = {
      kind: 'message', id, fields: {
        from: line.who, at, n, text: line.gone ? '' : line.text, ...(root ? { thread: root, spot: `${root}/${String(n).padStart(12, '0')}` } : { line: n }),
        ...(mentions.length > 0 && { mentions }), ...(calls.length > 0 && { calls }), ...(line.edited && { edited: at + 2 * MINUTE }), ...(line.gone && { gone: at + 9 * MINUTE, gone_by: line.who }), ...(line.through && { ai: true, through: line.through }),
        ...(line.files && { files: line.files.map((one) => `node:${one}`), filed: n, has: ['file'] }), ...(line.pinned && { pinned: at + MINUTE, pinned_by: line.pinned }), ...(line.brought && { brought: line.brought }), ...(line.poll && { options: line.poll.options, ...(line.poll.many && { many: true }) }),
      },
    };
    out.push(record);
    of.set(id, record);
    const hangs = root === undefined ? undefined : of.get(root);
    if (hangs) {
      const { fields } = hangs;
      Object.assign(fields, { replies: Number(fields.replies ?? 0) + 1, last_n: n, last_at: at, people: [...new Set([...((fields.people as string[] | undefined) ?? [String(fields.from)]), line.who, ...mentions])] });
    }
    for (const [user, picks] of Object.entries(line.poll?.votes ?? {})) out.push({ kind: 'vote', id: `${id}.${user}`, fields: { message: id, n, user, picks } });
    let after = 0;
    for (const [emoji, who] of Object.entries(line.signs ?? {})) for (const user of who) out.push({ kind: 'reaction', id: `${id}.${user}.${emoji.codePointAt(0)?.toString(16)}`, fields: { message: id, n, user, emoji, at: at + (after += 1) * MINUTE } });
  }
  return out;
}

const SAM = '[@Sam](node:sam)';
const HARBOR: readonly Line[] = [
  say(3 * DAY + 130, 'dana', 'The harbor office called. They want the two old pontoons gone before the ice comes.'),
  say(3 * DAY + 128, 'dana', 'They pay for the crane if we find the hands.'),
  say(3 * DAY + 121, 'lee', 'I can ask my brother. He has a trailer that takes both, if we unscrew the railings first.'),
  say(3 * DAY + 95, 'sam', 'Railings are off by Thursday. I need a 17 mm spanner that is not rusted shut.', { signs: { '😅': ['dana', 'lee'] } }),
  say(3 * DAY + 90, 'lee', 'Hook 7 in the old boathouse. Next to the good one that nobody may use.'),
  say(2 * DAY + 260, 'claude', 'The forecast for Friday: wind from the west, 3 to 4, gusts up to 6 after 13:00. No ice before Monday.', { signs: { '🙏': ['lee'] } }),
  say(2 * DAY + 240, 'dana', 'So in the morning or not at all.'),
  say(2 * DAY + 60, 'sam', 'Six of eight railings done. Two of the bolts had to be cut, so we need new ones in spring:\n\n- 4 × M10, 80 mm, stainless\n- 4 washers to go with them', { edited: true }),
  say(2 * DAY + 41, 'lee', 'Wrong channel, sorry.', { gone: true }),
  say(1 * DAY + 20, 'lee', 'The crane is booked for Friday, but only until noon.', { id: 'crane' }),
  say(1 * DAY + 19, 'lee', 'After that it goes to the fishing boats.'),
  say(80, 'dana', 'Then we do the two heavy ones first.', {
    id: 'heavy', signs: { '👍': ['sam', 'lee'], '💪': ['lee'] },
    replies: [
      say(71, 'lee', 'Which two? I would count the long one twice.'),
      say(66, 'dana', 'The long one and the one with the shed on it. The shed comes off on Thursday evening.'),
      say(64, 'sam', 'I can be there at five with a saw and a lamp.', { signs: { '🔦': ['dana'] } }),
      say(41, 'lee', `Then I bring soup. ${SAM}, tell me if six people are enough or if I should ask around.`),
    ],
  }),
  say(62, 'claude', 'I moved both to 8:00 in [launch](node:launch) and told the harbor office. They ask for one name to call on the day.'),
  say(58, 'sam', 'Mine is fine. I am the one who is awake at that time.'),
  say(33, 'lee', 'The order of things on Friday:\n\n1. `07:30` coffee, ropes, gloves\n2. `08:00` long pontoon\n3. `10:00` the one without its shed\n4. `11:30` everything off the jetty, also us'),
  say(12, 'dana', `${SAM} can you bring the long ropes? The ones in the [boathouse](node:boathouse), not the blue ones.`, { id: 'ropes' }),
  say(11, 'dana', 'The blue ones float, and I do not want to explain that to the crane driver again.', { signs: { '😂': ['lee', 'claude'] } }),
  say(4, 'lee', 'He still talks about it.'),
];
const GENERAL: readonly Line[] = [
  say(6 * DAY, 'dana', 'We open the booking service on 14 January. The [launch brief](node:brief) says what has to be true by then.', { signs: { '🎉': ['sam', 'lee', 'claude'] } }),
  say(5 * DAY, 'lee', '@everyone the key to the new boathouse has its own hook now. Please let it live there.', { signs: { '🫡': ['sam', 'dana'] } }),
  say(2 * DAY, 'sam', 'Closed between the years, open again on 2 January.'),
  say(26, 'dana', 'I moved the launch call to 15:00 today.', { through: 'Claude' }),
];
const DANA: readonly Line[] = [
  say(2 * DAY + 30, 'dana', 'Do you still have the drill?'),
  say(2 * DAY + 26, 'sam', 'In the van. I bring it on Thursday.'),
  say(9 * HOUR, 'sam', 'Is the harbor office open before Christmas? I would rather go there than call.', { id: 'office' }),
  say(18, 'dana', 'Until noon today. Ask for Milo, he knows about the crane.'),
  say(17, 'dana', 'And take the drill with you, please.'),
];
const CLAUDE: readonly Line[] = [
  say(1 * DAY + 300, 'sam', 'How many people wrote to support about the price last month?'),
  say(1 * DAY + 299, 'claude', '14, and nine of them after the letter of 2 December. I put them in [interviews](node:interviews), each with a link to the letter.'),
  say(1 * DAY + 297, 'sam', 'Good. Thank you.'),
];
const THREE: readonly Line[] = [
  say(4 * DAY + 60, 'lee', 'What do we give Milo when he retires?'),
  say(4 * DAY + 51, 'dana', 'The brass bell from the old boat. It only needs polish.'),
  say(4 * DAY + 50, 'sam', 'And it stops ringing in my cellar. I am for it.'),
];
const REGATTA: readonly Line[] = [
  say(8 * DAY, 'lee', 'The club wants to know by the end of January how many boats we bring.'),
  say(7 * DAY + 900, 'sam', 'Two, and maybe the small one if somebody paints it.', { pinned: 'lee' }),
  say(7 * DAY + 890, 'lee', 'This is how she looked last time, and what the roof needs before we can hang her up there.', { files: ['summer-2', 'summer-0', 'roof', 'budget'] }),
  say(7 * DAY + 880, 'dana', '', { files: ['summer-4'] }),
];
const WORDS = ['The crane is booked for Friday, but only until noon.', 'After that it goes to the fishing boats.', 'Yes.', 'Then we do the two heavy ones first, and the small one waits until somebody has time to look at the ropes. They are older than they look, and nobody wrote down when they were bought.', 'I moved both to 8:00.', 'Who has the key?', 'It hangs on hook 7.'];

/** Somebody read up to a message, by its ID. */
const readTo = (records: readonly NodeRecord[], id: string): NodeRecord[] => {
  const n = Number(records.find((one) => one.id === id)?.fields.n ?? 0);
  return [{ kind: 'read', id: 'channel', fields: { n } }, { kind: 'read', id: 'threads', fields: { n } }];
};

export function seeds(now: number, large: boolean): readonly Seed[] {
  const share = (level: 'read' | 'write') => ({ level, only_here: false, until: null });
  const about = (topic: string, description?: string, more: Record<string, unknown> = {}): NodeRecord => ({ kind: 'about', id: 'about', fields: { topic, ...(description && { description }), ...more } });
  /** A conversation is in the folder of whoever started it. */
  const direct = (id: string, name: string, by: string, people: readonly string[], lines: readonly Line[], read: string | null, own: readonly NodeRecord[] = []): Seed => {
    const records = talk(now, lines);
    return {
      id, name, kind: 'direct', parent: `messages-${by}`, by, at: now - (lines.at(-1)?.ago ?? 0) * MINUTE, shares: Object.fromEntries(people.filter((one) => one !== by).map((one) => [one, share('write')])),
      records: [{ kind: 'about', id: 'about', fields: { people } }, ...records], personal: { sam: [...readTo(records, read ?? ''), ...own] },
    };
  };
  const channel = (id: string, name: string, records: readonly NodeRecord[], more: Partial<Seed> = {}): Seed => ({ id, name, kind: 'channel', parent: 'crew', by: 'dana', at: now - 4 * MINUTE, records, ...more });
  const messages = (who: string): Seed => ({ id: `messages-${who}`, name: 'Messages', kind: 'folder', parent: who, by: who, at: now - 4 * MINUTE, limited: true });
  const minutes = talk(now, [
    say(400 * DAY, 'dana', 'Who writes the minutes this time?', { brought: { name: 'Kim Park', service: 'Slack', reactions: [{ emoji: '🙈', count: 12, names: ['Lena Ortiz', 'Tom Beck'] }, { emoji: ':tidewater:', count: 2, names: [] }] } }),
    say(400 * DAY - 2, 'dana', 'I did it last time, and the time before.', { brought: { name: 'Lena Ortiz', service: 'Slack' } }),
    say(400 * DAY - 3, 'dana', 'And they were good.', { brought: { name: 'Lena Ortiz', service: 'Slack' }, edited: true }),
    say(50, 'lee', 'This channel has the longest name we could think of.'), say(49, 'sam', 'It does.'),
  ]);
  const regatta = talk(now, REGATTA);
  const harbor = talk(now, HARBOR);
  const general = talk(now, GENERAL);
  return [
    { id: 'crew', name: 'crew', kind: 'folder', parent: 'projects', by: 'dana', at: now - 4 * MINUTE, shares: { lee: share('write'), claude: share('write') } },
    channel('harbor', 'harbor', [about('Everything on the water', 'Boats, ropes, weather, and who has the key.'), ...harbor], { personal: { sam: readTo(harbor, 'm14'), dana: readTo(harbor, 'm17') } }),
    channel('general', 'general', [about('For everyone', undefined, { main: true, lines: true }), ...general], { personal: { sam: readTo(general, 'm2') }, shares: {} }),
    channel('weather', 'weather', [about('What the sky does')]),
    channel('regatta', 'regatta', [about('Two boats, maybe three', undefined, { section: 'Summer' }), ...regatta], { at: now - 7 * DAY * MINUTE, personal: { sam: readTo(regatta, 'm3') } }),
    // Lee may only read this one, and cannot see the next: it is in a folder that is closed to them.
    channel('news', 'harbor news', [about('What the harbor office says'), ...talk(now, [say(DAY + 60, 'dana', 'The lift bridge stays closed on 2 and 3 January. Whoever has to get out goes before the new year.', { signs: { '👀': ['sam'] } }), say(70, 'dana', 'New: the fuel dock opens at seven, not at six.'), say(66, 'dana', 'Who comes to the harbor tour, and when?', { id: 'tour', poll: { options: ['Saturday, 10:00', 'Saturday, 15:00', 'Sunday, if it does not snow'], many: true, votes: { dana: [0], lee: [0, 2], claude: [1] } } })])], { parent: 'projects' }),
    channel('keys', 'keys', talk(now, [say(90, 'dana', 'The code for the new lock is on the back of the old one.')]), { parent: 'legal' }),
    channel('minutes-talk', LONG.replace(/\.pdf$/, ''), minutes, { personal: { sam: readTo(minutes, 'm4') } }),
    messages('sam'), messages('dana'),
    direct('d-dana', 'Dana', 'sam', ['sam', 'dana'], DANA, 'office'),
    direct('d-claude', 'Claude', 'sam', ['sam', 'claude'], CLAUDE, 'm2', [{ kind: 'later', id: 'holidays', fields: { text: 'Did anybody write over the holidays?', at: now + 4 * DAY * MINUTE } }]),
    direct('d-three', 'Sam, Lee', 'dana', ['dana', 'sam', 'lee'], THREE, 'm2'),
    ...(large ? [
      { id: 'rooms', name: 'rooms', kind: 'folder', parent: 'projects', by: 'dana', at: now - 4 * MINUTE },
      ...Array.from({ length: 300 }, (_, i) => channel(`room-${i + 1}`, `room ${i + 1}`, [about(`The ${i + 1}th room`, undefined, { section: `Floor ${Math.floor(i / 60) + 1}` })], { parent: 'rooms' })),
      channel('log', 'log', logOf(now), { personal: { sam: [{ kind: 'read', id: 'channel', fields: { n: LARGE - 137 } }] } })] : []),
  ];
}

/** What stands beside the channels of the crew, and what happened to it. */
export const besides = (now: number): readonly Seed[] => [
  { id: 'season', name: 'season', kind: 'calendar', parent: 'crew', by: 'dana', at: now - 90 * MINUTE },
  { id: 'packing', name: 'packing list.md', kind: 'file', parent: 'crew', by: 'lee', at: now - 20 * MINUTE, text: '# To pack\n\n- [ ] Ropes, the long ones\n' },
];
export const happened = (now: number) => [
  { on: 'season', who: 'dana', at: now - 3 * DAY * MINUTE, said: 'moved Lift the pontoons to Friday' },
  ...['Dry the ropes', 'Paint the small one'].map((title, i) => ({ on: 'season', who: 'dana', at: now - (3 * DAY - 2 - i) * MINUTE, said: `added ${title}` })),
  ...[24, 22, 20].map((ago) => ({ on: 'packing', who: 'lee', at: now - ago * MINUTE, said: 'changed it' })),
];

/** 100,000 messages, always the same for the same number. One in eleven is a
 * reply, so blocks are not all as full. */
function logOf(now: number): NodeRecord[] {
  const who = ['sam', 'lee', 'dana', 'claude'];
  return Array.from({ length: LARGE }, (_, i): NodeRecord => {
    const n = i + 1;
    const root = n > 200 && n % 11 === 7 ? `l${n - 9}` : undefined;
    return {
      kind: 'message', id: `l${n}`, fields: {
        from: who[(n * 7) % 5 % 4], at: now - (LARGE - n) * 6 * MINUTE, n, text: `${WORDS[(n * 5) % WORDS.length]} (${n})`,
        ...(root ? { thread: root, spot: `${root}/${String(n).padStart(12, '0')}` } : { line: n }),
        ...(n > 191 && (n + 9) % 11 === 7 && n + 9 <= LARGE && { replies: 1, last_n: n + 9, last_at: now - (LARGE - n - 9) * 6 * MINUTE, people: ['sam', 'lee'] }),
      },
    };
  });
}
