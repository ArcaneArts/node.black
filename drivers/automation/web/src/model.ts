// An automation as the page knows it. The driver keeps the steps flat, each with
// its place and the step it is in. People see steps in steps, and so does `save`.

import type { NodeRecord } from '@node-black/client';

export interface One { what: string; is: string; value?: unknown }
/** Something that holds or not, or several of those. */
export type Cond = One | { all: Cond[] } | { any: Cond[] } | { none: Cond[] };
export type Does = 'call' | 'create' | 'write' | 'move' | 'trash' | 'restore' | 'link' | 'comment' | 'find' | 'tell' | 'wait' | 'only_if' | 'for_each';

export interface Step {
  id: string;
  does: Does;
  title?: string;
  at?: string;
  to?: string;
  action?: string;
  on?: string;
  input?: Record<string, unknown>;
  name?: string;
  kind?: string;
  text?: string;
  file?: unknown;
  record?: string;
  only?: Cond[];
  over?: string;
  who?: unknown;
  n?: number;
  unit?: string;
  until?: string;
  steps?: Step[];
}

export interface Start {
  when: 'hand' | 'happens' | 'time';
  at?: string;
  what?: string;
  kind?: string;
  record?: string;
  field?: string;
  to?: unknown;
  only?: Cond[];
  first?: number;
  every?: { n?: number; unit: string; days?: string[] };
  zone?: string;
}

/** Who it acts for, and why it does nothing at the moment. */
export interface Behind { user: string; by: string; at: number; places: string[]; closed: string[]; stopped: 'changed' | 'gone' | null }

export interface Plan { start: Start; steps: Step[]; on: boolean; behind: Behind | null }

const OURS = ['places', 'on', 'behind'];
const without = (fields: Readonly<Record<string, unknown>>, names: readonly string[]) => Object.fromEntries(Object.entries(fields).filter(([name]) => !names.includes(name)));

/** Reads what is kept. Null if nobody has said yet what it does. */
export function readPlan(records: readonly NodeRecord[]): Plan | null {
  const start = records.find((one) => one.kind === 'start');
  if (!start) return null;
  const titles = new Map(records.filter((one) => one.kind === 'title').map((one) => [one.id, String(one.fields.text)]));
  const inside = (parent: string): Step[] => records
    .filter((one) => one.kind === 'step' && (one.fields.inside ?? '') === parent)
    .sort((a, b) => Number(a.fields.pos) - Number(b.fields.pos))
    .map((one) => ({ ...without(one.fields, ['pos', 'inside']), id: one.id, ...(titles.has(one.id) && { title: titles.get(one.id) }), ...(one.fields.does === 'for_each' && { steps: inside(one.id) }) }) as unknown as Step);
  return {
    start: without(start.fields, OURS) as unknown as Start,
    steps: inside(''),
    on: start.fields.on === true,
    behind: (start.fields.behind as Behind | null | undefined) ?? null,
  };
}

/** Every step, also those in others, in the order they are done. */
export const allSteps = (steps: readonly Step[]): Step[] => steps.flatMap((one) => [one, ...allSteps(one.steps ?? [])]);

/** The first ID that no step has. */
export function freeId(steps: readonly Step[]): string {
  const taken = new Set(allSteps(steps).map((one) => one.id));
  let n = 1;
  while (taken.has(`s${n}`)) n += 1;
  return `s${n}`;
}

/** The same steps with one of them different, or gone if `to` gives null. */
export const withStep = (steps: readonly Step[], id: string, to: (step: Step) => Step | null): Step[] => steps.flatMap((one) => {
  const now = one.id === id ? to(one) : one;
  return now ? [now.steps ? { ...now, steps: withStep(now.steps, id, to) } : now] : [];
});

/** Adds a step at the end, or at the end of what is done for each thing. */
export const addStep = (steps: readonly Step[], step: Step, inside?: string): Step[] => (
  inside ? withStep(steps, inside, (one) => ({ ...one, steps: [...(one.steps ?? []), step] })) : [...steps, step]
);

/** Moves a step up or down among those beside it. */
export function moveStep(steps: readonly Step[], id: string, by: -1 | 1): Step[] {
  const at = steps.findIndex((one) => one.id === id);
  if (at < 0) return steps.map((one) => (one.steps ? { ...one, steps: moveStep(one.steps, id, by) } : one));
  const to = at + by;
  const out = [...steps];
  const [one] = out.splice(at, 1);
  if (!one || to < 0 || to > out.length) return [...steps];
  out.splice(to, 0, one);
  return out;
}

const mentioned = (value: unknown): string[] => (
  typeof value === 'string' ? [...value.matchAll(/\{(\w+)[.|}]/g)].map((one) => one[1] ?? '')
    : Array.isArray(value) ? value.flatMap(mentioned)
      : value !== null && typeof value === 'object' ? Object.values(value).flatMap(mentioned) : []
);

/** The first step that uses another one before that has been done, after moving
 * or removing something. The driver refuses this as well, in fewer words. */
export function outOfOrder(steps: readonly Step[], known: readonly string[] = ['start', 'run']): { step: Step; needs: string } | null {
  const names = [...known];
  for (const step of steps) {
    const { steps: inner, ...own } = step;
    const needs = mentioned(own).find((name) => !names.includes(name) && !(step.does === 'find' && name === 'each'));
    if (needs) return { step, needs };
    const deeper = inner && outOfOrder(inner, [...names, 'each']);
    if (deeper) return deeper;
    names.push(step.id);
  }
  return null;
}
