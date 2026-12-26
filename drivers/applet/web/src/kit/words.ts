// Tries an app on the server, and says what it looks like in words. This is how
// an AI sees what it made. The app draws with the same React and the same table
// of components as in a browser. Only the last step is another one.
//
// Nothing here can ask for anything. It says what it `wants`, ends, and is begun
// again with the answers, until it wants nothing more. What an app would change
// is not changed. It is said, and checked by the same rules as in a browser.

import { setClock, tick } from './bare.ts';
import type { Description, Kind, OpId } from '@node-black/client';
import type { Drawn, Page } from './draw.ts';
import { type Answer, type Made, Refused, start } from './kit.ts';
import { NAMES } from './parts.ts';
import { doIn, given, lookIn, No, type Place, whyNot } from './plan.ts';
import { type App, readApp } from './read.ts';
import { clock, day } from './times.ts';

export interface Want {
  key: string;
  op: string;
  input: unknown;
}
export type Step = Readonly<Record<string, unknown>>;
export interface Input {
  text: string;
  now: number;
  /** Minutes before UTC, where whoever asks is. */
  ahead: number;
  /** What that zone is called. */
  zone?: string;
  answers: Readonly<Record<string, Answer>>;
  steps: readonly Step[];
}
export interface Output {
  /** Asked for before anything else can be said. */
  wants: Want[];
  /** What time it is in there. */
  clock: string;
  /** What is on the page, line by line. */
  screen: string[];
  /** What is wrong with the app. */
  wrong?: string;
  uses: string[];
  /** What it would have changed. */
  would: string[];
  said: string[];
  /** Steps that made no sense, and what there was instead. */
  not: string[];
}

type Item = Exclude<Drawn, string>;
let input: Input;
let out: Output;
let app: App;
let page: Page | null = null;
let tree: Drawn[] = [];
let left: Step[] = [];
const places = new Map<string, Place & { def: Kind | null }>();
/** What it wants to use and never can, whoever agrees. */
const closed = new Set<string>();

function want(op: OpId, asks: unknown): Answer | undefined {
  const key = `${op} ${JSON.stringify(asks)}`;
  const had = input.answers[key];
  if (!had && !out.wants.some((one) => one.key === key)) out.wants.push({ key, op, input: asks });
  return had;
}

