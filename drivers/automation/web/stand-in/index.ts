// Automations of the made-up organization, for trying the page without a server.
// The driver is played as far as the page needs it: it keeps what is written,
// and stops when somebody else changes it. Nothing ever starts by itself here.

import type { Change, Manifest, NodeRecord } from '@node-black/client';
import type { PlayedDriver, Seed, World } from '@node-black/client/stand-in';
import { readPlan, type Start, type Step } from '../src/model.ts';
import manifest from './manifest.json' with { type: 'json' };

type Fields = Record<string, unknown>;

const placesOf = (start: Start, steps: readonly Step[]): string[] => [...new Set([start.at, ...steps.flatMap(function at(one): (string | undefined)[] { return [one.at, one.to, ...(one.steps ?? []).flatMap(at)]; })])].filter((one): one is string => !!one?.startsWith('node:'));

/** The records of an automation, the way the driver keeps them. */
function recordsOf(start: Start, steps: readonly Step[], state: Fields): NodeRecord[] {
  const flat = (all: readonly Step[], inside?: string): NodeRecord[] => all.flatMap(({ id, title, steps: inner, ...fields }, pos) => [
    { kind: 'step', id, fields: { ...fields, pos, ...(inside && { inside }) } },
    ...(title ? [{ kind: 'title', id, fields: { text: title } }] : []),
    ...flat(inner ?? [], id),
  ]);
  return [{ kind: 'start', id: 'start', fields: { ...start, places: placesOf(start, steps), ...state } }, ...flat(steps)];
}
const behind = (user: string, now: number, more: Fields = {}): Fields => ({ user, by: user, at: now, places: [], closed: [], stopped: null, ...more });
const plain = (records: readonly NodeRecord[]) => JSON.stringify(records.filter((one) => one.kind === 'start' || one.kind === 'step').map((one) => { const { on: _, behind: __, ...rest } = one.fields; return [one.kind, one.id, Object.entries(rest).sort()]; }).sort());

const automation: PlayedDriver = {
  manifest: manifest as unknown as Manifest,
  act({ action, on, input }, { me, now, records, newId }) {
    const start = records.find((one) => one.kind === 'start');
    const state = (fields: Fields): Change[] => (start ? [{ patch: { kind: 'start', id: 'start', fields } }] : []);
    switch (action) {
      case 'save': {
        const next = recordsOf(input.start as Start, input.steps as Step[], {});
        const same = plain(records) === plain(next);
        const was = start?.fields.behind as Fields | null | undefined;
        const kept = same && input.on === undefined ? { on: start?.fields.on, behind: was ?? null } : input.on ? { on: true, behind: behind(me, now) } : { on: false, behind: was ? { ...was, stopped: 'changed' } : null };
        const [first, ...rest] = next;
        const gone = records.filter((one) => ['step', 'title'].includes(one.kind) && !next.some((it) => it.kind === one.kind && it.id === one.id));
        return {
          changes: [...gone.map(({ kind, id }): Change => ({ remove: { kind, id } })), ...(first ? [{ put: { ...first, fields: { ...first.fields, ...kept } } }] : []), ...rest.map((put) => ({ put }))],
          said: 'changed what it does', reply: { on: kept.on === true },
        };
      }
      case 'turn_on': return { changes: state({ on: true, behind: behind(me, now) }), said: 'turned it on' };
      case 'turn_off': return { changes: state({ on: false, behind: null }), said: 'turned it off' };
      case 'run':
      case 'again': return { changes: [{ put: { kind: 'run', id: newId(), fields: { state: 'done', at: now, ended: now, log: {}, changes: [], ...(on?.fields.because ? { because: on.fields.because } : {}) } } }], said: 'started it by hand' };
      case 'stop': return { changes: on ? [{ patch: { kind: 'run', id: on.id, fields: { state: 'stopped', error: 'by_hand' } } }] : [], said: 'stopped a run' };
      case 'try': {
        const plan = readPlan(records);
        const would = (one: Step): Fields => (one.does === 'only_if' ? { does: 'only_if', goes_on: true } : one.does === 'for_each' ? { does: 'for_each', times: 1 } : one.does === 'call' ? { does: 'call', input: { input: one.input } } : { does: one.does, input: { name: one.name }, text: one.text });
        const all = (steps: readonly Step[]): unknown[] => steps.flatMap((one) => [{ step: one.id, title: one.title ?? '', would: would(one), wrong: null }, ...all(one.steps ?? [])]);
        return { reply: { start: {}, starts: true, steps: all(plan?.steps ?? []) } };
      }
      default: return {};
    }
  },
};

const LETTERS: { start: Start; steps: Step[] } = {
  start: {
    when: 'happens', at: 'node:sams-mail', what: 'added', record: 'message',
    only: [{ any: [{ what: '{start.subject}', is: 'has', value: 'crane' }, { what: '{start.subject}', is: 'has', value: 'harbor' }] }],
  },
  steps: [
    { id: 'task', title: 'Write down a task', does: 'call', at: 'node:launch-tasks', action: 'add', input: { title: '{start.subject}', text: 'From {start.name}: {start|link}' } },
    { id: 'files', does: 'for_each', over: '{start.attached}', steps: [{ id: 'keep', does: 'create', at: 'node:boathouse', name: '{each.name}', file: '{each}' }] },
    { id: 'tell', title: 'Tell the harbor channel', does: 'call', at: 'node:harbor', action: 'send', input: { text: '{start.name} wrote: {task|link}' } },
  ],
};

/** Adds two automations: one with everything, and one that is empty. */
export function withAutomations(world: World, { now }: { now: number }): World {
  const HOUR = 3_600_000;
  const run = (id: string, hours: number, fields: Fields): NodeRecord => ({ kind: 'run', id, fields: { at: now - hours * HOUR, ended: now - hours * HOUR, because: 'node:sams-mail', rounds: 0, ...fields } });
  const runs = [
    run('r4', 1, { state: 'done', log: { task: { state: 'done', ref: 'node:launch-tasks#row/t1', changes: [3] }, files: { state: 'done', found: 0 }, tell: { state: 'done', ref: 'node:harbor', changes: [4] } }, changes: [3, 4] }),
    run('r3', 26, { state: 'failed', log: { task: { state: 'done', ref: 'node:launch-tasks#row/t2', changes: [2] } }, changes: [2], error: 'no_access', step: 'tell' }),
    run('r2', 50, { state: 'stopped', error: 'circles', log: {} }),
  ];
  const seed = (id: string, name: string, records: readonly NodeRecord[]): Seed => ({ id, name, kind: 'automation', parent: 'boathouse', by: 'sam', at: now - 2 * HOUR, records, shares: { claude: { level: 'read', only_here: false, until: null } } });
  return {
    ...world,
    drivers: [...world.drivers.filter((one) => one.manifest.id !== 'automation'), automation],
    nodes: [
      ...world.nodes,
      seed('letters-to-tasks', 'letters to tasks', [...recordsOf(LETTERS.start, LETTERS.steps, { on: true, behind: behind('sam', now - 60 * HOUR) }), ...runs]),
      seed('empty-automation', 'new automation', []),
    ],
  };
}
