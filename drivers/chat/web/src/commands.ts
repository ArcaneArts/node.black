// `/launch quick_add Launch call tomorrow 15:00`: the actions of the things beside a
// channel, used from the talk. The chat driver never hears of them. This only
// reads. It draws nothing and asks nothing.

import type { ActionDef, Entry, FieldDef, Kind, Level } from '@node-black/client';

export interface Command {
  node: Entry;
  kind: Kind;
  action: ActionDef;
  /** What somebody writes after the slash: `launch add`. */
  words: string;
}

const RANK: Record<Level, number> = { read: 1, write: 2, admin: 3 };
/** What nobody can write in a line, or fill in without knowing the driver. */
const hidden = ({ holds }: FieldDef): boolean => holds === 'any' || holds === 'blob' || holds === 'secret' || (typeof holds === 'object' && 'many' in holds && ['any', 'blob', 'node'].includes(holds.many as string));

const needed = ({ input }: ActionDef): FieldDef[] => input.filter((field) => field.required);
/** Its driver lists what people use most at the top. If that wants several
 * things, the first one that a single line fills goes before it: a sentence for
 * a calendar, in place of a title and an exact time. */
function lineFirst(actions: readonly ActionDef[]): readonly ActionDef[] {
  if (!actions[0] || needed(actions[0]).length < 2) return actions;
  const line = actions.find((one) => needed(one).length === 1 && needed(one)[0]?.holds === 'text');
  return line ? [line, ...actions.filter((one) => one !== line)] : actions;
}

/** Everything that can be written after a slash, the first action of each thing
 * first. */
export function commandsOf(nodes: readonly Entry[], kindOf: (id: string) => Kind | undefined): Command[] {
  const all = nodes.map((node) => {
    const kind = kindOf(node.kind);
    const mine = node.level === null ? 0 : RANK[node.level];
    const fits = (action: ActionDef) => action.on === null && !action.below && action.needs !== 'read' && RANK[action.needs] <= mine && !action.input.some((field) => field.required && hidden(field));
    return kind ? lineFirst(kind.actions.filter(fits)).map((action): Command => ({ node, kind, action, words: `${node.name} ${action.id}` })) : [];
  });
  const most = Math.max(0, ...all.map((one) => one.length));
  return Array.from({ length: most }, (_, i) => all.flatMap((one) => one[i] ?? [])).flat();
}

const low = (text: string) => text.toLowerCase();
/** Those that fit what was typed so far, in the name of the thing or in what it
 * does. With nothing typed, one for each thing. */
export function matching(all: readonly Command[], typed: string): Command[] {
  const like = low(typed);
  if (!like) return all.filter((one, i) => all.findIndex((each) => each.node.ref === one.node.ref) === i);
  const starts = (text: string) => low(text).split(/[\s_/-]+/).some((word) => word.startsWith(like)) || low(text).startsWith(like);
  return [...all.filter((one) => starts(one.node.name)), ...all.filter((one) => !starts(one.node.name) && (starts(one.action.id) || starts(one.action.name)))];
}

/** The command a line begins with, and what comes after it. */
export function commandIn(text: string, all: readonly Command[]): { command: Command; rest: string } | undefined {
  if (!text.startsWith('/')) return undefined;
  const line = text.slice(1);
  const fits = all.filter(({ words }) => low(line).startsWith(low(words)) && /^(\s|$)/.test(line.slice(words.length)));
  // `launch add` and `launch add_many` begin alike, and so can two names.
  const [command] = fits.sort((a, b) => b.words.length - a.words.length);
  return command && { command, rest: line.slice(command.words.length).trim() };
}

type Filled = Record<string, string | number | boolean>;
const TRUE = ['yes', 'true', 'on', '1'];
const FALSE = ['no', 'false', 'off', '0'];

/** One value in the form its field wants, or undefined if it does not fit. */
function valueOf({ holds }: FieldDef, text: string): string | number | boolean | undefined {
  if (holds === 'text') return text;
  if (holds === 'number') return /^-?\d+([.,]\d+)?$/.test(text) ? Number(text.replace(',', '.')) : undefined;
  if (holds === 'bool') return TRUE.includes(low(text)) ? true : FALSE.includes(low(text)) ? false : undefined;
  if (holds === 'date') return /^\d{4}-\d{2}-\d{2}$/.test(text) ? text : undefined;
  if (typeof holds === 'object' && 'one_of' in holds) return holds.one_of.find((one) => low(one) === low(text));
  return undefined;
}

/** Fills the fields of an action from what was written: words in quotes and
 * `name: value` first, and what is left goes to the next field that has to be
 * there. `whole` if nothing is missing and nothing is left over. */
export function fill(fields: readonly FieldDef[], rest: string): { values: Filled; whole: boolean } {
  const values: Filled = {};
  let over = false;
  const open = () => fields.filter((field) => !hidden(field) && !(field.id in values));
  const next = (): FieldDef | undefined => open().find((field) => field.required) ?? open().find(({ holds }) => holds === 'text');
  const give = (field: FieldDef | undefined, text: string) => {
    const value = field && valueOf(field, text);
    if (field && value !== undefined) values[field.id] = value;
    else over = true;
  };
  // `where: "the jetty"`, `where: jetty`
  let left = rest.replace(/(^|\s)([\p{L}\w]+):\s*("[^"]*"|“[^”]*”|\S+)/gu, (all, before: string, name: string, value: string) => {
    const field = open().find((one) => low(one.id) === low(name) || low(one.name) === low(name));
    if (!field) return all;
    give(field, value.replace(/^["“]|["”]$/g, ''));
    return before;
  });
  const quoted: string[] = [];
  left = left.replace(/"([^"]*)"|“([^”]*)”/g, (_, one: string | undefined, two: string | undefined) => { quoted.push(one ?? two ?? ''); return ' '; }).replace(/\s+/g, ' ').trim();
  for (const one of quoted) give(next(), one);
  if (left) give(next(), left);
  return { values, whole: !over && fields.every((field) => !field.required || field.id in values) };
}