export function begin(text: string): void {
  input = JSON.parse(text) as Input;
  out = { wants: [], clock: '', screen: [], uses: [], would: [], said: [], not: [] };
  left = [...input.steps];
  setClock(input.now, input.ahead, input.zone);
  out.clock = `${day(input.now)} ${clock(input.now)}${input.zone ? `, ${input.zone}` : ''}`;
  try {
    app = readApp(input.text);
  } catch (e) {
    out.wrong = (e as Error).message;
    return;
  }
  const [me, users] = [want('me', {}), want('avatars', { limit: 1000 })];
  const who = me?.ok as { user?: { id?: string }; top?: { ref?: string }; users?: string } | undefined;
  const known = { me: String(who?.user?.id ?? ''), top: who?.top?.ref, avatars: who?.users, users: new Set(((users?.ok as { items?: { id: string }[] })?.items ?? []).map((one) => one.id)) };
  for (const use of app.uses) {
    const it = want('describe', { ref: use.at });
    if (!it) continue;
    const about = it.ok as Description | undefined;
    const not = about && whyNot(about.entry, known);
    if (not) {
      closed.add(use.name);
      out.uses.push(`${use.name}: ${about.entry.name}. ${not}`);
      continue;
    }
    if (about) places.set(use.name, { ref: about.entry.ref, kind: about.entry.kind, may: use.may, def: about.kind });
    out.uses.push(about ? `${use.name}: ${about.entry.name}, ${use.may}` : `${use.name}: ${use.at} is not there, or closed to you`);
  }
  if (out.wants.length > 0) return;
  const broke = (e: Error) => { out.wrong ??= whereIn(e); };
  const place = (name: string) => {
    const it = places.get(name);
    if (it) return it;
    if (closed.has(name)) throw new Error(`An app cannot use ${name}.`);
    throw new Error(app.uses.some((one) => one.name === name) ? `${name} is not there, or closed to you.` : `There is no ${name} in \`uses\`.`);
  };
  const names = ((users?.ok as { items?: { id: string; name: string }[] })?.items ?? []).map(({ id, name }) => ({ id, name }));
  try {
    const made = (0, eval)(`(function ($h, ${NAMES.join(', ')}) { 'use strict';\n${app.code}\n})`) as Made;
    page = start(made, {
      people: names, me: String((me?.ok as { user?: { id?: string } })?.user?.id ?? ''),
      look: (name, what, asks, tell) => {
        let answer: Answer;
        try {
          const { op, input: whole } = lookIn(place(name), what, asks);
          const had = want(op, whole);
          if (!had) return () => {};
          answer = had.error === undefined ? { ok: given(what, had.ok) } : had;
        } catch (e) {
          answer = { error: (e as Error).message };
          out.not.push(`${what} of ${name}: ${(e as Error).message}`);
        }
        void Promise.resolve().then(() => tell(answer));
        return () => {};
      },
      act: async (name, action, asks, on) => {
        const it = place(name);
        for (const [field, value] of Object.entries((asks ?? {}) as object)) if (value === undefined) out.not.push(`${action} in ${name}: ${field} is undefined, so it is left out.`);
        let whole: Record<string, unknown>;
        try {
          whole = doIn(it, it.def ?? ({ actions: [] } as unknown as Kind), action, asks, on).input;
        } catch (e) {
          if (!(e instanceof No)) throw e;
          out.not.push(`${action} in ${name} was refused: ${e.message}`);
          throw new Refused(e.message);
        }
        out.would.push(`${action} in ${name}${on === undefined ? '' : `, on ${String(on)}`}: ${JSON.stringify(whole['input'])}`);
        return {};
      },
      say: (text) => out.said.push(text),
    }, (now) => { tree = now; }, broke);
  } catch (e) {
    broke(e as Error);
  }
}

/** Goes on, one bit at a time. Whoever runs this lets everything that waits run
 * after each, and stops when it says no. */
export function turn(): boolean {
  if (out.wrong !== undefined || out.wants.length > 0) return false;
  if (tick()) return true;
  const step = left.shift();
  if (!step) return false;
  void take(step);
  return true;
}

export function end(): string {
  out.screen = lines(tree);
  if (out.wrong === undefined && out.wants.length === 0 && page === null) out.wrong = 'It drew nothing.';
  return JSON.stringify(out);
}

/** What went wrong, and on which line of the app. Its code is the only one without
 * a name, and has one line in front. */
function whereIn(e: Error): string {
  const line = /(?:<input>|, <anonymous>):(\d+):\d+/.exec(e.stack ?? '')?.[1];
  const why = `${e.name === 'Error' ? '' : `${e.name}: `}${e.message}`;
  return line === undefined ? why : `Line ${Number(line) - 1}: ${why}`;
}

// Using it.

const all = (now: readonly Drawn[]): Item[] => now.flatMap((one) => (typeof one === 'string' ? [] : [one, ...all(one.inside)]));
const same = (a: unknown, b: unknown): boolean => String(a).trim().toLowerCase() === String(b).trim().toLowerCase();
const call = async (fn: unknown, ...given: unknown[]): Promise<unknown> => {
  try {
    return await page?.call((fn as { fn: string }).fn, given);
  } catch (e) {
    // In a browser the person is told, and the app goes on.
    if (e instanceof Refused) out.said.push(e.message);
    else out.wrong ??= whereIn(e as Error);
    return undefined;
  }
};

interface Thing { id: string; name: string }
/** Everything that can be named in a step: rows, cards, choices. */
const thingsOf = (one: Item): Thing[] => {
  const p = one.props as Record<string, any>;
  return (p['rows'] ?? p['items'] ?? p['options'] ?? p['tabs'] ?? (p['lanes'] as { cards: Thing[] }[] | undefined)?.flatMap((lane) => lane.cards) ?? []) as Thing[];
};

