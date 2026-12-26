// An automation as a sentence. Whoever reads the page should not have to know
// what an action or a field is.

import type { Cond, Does, Start, Step } from './model.ts';

/** What things are called. `place` is a node by its ref, or nothing if this
 * person cannot open it. */
export interface Names {
  place: (ref: string) => string | undefined;
  action: (ref: string, action: string) => string | undefined;
  person: (id: string) => string | undefined;
  /** What a field of whatever starts it is called. */
  field?: (id: string) => string | undefined;
  /** What a value of an action is called. */
  value?: (ref: string, action: string, id: string) => string | undefined;
}

const SOMEWHERE = 'a place you cannot open';
const HAPPENS: Record<string, string> = {
  made: 'something is made', wrote: 'something is changed', moved: 'something is moved', shared: 'something is shared',
  trashed: 'something goes to the trash', restored: 'something comes back from the trash',
};
const DID: Record<string, string> = { added: 'arrives', changed: 'changes', removed: 'is removed' };
export const IS: Record<string, string> = {
  is: 'is', is_not: 'is not', has: 'has', has_not: 'does not have', one_of: 'is one of', starts: 'starts with', ends: 'ends with',
  above: 'is above', below: 'is below', at_least: 'is at least', at_most: 'is at most', empty: 'is empty', filled: 'is there',
};
const DAYS: Record<string, string> = { mon: 'Monday', tue: 'Tuesday', wed: 'Wednesday', thu: 'Thursday', fri: 'Friday', sat: 'Saturday', sun: 'Sunday' };

const and = (all: readonly string[]): string => (all.length < 2 ? all.join('') : `${all.slice(0, -1).join(', ')} and ${all.at(-1)}`);
const an = (word: string): string => `${/^[aeiou]/i.test(word) ? 'an' : 'a'} ${word}`;
const words = (id: string): string => id.replaceAll('_', ' ');

/** A value in braces, the way people would say it. `field` knows what the fields of
 * whatever started it are called. */
export function sayValue(value: unknown, field?: Names['field']): string {
  if (Array.isArray(value)) return and(value.map((one) => sayValue(one, field)));
  // Values in values as well. What is left out here is what nobody sees before they
  // let it act for them.
  if (value !== null && typeof value === 'object') {
    const all = Object.entries(value);
    const [[only, one] = []] = all;
    if (all.length === 1 && (only === 'file' || only === 'files')) return sayValue(one, field);
    return all.map(([name, one]) => [name, sayValue(one, field)]).filter(([, one]) => one !== '').map(([name, one]) => `${words(String(name))} ${one}`).join(', ');
  }
  return String(value ?? '').replace(/\{(\w+)(?:\.([\w.]+))?((?:\|\w+)*)\}/g, (_, of: string, id: string | undefined, how: string) => {
    if (of === 'run') return 'the day it runs';
    if (how.includes('|count')) return 'how many';
    if (id === undefined && how.includes('|link')) return of === 'each' ? 'a link to each' : of === 'start' ? 'a link to it' : 'a link to what was made';
    if (id === 'attached') return 'its files';
    if (id && id !== 'ref') return (of === 'start' && field?.(id)?.toLowerCase()) || words(id.split('.').at(-1) ?? id);
    return of === 'each' ? 'each of them' : of === 'start' ? 'it' : 'what was made';
  });
}

const or = (all: readonly string[]): string => (all.length < 2 ? all.join('') : `${all.slice(0, -1).join(', ')} or ${all.at(-1)}`);

/** What a condition compares with. Words that somebody typed are in quotes, or
 * nobody sees where they end. */
const compared = (value: unknown): string => {
  if (Array.isArray(value)) return or(value.map(compared));
  return typeof value === 'string' && value !== '' && !value.includes('{') && Number.isNaN(Number(value)) ? `"${value}"` : sayValue(value);
};

/** The same the other way round, for what must not be. */
const NOT: Record<string, string> = {
  is: 'is not', is_not: 'is', has: 'does not have', has_not: 'has', starts: 'does not start with', ends: 'does not end with', empty: 'is there', filled: 'is empty',
};

