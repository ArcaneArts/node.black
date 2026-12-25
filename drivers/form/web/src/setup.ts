// The fields somebody sets a question up with, and what they mean to the driver.

import type { Field, Value, Values } from '@node-black/ui';
import { type Choice, type If, type Question, type Test, testsFor } from './model.ts';

/** What stands in the fields for a condition, for the driver. */
export function ifFrom(values: Values, prefix: 'show' | 'need', earlier: readonly Question[]): If | null {
  const of = earlier.find((one) => one.id === values[`${prefix}_question`]);
  if (!of) return null;
  const is = (testsFor(of).some((one) => one.is === values[`${prefix}_is_${of.id}`]) ? values[`${prefix}_is_${of.id}`] : testsFor(of)[0]?.is) as Test;
  if (is === 'filled' || is === 'empty') return { question: of.id, is };
  const value = values[`${prefix}_value_${of.id}`];
  return { question: of.id, is, value: of.type === 'yes_no' ? value !== 'no' : (value ?? null) };
}
/** And the other way round. */
export const ifTo = (when: If | undefined, prefix: 'show' | 'need'): Values => (when ? { [`${prefix}_question`]: when.question, [`${prefix}_is_${when.question}`]: when.is, [`${prefix}_value_${when.question}`]: (typeof when.value === 'boolean' ? (when.value ? 'yes' : 'no') : when.value) as Value } : {});

/** Three fields: which question, how it is looked at, and what for. */
export function condition(prefix: 'show' | 'need', name: string, earlier: readonly Question[], values: Values): Field[] {
  if (earlier.length === 0) return [];
  const of = earlier.find((one) => one.id === values[`${prefix}_question`]);
  const tests = of ? testsFor(of) : [];
  const is = tests.find((one) => one.is === values[`${prefix}_is_${of?.id}`])?.is ?? tests[0]?.is;
  const value = `${prefix}_value_${of?.id}`;
  return [
    { id: `${prefix}_question`, name, holds: { one_of: earlier.map((one) => one.id) }, options: Object.fromEntries(earlier.map((one) => [one.id, { name: one.label }])), example: 'Always' },
    ...(of && tests.length > 1 ? [{ id: `${prefix}_is_${of.id}`, usual: tests[0]?.is, name: `“${of.label}”`, holds: { one_of: tests.map((one) => one.is) }, required: true, options: Object.fromEntries(tests.map((one) => [one.is, { name: one.name }])) }] : []),
    ...(of && is !== 'filled' && is !== 'empty' ? [{
      id: value, name: of.type === 'yes_no' ? `“${of.label}” is` : 'What', required: true,
      holds: of.type === 'yes_no' ? { one_of: ['yes', 'no'] } : of.options ? { one_of: of.options.map((one) => one.id) } : of.type === 'number' ? 'number' as const : of.type === 'date' ? 'date' as const : of.type === 'time' ? 'time' as const : 'text' as const,
      ...(of.type === 'yes_no' ? { options: { yes: { name: 'Yes' }, no: { name: 'No' } } } : of.options ? { options: Object.fromEntries(of.options.map((one) => [one.id, { name: one.name }])) } : {}),
    }] : []),
  ];
}

/** Lines of a text as choices. One whose name was changed in its place stays the
 * same choice, so conditions and answers still mean it. */
export function choicesFrom(text: string, before: readonly Choice[] = []): (Choice | string)[] {
  const names = text.split('\n').map((one) => one.trim()).filter(Boolean);
  const left = before.filter((one) => !names.includes(one.name));
  return names.map((name, i) => {
    const same = before.find((one) => one.name === name);
    if (same) return same;
    const here = before[i];
    return here && left.includes(here) && names.length === before.length ? { id: here.id, name } : name;
  });
}