async function take(step: Step): Promise<void> {
  // What was opened last is on top, and what is in a dialog comes first.
  const now = all(tree);
  const top = [...now.filter((one) => one.part === 'Dialog').flatMap((one) => all(one.inside)), ...now];
  const no = (what: string, there: readonly unknown[]) => out.not.push(`There is no ${what} here.${there.length > 0 ? ` There ${there.length === 1 ? 'is' : 'are'} ${there.map((one) => `"${String(one)}"`).join(', ')}.` : ' There is nothing like it.'}`);
  const find = (name: unknown, has: (one: Item) => unknown): { one: Item; thing: Thing } | undefined => {
    for (const one of top) if (has(one)) { const thing = thingsOf(one).find((each) => same(each.name, name) || each.id === name); if (thing) return { one, thing }; }
    no(String(name), top.filter(has).flatMap(thingsOf).map((each) => each.name).slice(0, 30));
    return undefined;
  };
  if ('press' in step && 'on' in step) {
    const it = find(step['on'], (one) => one.props['acts']);
    const acts = ((it?.one.props['acts'] ?? []) as { label: string; does: unknown; only?: string[]; not?: string }[]).filter((one) => !one.only || one.only.map(String).includes(String(it?.thing.id)));
    const act = acts.find((one) => same(one.label, step['press']));
    if (it && act?.not) out.not.push(`"${act.label}" cannot be pressed: ${act.not}`);
    else if (it && act) await call(act.does, it.thing.id);
    else if (it) no(`${String(step['press'])} for ${it.thing.name}`, acts.map((one) => one.label));
  } else if ('press' in step) {
    // A form has buttons of its own.
    const acts = top.flatMap((one) => (one.part === 'Form' && one.props['onCancel'] ? [{ ...one, props: { label: 'Cancel', does: one.props['onCancel'] } }] : one.part === 'Act' ? [one] : []));
    const it = acts.find((one) => same(one.props['label'], step['press']));
    if (!it) no(String(step['press']), acts.map((one) => one.props['label']));
    else if (it.props['not']) out.not.push(`"${String(it.props['label'])}" cannot be pressed: ${String(it.props['not'])}`);
    else await call(it.props['does']);
  } else if ('open' in step) {
    const it = find(step['open'], (one) => one.props['onOpen']);
    if (it) await call(it.one.props['onOpen'], it.thing.id);
  } else if ('pick' in step && /^\d{4}-\d\d-\d\d$/.test(String(step['pick'])) && top.some((one) => one.part === 'PickDay')) {
    await call(top.find((one) => one.part === 'PickDay')?.props['onPick'], step['pick']);
  } else if ('pick' in step) {
    const it = find(step['pick'], (one) => one.props['onPick'] ?? one.props['onGo']);
    if (it) await call(it.one.props['onPick'] ?? it.one.props['onGo'], it.thing.id);
  } else if ('tick' in step) {
    const it = find(step['tick'], (one) => one.props['onTick']);
    if (it) await call(it.one.props['onTick'], it.thing.id, !(it.thing as Thing & { done: boolean }).done);
  } else if ('move' in step) {
    const it = find(step['move'], (one) => one.props['onMove']);
    const lane = (it?.one.props['lanes'] as Thing[] | undefined)?.find((one) => same(one.name, step['to']) || one.id === step['to']);
    if (it && lane) await call(it.one.props['onMove'], it.thing.id, lane.id);
    else if (it) no(String(step['to']), (it.one.props['lanes'] as Thing[]).map((one) => one.name));
  } else if ('switch' in step) {
    const it = top.find((one) => one.part === 'Switch' && same(one.props['name'], step['switch']));
    if (it) await call(it.props['onSwitch'], !it.props['on']);
    else no(String(step['switch']), top.filter((one) => one.part === 'Switch').map((one) => one.props['name']));
  } else if ('find' in step) {
    const it = top.find((one) => one.part === 'Find');
    if (it) await call(it.props['onFind'], String(step['find']));
    else no('search field', []);
  } else if ('fill' in step) {
    await fill(top.find((one) => one.part === 'Form'), step['fill'], no);
  } else {
    out.not.push(`${JSON.stringify(step)} is no step. There are press (with on for a row), fill, open, pick (also a day), tick, move (with to), switch and find.`);
  }
}