export function sayCond(cond: Cond): string {
  if ('all' in cond) return and(cond.all.map(sayCond));
  if ('any' in cond) {
    // The same about one thing several times is said once.
    const [first] = cond.any;
    const same = first !== undefined && 'what' in first && cond.any.every((one) => 'what' in one && one.what === first.what && one.is === first.is && one.value !== true);
    if (same && cond.any.length > 1 && first.is !== 'empty' && first.is !== 'filled') return `${sayValue(first.what)} ${IS[first.is] ?? first.is} ${or(cond.any.map((one) => compared('value' in one ? one.value : undefined)))}`;
    return cond.any.map(sayCond).join(' or ');
  }
  if ('none' in cond) {
    const [only] = cond.none;
    if (cond.none.length === 1 && only && 'what' in only && only.value !== true && only.is in NOT) return `${sayValue(only.what)} ${NOT[only.is]}${only.is === 'empty' || only.is === 'filled' ? '' : ` ${compared(only.value)}`}`;
    return `not: ${cond.none.map(sayCond).join(' or ')}`;
  }
  const { what, is, value } = cond;
  // A day is before another one, and not below it.
  const day = typeof value === 'string' && value.startsWith('{run.') && { above: 'is after', below: 'is before' }[is];
  if (day) return `${sayValue(what)} ${day} ${sayValue(value)}`;
  // A yes or no reads better without the word for it.
  if (value === true && (is === 'is' || is === 'is_not')) return `it is ${is === 'is' ? '' : 'not '}${sayValue(what)}`;
  return `${sayValue(what)} ${IS[is] ?? is}${is === 'empty' || is === 'filled' ? '' : ` ${compared(value)}`}`;
}

function sayEvery({ n = 1, unit, days = [] }: NonNullable<Start['every']>): string {
  const often = n === 1 ? `every ${unit.replace(/s$/, '')}` : `every ${n} ${unit}`;
  return days.length > 0 ? `${often} on ${and(days.map((one) => DAYS[one] ?? one))}` : often;
}

const WORKING = 'mon tue wed thu fri';
/** What starts it, without the "When". `clock` is only the time of day. */
export function sayStart(start: Start, names: Names, when: (at: number) => string, clock: (at: number) => string = when): string {
  const only = (start.only ?? []).map(sayCond);
  const ifs = only.length > 0 ? `, if ${and(only)}` : '';
  if (start.when === 'hand') return `somebody presses Run now${ifs}`;
  const { every } = start;
  if (start.when === 'time' && every?.days?.length && every.unit.startsWith('week') && (every.n ?? 1) === 1) {
    const days = every.days.join(' ') === WORKING ? 'working day' : or(every.days.map((one) => DAYS[one] ?? one));
    return `it is ${clock(start.first ?? 0)} on a ${days}${ifs}`;
  }
  if (start.when === 'time') return `it is ${when(start.first ?? 0)}${start.every ? `, and ${sayEvery(start.every)}` : ''}${ifs}`;
  const place = names.place(start.at ?? '') ?? SOMEWHERE;
  const what = start.what ?? '';
  if (what in HAPPENS) return `${HAPPENS[what]} in ${place}${ifs}`;
  const record = an(words(start.record || 'thing'));
  const field = start.field ? `${words(start.field)} of ${record} changes${start.to === undefined || start.to === null ? '' : ` to ${sayValue(start.to)}`}` : `${record} ${DID[what] ?? what}`;
  return `${field} in ${place}${ifs}`;
}

