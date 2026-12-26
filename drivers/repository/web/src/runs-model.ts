// What is kept about workflows, and what their jobs print, for the screens.

import type { NodeRecord } from '@node-black/client';
import type { Live } from '@node-black/ui';

const words = (value: unknown): string => (typeof value === 'string' ? value : '');
const texts = (value: unknown): string[] => (Array.isArray(value) ? value.filter((one): one is string => typeof one === 'string') : []);
const time = (value: unknown): number | null => (typeof value === 'number' ? value : null);
const list = (value: unknown): Record<string, unknown>[] => (Array.isArray(value) ? value.filter((one): one is Record<string, unknown> => typeof one === 'object' && one !== null) : []);

export type RunState = 'waiting' | 'running' | 'passed' | 'failed' | 'stopped' | 'skipped';
const STATES: readonly RunState[] = ['waiting', 'running', 'passed', 'failed', 'stopped', 'skipped'];
const stateOf = (value: unknown): RunState => STATES.find((one) => one === value) ?? 'waiting';
export const isOver = (state: RunState): boolean => state !== 'waiting' && state !== 'running';

/** What somebody should know about a workflow before it runs. */
export interface Note {
  line: number;
  job: string | null;
  /** Nothing runs because of it. */
  stops: boolean;
  text: string;
}
const noteOf = (it: Record<string, unknown>): Note => ({ line: Number(it.line ?? 0), job: words(it.job) || null, stops: it.stops === true, text: words(it.text) });

/** One time that a workflow ran. */
export interface Run {
  id: string;
  number: number;
  path: string;
  name: string;
  title: string;
  event: string;
  branch: string;
  ref: string;
  commit: string;
  pull: string | null;
  /** Its file is another one than on the branch that the pull request goes into. */
  changed: boolean;
  state: RunState;
  why: string;
  who: string;
  at: number;
  began: number | null;
  ended: number | null;
  attempt: number;
  notes: readonly Note[];
  stopping: boolean;
}

export function runOf({ id, fields }: NodeRecord): Run {
  return {
    id, number: Number(fields.number ?? 0), path: words(fields.path), name: words(fields.name), title: words(fields.title), event: words(fields.event), branch: words(fields.branch), ref: words(fields.ref),
    commit: words(fields.commit), pull: words(fields.pull) || null, changed: fields.changed === true, state: stateOf(fields.state), why: words(fields.why), who: words(fields.who), at: Number(fields.at ?? 0),
    began: time(fields.began), ended: time(fields.ended), attempt: Number(fields.attempt ?? 1), notes: list(fields.notes).map(noteOf), stopping: fields.stopping === true,
  };
}

export type StepEnd = 'success' | 'failure' | 'cancelled' | 'skipped';
const ENDS: readonly StepEnd[] = ['success', 'failure', 'cancelled', 'skipped'];
const endOf = (value: unknown): StepEnd | null => ENDS.find((one) => one === value) ?? null;

export interface Step {
  name: string;
  end: StepEnd | null;
  /** It failed, and the job went on. */
  forgiven: boolean;
  began: number | null;
  ended: number | null;
}

/** Something a step wants people to see, at a line of a file if it knows one. */
export interface Marked {
  level: 'error' | 'warning' | 'notice';
  title: string;
  text: string;
  path: string | null;
  line: number | null;
}

export interface RunJob {
  id: string;
  name: string;
  place: number;
  nth: number;
  /** It is made of others, which are in the list as well. */
  isMany: boolean;
  state: RunState;
  why: string;
  /** What runs it on a computer. */
  job: string | null;
  began: number | null;
  ended: number | null;
  steps: readonly Step[];
  marks: readonly Marked[];
  summary: string;
  /** Secrets that it named and did not get. */
  missing: readonly string[];
}

export function jobOf({ id, fields }: NodeRecord): RunJob {
  return {
    id, name: words(fields.name), place: Number(fields.place ?? 0), nth: Number(fields.nth ?? 0), isMany: fields.given !== undefined && fields.given !== null, state: stateOf(fields.state), why: words(fields.why), job: words(fields.job) || null,
    began: time(fields.began), ended: time(fields.ended), summary: words(fields.summary), missing: texts(fields.missing),
    steps: list(fields.steps).map((one) => ({ name: words(one.name), end: endOf(one.end), forgiven: one.forgiven === true, began: time(one.began), ended: time(one.ended) })),
    marks: list(fields.marks).map((one) => ({ level: one.level === 'error' || one.level === 'warning' ? one.level : 'notice', title: words(one.title), text: words(one.text), path: words(one.path) || null, line: time(one.line) })),
  };
}

