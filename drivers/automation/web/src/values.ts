// What can be put into a step: fields of what started it and what earlier steps
// made. Nobody has to know how a value is written.

import type { FieldDef, Holds, Kind } from '@node-black/client';
import type { Plan, Start, Step } from './model.ts';
import { sayStep, type Names } from './say.ts';

export interface Put { text: string; name: string; group: string }

/** The kind of every place it uses, by the ref of the node. */
export type KindsAt = Readonly<Record<string, Kind | undefined>>;

const holdsText = (holds: Holds): boolean => (typeof holds === 'object' && 'many' in holds ? holdsText(holds.many) : holds !== 'any' && holds !== 'blob' && holds !== 'secret' && holds !== 'bool');

/** The value of a field, written so that it reads well in a text. */
const written = (of: string, field: FieldDef): string => `{${of}.${field.id}${field.holds === 'time' ? '|moment' : ''}}`;

/** The type of record that starts it, with its fields. */
export const startRecord = (start: Start, kinds: KindsAt) => (start.when === 'happens' && start.record ? kinds[start.at ?? '']?.records.find((one) => one.id === start.record) : undefined);

/** Everything that is known before one step, or at the end if it is a new one. */
export function putsBefore(plan: Plan, kinds: KindsAt, names: Names, step?: string, inside?: string): Put[] {
  const { start } = plan;
  const puts: Put[] = [];
  const record = startRecord(start, kinds);
  if (start.when === 'happens') {
    for (const field of record?.fields ?? []) if (holdsText(field.holds) && !field.worked_out) puts.push({ text: written('start', field), name: field.name, group: 'start' });
    if (!record) puts.push({ text: '{start.name}', name: 'Its name', group: 'start' });
    puts.push({ text: '{start|link}', name: 'A link to it', group: 'start' });
  }
  const add = (steps: readonly Step[]): boolean => {
    for (const one of steps) {
      if (one.id === step) return true;
      const called = one.title || sayStep(one, names);
      if (one.does === 'for_each') {
        const within = one.id === inside || one.steps?.some((it) => it.id === step);
        if (within) {
          puts.push({ text: '{each.name}', name: 'Name of each', group: one.id }, { text: '{each|link}', name: 'A link to each', group: one.id });
          add(one.steps ?? []);
          return true;
        }
      } else if (one.does === 'find') {
        puts.push({ text: `{${one.id}|count}`, name: `How many: ${called}`, group: one.id });
        for (const field of kinds[one.at ?? '']?.records.find((it) => it.id === one.record)?.fields.slice(0, 8) ?? []) if (holdsText(field.holds) && !field.worked_out) puts.push({ text: `{${one.id}.${field.id}}`, name: `${field.name} of each: ${called}`, group: one.id });
      } else if (['call', 'create', 'link', 'comment'].includes(one.does)) {
        puts.push({ text: `{${one.id}|link}`, name: `A link to: ${called}`, group: one.id });
      }
    }
    return false;
  };
  add(plan.steps);
  puts.push({ text: '{run.at|day}', name: 'The day it runs', group: 'run' });
  return puts;
}

/** Things that an action can be used on: a record that started it, or that a step
 * before made. */
export const thingsBefore = (plan: Plan, names: Names, step?: string): Put[] => {
  const out: Put[] = plan.start.when === 'happens' ? [{ text: '{start.ref}', name: 'What started it', group: 'start' }] : [];
  for (const one of plan.steps) {
    if (one.id === step) break;
    if (['call', 'create', 'link'].includes(one.does)) out.push({ text: `{${one.id}.ref}`, name: `What this made: ${one.title || sayStep(one, names)}`, group: one.id });
  }
  return out;
};
