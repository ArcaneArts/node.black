// What a form asks and what somebody answered, as the driver keeps it. The rules
// for when something is asked are the same as in `question.rs`, and the driver has
// the last word.

import type { NodeRecord } from '@node-black/client';

export const TYPES = ['text', 'long_text', 'number', 'date', 'time', 'yes_no', 'one_of', 'several_of', 'files', 'node'] as const;
export type Type = (typeof TYPES)[number];
export type Test = 'is' | 'is_not' | 'has' | 'above' | 'below' | 'filled' | 'empty';
export interface If {
  question: string;
  is: Test;
  value?: unknown;
}
export interface Choice {
  id: string;
  name: string;
}
export interface Question {
  id: string;
  label: string;
  type: Type;
  help?: string;
  must?: boolean;
  options?: readonly Choice[];
  /** The kind of node to choose. Any, if it is left out. */
  kind?: string;
  show?: If;
  need?: If;
}
export interface Sent {
  blob: string;
  name: string;
}
export type Answers = Readonly<Record<string, unknown>>;

const isType = (type: unknown): type is Type => TYPES.some((one) => one === type);
const some = <T>(value: T | null | undefined): value is T => value !== null && value !== undefined;

export function readQuestion({ id, fields }: Pick<NodeRecord, 'id' | 'fields'>): Question {
  const { label, type, help, must, options, kind, show, need } = fields as Record<string, unknown>;
  return {
    id, label: String(label ?? ''), type: isType(type) ? type : 'text', must: must === true,
    ...(typeof help === 'string' && { help }), ...(Array.isArray(options) && { options: options as Choice[] }), ...(typeof kind === 'string' && { kind }),
    ...(some(show) && { show: show as If }), ...(some(need) && { need: need as If }),
  };
}

/** The questions an answer was given to, as they were then. */
export const askedOf = (answer: NodeRecord): readonly Question[] => (Array.isArray(answer.fields.asked) ? (answer.fields.asked as Question[]) : []);
export const valueOf = (answer: NodeRecord, question: string): unknown => (answer.fields.values as Answers | undefined)?.[question];
export const filesOf = (answer: NodeRecord): readonly Sent[] => askedOf(answer).filter((one) => one.type === 'files').flatMap((one) => (valueOf(answer, one.id) as Sent[] | undefined) ?? []);

export const isEmpty = (value: unknown): boolean => value === null || value === undefined || (typeof value === 'string' && value.trim() === '') || (Array.isArray(value) && value.length === 0);

/** Whether something is so of the answers so far. A question that was not asked has
 * no answer. */
export function holds(when: If, answers: Answers): boolean {
  const [value, wanted] = [answers[when.question], when.value];
  const same = () => {
    if (typeof value === 'string' && typeof wanted === 'string') return value.trim().toLowerCase() === wanted.trim().toLowerCase();
    // Nobody has to say no to a yes or no.
    return value === wanted || (isEmpty(value) && wanted === false);
  };
  const order = () => (typeof value === 'number' && typeof wanted === 'number') || (typeof value === 'string' && typeof wanted === 'string') ? (value < wanted ? -1 : value > wanted ? 1 : 0) : undefined;
  switch (when.is) {
    case 'is': return same();
    case 'is_not': return !same();
    case 'has': return Array.isArray(value) && value.includes(wanted);
    case 'above': return order() === 1;
    case 'below': return order() === -1;
    case 'filled': return !isEmpty(value);
    case 'empty': return isEmpty(value);
  }
}

/** What is asked, in order, going by the answers so far. An answer to something that
 * is not asked any more does not count for what comes after it. */
export function askedNow(all: readonly Question[], answers: Answers): readonly { question: Question; needed: boolean }[] {
  const counts: Record<string, unknown> = {};
  return all.flatMap((question) => {
    if (question.show && !holds(question.show, counts)) return [];
    const needed = question.must === true || (question.need !== undefined && holds(question.need, counts));
    counts[question.id] = answers[question.id];
    return [{ question, needed }];
  });
}

/** Which tests make sense for an earlier question. */
export function testsFor(question: Question): readonly { is: Test; name: string }[] {
  const filled = [{ is: 'filled', name: 'is answered' }, { is: 'empty', name: 'is not answered' }] as const;
  switch (question.type) {
    case 'yes_no': return [{ is: 'is', name: 'is' }];
    case 'one_of': return [{ is: 'is', name: 'is' }, { is: 'is_not', name: 'is not' }, ...filled];
    case 'several_of': return [{ is: 'has', name: 'has' }, ...filled];
    case 'number': return [{ is: 'is', name: 'is' }, { is: 'above', name: 'is above' }, { is: 'below', name: 'is below' }, ...filled];
    case 'date': case 'time': return [{ is: 'above', name: 'is after' }, { is: 'below', name: 'is before' }, ...filled];
    case 'text': return [{ is: 'is', name: 'is' }, { is: 'is_not', name: 'is not' }, ...filled];
    default: return filled;
  }
}

/** Only what is asked, without what was left empty. */
export function given(all: readonly Question[], answers: Answers): Answers {
  return Object.fromEntries(askedNow(all, answers).flatMap(({ question: { id } }) => (isEmpty(answers[id]) ? [] : [[id, answers[id]]])));
}