/** A file that a step takes along, by its name. */
const sayFile = (file: unknown, names: Names): string => {
  const at = typeof file === 'object' && file !== null && 'ref' in file ? file.ref : file;
  if (typeof at !== 'string' || !at.startsWith('node:')) return sayValue(file);
  return names.place(at.split(/[#/]/)[0] ?? at) ?? 'a file you cannot open';
};
/** The same for every file somewhere in a value. */
const withFiles = (value: unknown, names: Names): unknown => {
  if (Array.isArray(value)) return value.map((one) => withFiles(one, names));
  if (typeof value !== 'object' || value === null) return value;
  return Object.fromEntries(Object.entries(value).map(([name, one]) => [name, name === 'file' ? sayFile(one, names) : name === 'files' && Array.isArray(one) ? one.map((each) => sayFile(each, names)) : withFiles(one, names)]));
};

/** What a step does. */
export function sayStep(step: Step, names: Names): string {
  const place = (ref: string | undefined): string => (!ref ? '' : ref.startsWith('{') ? sayValue(ref) : names.place(ref) ?? SOMEWHERE);
  switch (step.does) {
    case 'call': return `${names.action(step.at ?? '', step.action ?? '') ?? words(step.action ?? '')} in ${place(step.at)}`;
    case 'create': return step.file === undefined ? `Make ${sayValue(step.name)} in ${place(step.at)}` : `Keep ${sayFile(step.file, names)} in ${place(step.at)}`;
    case 'write': return `Write ${place(step.at)}`;
    case 'move': return step.to ? `Move ${place(step.at)} to ${place(step.to)}` : `Rename ${place(step.at)}`;
    case 'trash': return `Put ${place(step.at)} in the trash`;
    case 'restore': return `Take ${place(step.at)} out of the trash`;
    case 'link': return `Link ${place(step.at)} in ${place(step.to)}`;
    case 'comment': return `Comment on ${place(step.at)}`;
    case 'find': return `Find ${words(step.record ?? 'things')}s in ${place(step.at)}`;
    case 'tell': {
      const who = (Array.isArray(step.who) ? step.who : [step.who]).map((one) => names.person(String(one)) ?? sayValue(one));
      return `Tell ${and(who)}: ${sayValue(step.text)}`;
    }
    case 'wait': return step.until ? `Wait until ${sayValue(step.until)}` : `Wait ${step.n} ${step.n === 1 ? (step.unit ?? '').replace(/s$/, '') : step.unit}`;
    case 'only_if': return `Go on only if ${and((step.only ?? []).map(sayCond))}`;
    case 'for_each': return `For each of ${sayValue(step.over)}`;
  }
}

/** "Text, in Markdown" is for whoever fills it in. */
const named = (name: string): string => name.split(',')[0] ?? name;

/** What goes into a step, with where it comes from. Whoever turns it on should not
 * have to open each step to see what it passes on. */
export function sayInput(step: Step, names: Names): string {
  const own: Partial<Record<Does, [string, unknown][]>> = {
    call: Object.entries(step.input ?? {}).map(([id, value]) => [named(names.value?.(step.at ?? '', step.action ?? '', id) ?? words(id)), withFiles(value, names)]),
    create: [['Text', step.text], ['Kind', step.kind], ...Object.entries(step.input ?? {}).map(([id, value]): [string, unknown] => [words(id), withFiles(value, names)]), ...(step.file === undefined || step.name === '{each.name}' ? [] : [['Name', step.name] as [string, unknown]])],
    write: [['Text', step.text], ['With what is in', step.file === undefined || step.file === null ? undefined : sayFile(step.file, names)]],
    comment: [['Text', step.text]], move: [['Name', step.name]], link: [['Name', step.name]],
    find: [['Only if', step.only && step.only.length > 0 ? and(step.only.map(sayCond)) : undefined]],
  };
  const given = own[step.does] ?? [];
  // On one line, and without the marks of a quote.
  const said = given.map(([name, value]) => [name, sayValue(value, names.field).replace(/^>\s?/gm, '').replace(/\s*\n\s*/g, ' ').trim()] as const).filter(([, value]) => value !== '');
  return [...(step.on ? [`On ${sayValue(step.on)}`] : []), ...said.map(([name, value]) => `${name}: ${value}`)].join(', ');
}

/** Why a run ended the way it did, in words for everybody who can open it. */
export function sayError(error: string, field?: string | null): string {
  const said: Record<string, string> = {
    no_access: 'Whoever it acts for cannot do that there', not_found: 'Something it needs is gone', bad_input: field ? `${words(field)} was not accepted` : 'A value was not accepted',
    refused: 'It was refused', taken: 'The name is taken', full: 'There is no room left', unavailable: 'Something did not answer, also after several tries', unsupported: 'That is not possible there',
    changed: 'It was changed meanwhile', gone: 'Whoever turned it on has no access any more', off: 'It was turned off', by_hand: 'Somebody stopped it',
    circles: 'It goes round in circles with others', too_many: 'Too much happened at once, and some was left out',
  };
  return said[error] ?? 'Something went wrong';
}