interface Field extends Thing { holds: string; required?: boolean; options?: Thing[]; unit?: string; help?: string }
async function fill(form: Item | undefined, values: unknown, no: (what: string, there: readonly unknown[]) => void): Promise<void> {
  if (!form) return no('form', []);
  const fields = form.props['fields'] as Field[];
  const filled: Record<string, unknown> = { ...(form.props['start'] as object | undefined) };
  for (const [name, value] of Object.entries((values ?? {}) as object)) {
    const field = fields.find((one) => one.id === name || same(one.name, name));
    if (!field) return no(`field ${name}`, fields.map((one) => one.name));
    const all = (Array.isArray(value) ? value : [value]) as unknown[];
    const { options } = field;
    if (options) {
      const found = all.map((one) => options.find((each) => each.id === one || same(each.name, one))?.id);
      const at = found.indexOf(undefined);
      if (at >= 0) return no(String(all[at]), options.map((one) => one.name));
      filled[field.id] = Array.isArray(value) ? found : found[0];
    } else if (field.holds === 'time' && typeof value === 'string') {
      const time = new Date(value).getTime();
      if (Number.isNaN(time)) return no(`time ${value}`, ['2026-12-24T09:30']);
      filled[field.id] = time;
    } else if (field.holds === 'number' && typeof value !== 'number') {
      return no(`number ${String(value)}`, ['12.5']);
    } else filled[field.id] = value;
  }
  const empty = fields.filter((one) => one.required && (filled[one.id] === undefined || filled[one.id] === null || filled[one.id] === ''));
  if (empty.length > 0) { out.not.push(`The form stays open: ${empty.map((one) => `${one.name} is needed`).join(', ')}.`); return; }
  const wrong = await call(form.props['onSave'], filled);
  if (typeof wrong === 'object' && wrong !== null && Object.keys(wrong).length > 0) out.not.push(`The form stays open: ${Object.entries(wrong).map(([id, why]) => `${fields.find((one) => one.id === id)?.name ?? id}: ${String(why)}`).join(', ')}.`);
}

// Saying it.

const WORDS = new Set(['Headline', 'Text', 'Strong', 'Tag', 'Status', 'Strip']);
/** Rows that are said. The rest is counted. */
const ROWS = 30;

const flat = (now: readonly Drawn[]): string => now.map((one) => (typeof one === 'string' ? one : one.part === 'Act' ? button(one.props) : one.part === 'Tag' ? `(${flat(one.inside)})` : flat(one.inside))).join('');
const button = (p: Record<string, unknown>): string => `[${String(p['label'])}]${p['not'] ? ` (cannot: ${String(p['not'])})` : ''}`;
const joined = (all: readonly unknown[]): string => all.filter((one) => one !== undefined && one !== null && one !== '').map(String).join(' · ');

function lines(now: readonly Drawn[]): string[] {
  const out: string[] = [];
  let line = '';
  const flush = () => { if (line.trim()) out.push(line.trim()); line = ''; };
  for (const one of now) {
    if (typeof one === 'string') { line += one; continue; }
    if (one.part === 'Strong' || one.part === 'Tag') { line += flat([one]); continue; }
    flush();
    out.push(...said(one));
  }
  flush();
  return out;
}