/** Jobs in the order of the file, each combination in its place. */
export const inOrder = (jobs: readonly RunJob[]): RunJob[] => jobs.toSorted((a, b) => a.place - b.place || a.nth - b.nth);

const LIVE: Readonly<Record<RunState, Live>> = {
  waiting: { tone: 'quiet', text: 'Waiting' },
  running: { tone: 'moving', text: 'Running' },
  passed: { tone: 'quiet', text: 'Passed' },
  failed: { tone: 'trouble', text: 'Failed' },
  stopped: { tone: 'quiet', text: 'Stopped' },
  skipped: { tone: 'quiet', text: 'Left out' },
};
export const liveOf = (state: RunState): Live => LIVE[state];

const STEPS: Readonly<Record<StepEnd, string>> = { success: 'Passed', failure: 'Failed', cancelled: 'Ended', skipped: 'Left out' };
export const saidOf = (step: Step): string => (step.forgiven ? 'Failed, and that is fine' : step.end ? STEPS[step.end] : 'Running');

const EVENTS: Readonly<Record<string, string>> = {
  push: 'a push', pull_request: 'a pull request', pull_request_target: 'a pull request', workflow_dispatch: 'a press of a button', schedule: 'the clock', workflow_run: 'another workflow', workflow_call: 'another workflow',
};
export const eventOf = (event: string): string => EVENTS[event] ?? event;

/** `1 min 4 s` */
export function took(from: number, to: number): string {
  const seconds = Math.max(0, Math.round((to - from) / 1000));
  if (seconds < 60) return `${seconds} s`;
  const minutes = Math.floor(seconds / 60);
  return minutes < 60 ? `${minutes} min ${seconds % 60} s` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

/** What stands in front of a line about a step. No step can print one. */
const SIGN = '##[nbk]';
const COLORS: readonly (readonly [string, string])[] = [['##[error]', '\u001b[1;31m'], ['##[warning]', '\u001b[33m'], ['##[notice]', '\u001b[34m']];

export interface PrintedStep extends Step {
  text: string;
}

/** Takes what a job printed apart: what came before the first step, and each step
 * with its own lines. Steps that run beside each other are told apart as well. */
export function stepsIn(text: string): { before: string; steps: PrintedStep[] } {
  const steps: PrintedStep[] = [];
  let before = '';
  let now: PrintedStep | undefined;
  for (const line of text.split(/(?<=\n)/)) {
    if (line.startsWith(SIGN)) {
      let said: Record<string, unknown>;
      try {
        const read = JSON.parse(line.slice(SIGN.length)) as unknown;
        if (typeof read !== 'object' || read === null) continue;
        said = read as Record<string, unknown>;
      } catch {
        // The end of it has not arrived yet.
        continue;
      }
      const at = Number(said.step ?? 0);
      if (!Number.isInteger(at) || at < 0 || at > 5000) continue;
      while (steps.length <= at) steps.push({ name: '', end: 'skipped', forgiven: false, began: null, ended: null, text: '' });
      now = steps[at] as PrintedStep;
      if (typeof said.name === 'string') Object.assign(now, { name: said.name, end: null, began: time(said.at) });
      const end = endOf(said.end);
      if (end) Object.assign(now, { end, ended: time(said.at) });
      continue;
    }
    const shown = plain(line);
    if (now) now.text += shown;
    else before += shown;
  }
  return { before, steps };
}

/** A line with its mark as a color. Where a group ends says nothing to people. */
function plain(line: string): string {
  if (line.startsWith('##[endgroup]')) return '';
  if (line.startsWith('##[group]')) return `\u001b[2m${line.slice(9).trimEnd()}\u001b[0m\n`;
  const found = COLORS.find(([sign]) => line.startsWith(sign));
  return found ? `${found[1]}${line.slice(found[0].length).trimEnd()}\u001b[0m\n` : line;
}

/** A question for whoever starts a workflow by hand. */
export interface Input {
  name: string;
  about: string;
  kind: string;
  required: boolean;
  default: unknown;
  options: string[];
}

/** A file of a workflow, as it is on a branch. */
export interface Workflow {
  path: string;
  name: string;
  on: string[];
  by_hand: boolean;
  inputs: Input[];
  jobs: string[];
  uses: string[];
  notes: { line: number; job?: string | null; stops: boolean; text: string }[];
}

/** `ubuntu-latest = my/image`, one in a line, and back. */
export const imagesIn = (text: string): { label: string; image: string }[] => text.split('\n').flatMap((line) => {
  const [label = '', image = ''] = line.split('=').map((one) => one.trim());
  return label && image ? [{ label, image }] : [];
});
export const imagesAs = (value: unknown): string => list(value).map((one) => `${words(one.label)} = ${words(one.image)}`).join('\n');
