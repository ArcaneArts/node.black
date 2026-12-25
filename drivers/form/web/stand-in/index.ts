// Forms of the made-up organization, for trying the screens without a server. The
// driver itself is played by a few lines, as far as screens need.

import type { Change, Manifest, NodeRecord } from '@node-black/client';
import type { PlayedDriver, Seed, World } from '@node-black/client/stand-in';
import { numberIn } from '../src/answers.ts';
import { askedNow, isEmpty, type Question, readQuestion } from '../src/model.ts';
import manifest from './manifest.json' with { type: 'json' };

type Fields = Record<string, unknown>;
const HOUR = 3_600_000;
const place = (n: number): string => n.toString(36).padStart(6, '0');
const question = (id: string, label: string, type: string, more: Fields = {}): NodeRecord => ({ kind: 'question', id, fields: { label, type, ...more } });
const choices = (...names: string[]) => names.map((name) => ({ id: name.toLowerCase().replaceAll(' ', '_'), name }));

const DAY: readonly NodeRecord[] = [
  question('name', 'Your name', 'text', { must: true }),
  question('coming', 'Do you come to the harbor day?', 'yes_no', { must: true }),
  question('how_many', 'How many are you?', 'number', { help: 'With children', show: { question: 'coming', is: 'is', value: true } }),
  question('food', 'What do you eat?', 'several_of', { options: choices('Fish', 'Soup', 'Something without meat'), show: { question: 'coming', is: 'is', value: true } }),
  question('boat', 'Which boat do you want to go out on?', 'one_of', { options: choices('The small one', 'The ferry', 'None'), show: { question: 'coming', is: 'is', value: true } }),
  question('from', 'When do you arrive?', 'time', { show: { question: 'coming', is: 'is', value: true } }),
  question('photos', 'Photos from last year', 'files', { help: 'We hang them up in the shed' }),
  question('more', 'Anything else?', 'long_text'),
].map((one, i) => ({ ...one, fields: { ...one.fields, pos: place(i + 1) } }));
const asked = (all: readonly NodeRecord[], values: Fields) => askedNow(all.map(readQuestion), values).map(({ question: { show: _, need: __, help: ___, ...rest } }) => rest);

const PHOTO = 'pier 2025.svg';
const PIER = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 200"><rect width="320" height="200" fill="#c9dbe6"/><rect y="120" width="320" height="80" fill="#4d7f97"/><path d="M40 112h180v10H40z M60 122v50 M110 122v50 M160 122v50 M205 122v50" fill="#6b4f3a" stroke="#6b4f3a" stroke-width="7"/><circle cx="262" cy="48" r="20" fill="#fff3cf"/></svg>';
type Made = [id: string, by: string | undefined, hours: number, values: Fields];
const CAME: readonly Made[] = [
  ['a1', undefined, 2, { name: 'Rosa Blum', coming: true, how_many: 4, food: ['fish', 'soup'], boat: 'the_ferry', photos: [{ blob: 'pier-photo', name: PHOTO }], more: 'We bring a cake.\nIs there a fridge?' }],
  ['a2', 'lee', 5, { name: 'Lee', coming: true, how_many: 1, food: ['something_without_meat'], boat: 'none' }],
  ['a3', undefined, 26, { name: 'Family Okafor', coming: true, how_many: 6, food: ['fish', 'something_without_meat'], boat: 'the_ferry', more: 'Two of us need a ramp.' }],
  ['a4', undefined, 27, { name: 'Tom', coming: false, more: '=HYPERLINK("http://example.com") <b>hello</b>' }],
  ['a5', 'dana', 30, { name: 'Dana', coming: true, how_many: 2, food: ['soup'], boat: 'the_small_one' }],
];
const answersAt = (now: number): NodeRecord[] => CAME.map(([id, by, hours, values]) => ({
  kind: 'answer', id, fields: { at: Math.floor((now - hours * HOUR) / 1000), sent: now - hours * HOUR, label: values.name, asked: asked(DAY, values), values, ...(by && { by }), ...(Array.isArray(values.photos) && { files: (values.photos as { blob: string }[]).map((one) => one.blob) }) },
}));

const seeds = (now: number): Seed[] => [
  { id: 'harbor-day', name: 'harbor day', kind: 'form', parent: 'boathouse', by: 'sam', lists: { [`Rosa Blum ${Math.floor((now - 2 * HOUR) / 1000).toString(36)}/${PHOTO}`]: PIER }, at: now - 2 * HOUR, made: now - 200 * HOUR, records: [{ kind: 'about', id: 'about', fields: { by: 'sam', intro: 'We open the harbor on **14 January**. Tell us whether you come, so that there is enough soup.', thanks: 'See you at the harbor. Bring something warm.' } }, ...DAY, ...answersAt(now)] },
  { id: 'lend-a-boat', name: 'lend a boat', kind: 'form', parent: 'boathouse', by: 'dana', at: now - 60 * HOUR, records: [
    { kind: 'about', id: 'about', fields: { by: 'dana', closed: true, closed_text: 'All boats are out until March.' } },
    question('who', 'Who takes it?', 'text', { must: true, pos: place(1) }), question('calendar', 'Which calendar does it go in?', 'node', { kind: 'calendar', pos: place(2) }),
  ] },
];

const byPlace = (a: NodeRecord, b: NodeRecord): number => (String(a.fields.pos) < String(b.fields.pos) ? -1 : 1);
const bad = (field: string, why: string): never => { throw Object.assign(new Error(why), { problem: { error: 'bad_input', field, why } }); };