function said({ part, props, inside }: Item): string[] {
  const p = props as Record<string, any>;
  const under = (all: string[]): string[] => all.map((one) => `  ${one}`);
  const some = (all: readonly unknown[], say: (one: any) => string): string[] => [...all.slice(0, ROWS).map(say), ...(all.length > ROWS ? [`… and ${all.length - ROWS} more`] : [])];
  if (part === 'Headline') return [`# ${flat(inside)}`];
  if (part === 'Status') return [`${flat(inside)} (${p['tone']})`];
  if (part === 'Strip') return [`! ${joined([p['title'], flat(inside)])}`];
  if (WORDS.has(part)) return [flat(inside)];
  switch (part) {
    case 'Section': return [...(p['title'] ? [`## ${p['title']}`] : []), ...lines(inside)];
    case 'Beside': return lines(inside);
    case 'ActRow': return [inside.map((one) => flat([one])).join(' ')];
    case 'Act': return [button(p)];
    case 'Tabs': return [`Tabs "${p['label']}": ${p['tabs'].map((one: Thing) => (one.id === p['at'] ? `<${one.name}>` : one.name)).join(', ')}`];
    case 'OneOf': return [`${p['label']}: ${p['options'].map((one: Thing) => (one.id === p['value'] ? `<${one.name}>` : one.name)).join(', ')}`];
    case 'List': return [
      `List "${p['label']}", ${p['rows'].length} rows${p['columns'] ? `, with ${p['columns'].map((one: Thing) => one.name).join(', ')}` : ''}${p['onOpen'] ? ', each opens' : ''}${p['acts'] ? `, each has ${p['acts'].map(button).join(' ')}` : ''}`,
      ...under(some(p['rows'], (row) => `- ${joined([row.name, row.note, ...(row.cells ?? []), row.end, row.live?.text, row.group && `in ${row.group}`, row.gone && 'crossed out'])}`)),
    ];
    case 'Board': return [`Board "${p['label']}"${p['onMove'] ? ', cards can be moved' : ''}${p['onOpen'] ? ', each opens' : ''}${p['acts'] ? `, each has ${p['acts'].map(button).join(' ')}` : ''}`, ...p['lanes'].flatMap((lane: { name: string; cards: any[] }) => [`  ${lane.name}: ${lane.cards.length}`, ...under(under(some(lane.cards, (card) => `- ${joined([card.name, card.note, card.tags?.map((one: Thing) => one.name).join(', ')])}`)))])];
    case 'Checklist': return [`Checklist "${p['label']}"`, ...under(some(p['items'], (one) => `${one.done ? '[x]' : '[ ]'} ${one.name}`))];
    case 'Facts': return p['facts'].map((one: { name: string; value: string }) => `${one.name}: ${one.value}`);
    case 'Figure': return [joined([`${p['name']}: ${p['value']}`, p['note']])];
    case 'Trend': return [`${p['name']} over time: ${p['points'].map((one: { value: number }) => one.value).slice(-ROWS).join(', ')}`];
    case 'People': return [`People: ${p['who'].map((id: string) => ((input.answers['users {"limit":1000}']?.ok as { items: Thing[] } | undefined)?.items.find((one) => one.id === id)?.name ?? 'somebody')).join(', ')}`];
    case 'Form': return ['Form', ...under(p['fields'].map((one: Field) => `${one.name}${one.required ? '*' : ''}: ${one.options ? `one of ${one.options.map((each) => each.name).join(', ')}` : one.holds}${one.unit ? `, in ${one.unit}` : ''}${one.help ? ` (${one.help})` : ''}${p['start']?.[one.id] === undefined ? '' : ` = ${JSON.stringify(p['start'][one.id])}`}`)), `  [${p['does']}]${p['onCancel'] ? ' [Cancel]' : ''}`];
    case 'Switch': return [`${p['name']}: ${p['on'] ? 'on' : 'off'}`];
    case 'PickDay': return [`${p['label']}: ${p['value'] ?? 'no day'}`];
    case 'Find': return [`${p['label']}: "${p['value']}"`];
    case 'Dialog': return [`Dialog "${p['title']}"`, ...under(lines(inside))];
    case 'Nothing': return [`(nothing) ${joined([p['title'], flat(inside)])}`];
    case 'Loading': return ['(loading)'];
    default: return lines(inside);
  }
}