const act: NonNullable<PlayedDriver['act']> = ({ action, on, input }, { records, now, me, newId }) => {
  const all = records.filter((one) => one.kind === 'question').toSorted(byPlace);
  const about = records.find((one) => one.kind === 'about')?.fields ?? {};
  const questions = all.map(readQuestion);
  const spot = (id: string): string => {
    const others = all.filter((one) => one.id !== id);
    const find = (name: unknown) => others.findIndex((one) => one.id === name);
    const to = input.before ? find(input.before) : input.after ? find(input.after) + 1 : others.length;
    const [low, high] = [String(others[to - 1]?.fields.pos ?? '0'), String(others[to]?.fields.pos ?? '')];
    return high === '' ? `${low}m` : `${low.padEnd(high.length, '0')}${low.length >= high.length ? 'm' : ''}`;
  };
  switch (action) {
    case 'show_form':
      return { reply: about.closed === true ? { name: '', closed: true, text: about.closed_text ?? '' } : { name: '', closed: false, intro: about.intro ?? '', questions } };
    case 'my_answer': {
      const mine = records.filter((one) => one.kind === 'answer' && one.fields.by === me).toSorted((a, b) => Number(b.fields.at) - Number(a.fields.at))[0];
      const sent = Number(mine?.fields.sent ?? 0);
      return { reply: mine && sent > now - HOUR ? { answer: mine.id, values: mine.fields.values, until: sent + HOUR } : null };
    }
    case 'fill_in': {
      const values = input.values as Fields;
      const now_ = askedNow(questions, values);
      const missing = now_.find((one) => one.needed && isEmpty(values[one.question.id]));
      if (missing) bad(missing.question.id, 'needs an answer');
      const kept = Object.fromEntries(now_.flatMap(({ question: { id } }) => (isEmpty(values[id]) ? [] : [[id, values[id]]])));
      const label = questions.filter((one) => one.type === 'text').map((one) => kept[one.id]).find((one) => typeof one === 'string');
      const before = records.find((one) => one.id === input.answer);
      const id = before?.id ?? newId();
      const sent = Number(before?.fields.sent ?? now);
      const answer: NodeRecord = { kind: 'answer', id, fields: { at: before?.fields.at ?? Math.floor(now / 1000) + records.length, sent, by: me, label: label ?? null, asked: asked(all, kept), values: kept, files: input.files ?? null, ...(before && { changed: now }) } };
      return { changes: [{ put: answer }], said: 'filled it in', reply: { answer: id, until: sent + HOUR, thanks: about.thanks ?? '' } };
    }
    case 'add_question': {
      const id = newId();
      const { after: _, before: __, options, ...rest } = input;
      return { changes: [{ put: { kind: 'question', id, fields: { ...rest, ...(Array.isArray(options) && { options: options.map((one: unknown) => (typeof one === 'string' ? { id: `${newId()}`, name: one } : one)) }), pos: spot(id) } } }], said: 'added the question {label}', values: { label: input.label }, reply: { id } };
    }
    case 'change_question':
      return { changes: [{ patch: { kind: 'question', id: on?.id ?? '', fields: { ...input, ...(Array.isArray(input.options) && { options: input.options.map((one: unknown) => (typeof one === 'string' ? { id: `${newId()}`, name: one } : one)) }) } } }], said: 'changed the question {label}', values: { label: on?.fields.label } };
    case 'move_question':
      return { changes: [{ patch: { kind: 'question', id: on?.id ?? '', fields: { pos: spot(on?.id ?? '') } } }], said: 'moved the question {label}', values: { label: on?.fields.label } };
    case 'remove_question': case 'remove_answer':
      return { changes: [{ remove: { kind: action === 'remove_answer' ? 'answer' : 'question', id: on?.id ?? '' } }], said: 'removed {label}', values: { label: on?.fields.label ?? 'an answer' } };
    case 'change_form':
      return { changes: [{ put: { kind: 'about', id: 'about', fields: Object.fromEntries(Object.entries({ ...about, ...input }).filter(([, value]) => value !== null)) } }] satisfies Change[], said: 'changed the form' };
    case 'tell_me':
      return { changes: [{ put: { kind: 'bell', id: 'me', fields: { on: input.on } } }] };
    default:
      return {};
  }
};

export const form: PlayedDriver = {
  manifest: manifest as unknown as Manifest,
  act,
  create: (_, { me }) => ({ changes: [{ put: { kind: 'about', id: 'about', fields: { by: me } } }] }),
  status: ({ records }) => ({ stats: [{ id: 'answers', name: 'Answers', count: records.filter((one) => one.kind === 'answer').length }], health: 'fine' }),
  blobAt: (path, { records }) => {
    const number = numberIn(path);
    const answer = records.find((one) => one.kind === 'answer' && one.fields.at === number);
    const name = path.split('/')[1];
    return Object.values((answer?.fields.values ?? {}) as Fields).flatMap((one) => (Array.isArray(one) ? one : [])).find((one: { name?: string }) => one.name === name)?.blob;
  },
};

/** The made-up organization with two forms in it. */
export const withForms = (world: World, { now }: { now: number }): World => ({
  ...world,
  nodes: [...world.nodes, ...seeds(now)],
  drivers: [...world.drivers.filter((one) => one.manifest.id !== 'form'), form],
});
export type { Question };
