// The page of an automation: what it does as a sentence, whether it is on and for
// whom, its steps, and its runs.

import { type KindScreen, NodeScreen, useKinds, useMe } from '@node-black/app';
import { type Description, type NodeRecord, Problem, useAsk, useAskAll, useClient, useList, useRecords } from '@node-black/client';
import { Act, ActMenu, ActRow, type Acts, Headline, List, Loading, Mark, Nothing, type Row, say, Section, Strip, Switch, Text } from '@node-black/ui';
import { ArrowDown, ArrowUp, Clock, FilePlus, Files, Filter, FlaskConical, MessageSquare, Pencil, Play, Plus, Trash2, UserRound, Workflow } from 'lucide-react';
import { type ReactNode, useMemo, useState } from 'react';
import { openConds } from './conds.tsx';
import { addStep, allSteps, type Cond, type Does, freeId, moveStep, outOfOrder, type Plan, readPlan, type Start, type Step, withStep } from './model.ts';
import { pickNode } from './pick.tsx';
import { Runs } from './runs.tsx';
import { type Names, sayInput, sayStart, sayStep } from './say.ts';
import { openStart, type Picked, waitsAt } from './start-dialog.tsx';
import { openStep } from './step-dialog.tsx';
import { openTry } from './try-dialog.tsx';
import { type KindsAt, putsBefore, thingsBefore, startRecord } from './values.ts';

const START = { kind: 'start', limit: 1 };
const STEPS = { kind: 'step', limit: 200 };
const TITLES = { kind: 'title', limit: 200 };
const RUNS = { kind: 'run', sort: [{ field: 'at', down: true }], limit: 50 };
const time = new Intl.DateTimeFormat(undefined, { weekday: 'short', hour: 'numeric', minute: '2-digit' });
const clock = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' });
const NONE: readonly NodeRecord[] = [];
const EMPTY: Plan = { start: { when: 'hand' }, steps: [], on: false, behind: null };

/** What is at every place it uses. A place that this person cannot open has
 * nothing. */
function usePlaces(refs: readonly string[]): ReadonlyMap<string, Description> {
  const inputs = useMemo(() => refs.map((ref) => ({ ref })), [refs]);
  const all = useAskAll('describe', inputs);
  return useMemo(() => new Map(refs.flatMap((ref, i) => { const data = all[i]?.data; return data ? [[ref, data] as const] : []; })), [refs, all]);
}

export default function Automation({ node }: KindScreen): ReactNode {
  const client = useClient();
  const me = useMe();
  const { leadOf } = useKinds();
  const { items: users } = useList('avatars', {});
  const start = useAsk('query', { ref: node.ref, query: START });
  const steps = useAsk('query', { ref: node.ref, query: STEPS });
  const titles = useRecords(node.ref, TITLES);
  const { records: runs } = useRecords(node.ref, RUNS);
  const first = start.data?.items ?? NONE;
  const others = steps.data?.items ?? NONE;
  /** What this person sees. Turning it on is about that, and not about what
   * somebody made of it a moment ago. */
  const [saved, setSaved] = useState({ at: '', rev: 0 });
  // Whoever saved it has seen all of it, also before the page has asked again.
  const base = Math.max(saved.at === node.ref ? saved.rev : 0, Math.min(start.data?.rev ?? 0, steps.data?.rev ?? 0));
  const records = useMemo(() => [...first, ...others, ...titles.records], [first, others, titles.records]);
  const plan = useMemo(() => readPlan(records), [records]);
  const refs = useMemo(() => (first[0]?.fields.places ?? []) as string[], [first]);
  const places = usePlaces(refs);
  const kinds: KindsAt = useMemo(() => Object.fromEntries([...places].map(([ref, one]) => [ref, one.kind ?? undefined])), [places]);
  const names: Names = useMemo(() => ({
    place: (ref) => places.get(ref)?.entry.name,
    action: (ref, action) => kinds[ref]?.actions.find((one) => one.id === action)?.name,
    person: (id) => users.find((one) => one.id === id)?.name,
    value: (ref, action, id) => kinds[ref]?.actions.find((one) => one.id === action)?.input.find((one) => one.id === id)?.name,
    field: (id) => (plan ? startRecord(plan.start, kinds)?.fields.find((one) => one.id === id)?.name : undefined),
  }), [places, kinds, users, plan]);
  const may = node.level === 'write' || node.level === 'admin';
  const not = () => (may ? undefined : 'Needs Write');

  const act = async (action: string, input: Record<string, unknown>, said: string | ((reply: unknown) => string)) => {
    const stands = action === 'save' || action === 'turn_on';
    const doing = client.do('call', { ref: node.ref, action, on: null, input, ...(stands && { base }) }, { quiet: true });
    try {
      const { reply, rev } = await doing.done;
      if (action === 'save') setSaved({ at: node.ref, rev });
      say(typeof said === 'string' ? said : said(reply), action === 'save' ? doing.undo : undefined);
    } catch (e) {
      const error = e instanceof Problem ? e.wrong.error : '';
      say(
        stands && error === 'conflict' ? 'Somebody changed what it does just now. Look at it again'
          : stands && error === 'no_access' ? 'It cannot act for you, because you cannot open one of its places or only read there'
            : e instanceof Problem ? e.message : 'That did not work',
      );
    }
  };
  /** Whoever it acts for goes on standing behind it when they change it. If
   * somebody else does, it stops, and that is said right away. */
  const save = (to: { start?: Start; steps?: Step[] }, said: string) => {
    const now = plan ?? EMPTY;
    const next = { start: to.start ?? now.start, steps: to.steps ?? now.steps };
    const wrong = outOfOrder(next.steps);
    if (wrong) return void say(`${sayStep(wrong.step, names)} needs something that a step before it makes`);
    const mine = now.on && now.behind?.by === me?.user.id;
    void act('save', { ...next, ...(mine && { on: true }) }, (reply) => (now.on && !(reply as { on?: boolean }).on ? `${said}. It does nothing until somebody turns it on` : said));
  };

  const top = me?.top.ref;
  const picked = (ref: string | undefined): Picked | null => { const at = ref ? places.get(ref) : undefined; return at ? { ref: at.entry.ref, name: at.entry.name, kind: at.kind ?? undefined } : null; };
  const pick = (title: string, does: string, fits: (it: typeof node) => string | undefined) => (done: (to: Picked) => void) => pickNode({
    client, leadOf, top, title, does, fits,
    onPick: (to) => { void client.ask('describe', { ref: to.ref }).then((it) => done({ ref: it.entry.ref, name: it.entry.name, kind: it.kind ?? undefined }), () => say(`${to.name} cannot be opened`)); },
  });
  const writes = (it: typeof node) => (it.level === 'read' ? 'Needs Write' : it.kind === 'automation' ? 'Automations cannot change each other' : undefined);
  const askStart = () => openStart({
    start: plan?.start ?? null, at: picked(plan?.start.at), zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    pick: pick('Where does it happen?', 'Here', waitsAt),
    onSave: (to) => save({ start: to }, 'Saved'),
  });
  const now = plan ?? EMPTY;
  const comesWithFiles = now.start.when === 'happens';
  const askStep = (step: Step, isNew: boolean, inside?: string) => {
    const puts = putsBefore(now, kinds, names, isNew ? undefined : step.id, inside);
    if (step.does === 'only_if') {
      return openConds({
        title: 'Go on only if', conds: step.only ?? [], puts,
        onSave: (only: Cond[]) => { if (only.length > 0) save({ steps: isNew ? addStep(now.steps, { ...step, only }, inside) : withStep(now.steps, step.id, (one) => ({ ...one, only })) }, 'Saved'); },
      });
    }
    openStep({
      step, isNew, at: picked(step.at), puts, things: thingsBefore(now, names, isNew ? undefined : step.id), files: comesWithFiles, people: users.map((one) => one.id),
      pick: (does, done) => pick(does === 'create' ? 'Which folder?' : 'Where?', 'Here', (it) => writes(it) ?? (does === 'create' && !it.holds_nodes ? 'Not a folder' : undefined))(done),
      onSave: (to) => save({ steps: isNew ? addStep(now.steps, to, inside) : withStep(now.steps, step.id, () => to) }, isNew ? 'The step is added' : 'Saved'),
    });
  };
  const fresh = (does: Does, more: Partial<Step> = {}, inside?: string) => askStep({ id: freeId(now.steps), does, ...more }, true, inside);
  /** Every file that came with it goes somewhere: a step for each, with the one
   * that keeps it already in there. */
  const keepFiles = () => {
    const id = freeId(now.steps);
    const inner = freeId([...now.steps, { id, does: 'for_each' }]);
    openStep({
      step: { id: inner, does: 'create', name: '{each.name}', file: '{each}' }, isNew: true, at: null, files: true, things: [], people: [],
      puts: [{ text: '{each.name}', name: 'Name of the file', group: 'each' }, ...putsBefore(now, kinds, names)],
      pick: (_, done) => pick('Which folder?', 'Here', (it) => writes(it) ?? (it.holds_nodes ? undefined : 'Not a folder'))(done),
      onSave: (to) => save({ steps: addStep(now.steps, { id, does: 'for_each', over: '{start.attached}', steps: [to] }) }, 'The step is added'),
    });
  };
  const adds: Acts<undefined> = [
    { id: 'add.call', label: 'Do something somewhere', icon: Workflow, does: () => fresh('call') },
    { id: 'add.files', label: 'Keep the files that came with it', icon: Files, not: () => (comesWithFiles ? undefined : 'Nothing with files starts it'), does: keepFiles },
    { id: 'add.create', label: 'Make a file', icon: FilePlus, does: () => fresh('create') },
    { id: 'add.comment', label: 'Write a comment', icon: MessageSquare, does: () => fresh('comment', now.start.when === 'happens' ? { at: '{start.ref}' } : {}) },
    { id: 'add.tell', label: 'Tell somebody', icon: UserRound, does: () => fresh('tell') },
    '-',
    { id: 'add.if', label: 'Go on only if', icon: Filter, does: () => fresh('only_if', { only: [] }) },
    { id: 'add.wait', label: 'Wait', icon: Clock, does: () => fresh('wait', { n: 1, unit: 'hours' }) },
  ];

  if (start.loading || steps.loading) return <NodeScreen node={node}><Loading as="page" /></NodeScreen>;
  if (!plan) {
    return (
      <NodeScreen node={node} room="reading">
        <Nothing title="It does nothing yet" {...(may && { act: { label: 'Say what starts it', icon: Play, does: askStart } })}>When something happens, or at a time, it does what you say, in order.</Nothing>
      </NodeScreen>
    );
  }

  const { behind, on } = plan;
  const who = behind ? names.person(behind.by) ?? 'Somebody who left' : '';
  const stopped = behind && !on;
  const byId = new Map(allSteps(plan.steps).map((one) => [one.id, one]));
  const asked = new Set<Does>(['call', 'create', 'comment', 'tell', 'wait', 'only_if', 'trash']);
  const acts: Acts<Row> = [
    {
      id: 'step.edit', label: 'Change', icon: Pencil,
      not: ({ id }) => not() ?? (asked.has(byId.get(id)?.does ?? 'find') ? undefined : 'Only with the command line'),
      does: ({ id }) => { const step = byId.get(id); if (step) askStep(step, false, plan.steps.find((one) => one.steps?.some((it) => it.id === id))?.id); },
    },
    { id: 'step.up', label: 'Move up', icon: ArrowUp, not, does: ({ id }) => save({ steps: moveStep(plan.steps, id, -1) }, 'Moved up') },
    { id: 'step.down', label: 'Move down', icon: ArrowDown, not, does: ({ id }) => save({ steps: moveStep(plan.steps, id, 1) }, 'Moved down') },
    '-',
    { id: 'step.remove', label: 'Remove', icon: Trash2, not, does: ({ id }) => save({ steps: withStep(plan.steps, id, () => null) }, 'The step is removed') },
  ];
  const inner = new Set(plan.steps.flatMap((one) => allSteps(one.steps ?? [])).map((one) => one.id));
  const rows = [...byId.values()].map((one): Row => ({ id: one.id, name: one.title || sayStep(one, names), note: [one.title ? sayStep(one, names) : '', sayInput(one, names)].filter(Boolean).join('. ') || undefined, ...(inner.has(one.id) && { aside: 'for each' }) }));
  const tryIt = { id: 'automation.try', label: 'Try it', icon: FlaskConical, does: () => openTry({ client, node: node.ref, plan, names }) };
  const run = { id: 'automation.run', label: 'Run now', icon: Play, not: () => not() ?? (on ? undefined : 'It is off'), does: () => { void act('run', {}, 'It runs'); } };
  return (
    <NodeScreen
      node={node} room="reading" acts={[tryIt, run]}
      strip={stopped ? (
        <Strip tone="attention" title={behind.stopped === 'changed' ? 'It was changed, and does nothing until somebody turns it on again.' : 'It does nothing any more.'} {...(may && { act: { label: 'Turn on', does: () => { void act('turn_on', {}, 'It is on, and acts for you'); } } })}>
          {behind.stopped === 'changed' ? `${who} turned on what was there before. Look at the steps first.` : `${who} has no access any more.`}
        </Strip>
      ) : behind && behind.closed.length > 0 ? <Strip tone="trouble" title="It cannot reach one of its places any more.">{who} lost access there.</Strip> : undefined}
    >
      <Headline>When <Mark>{sayStart(plan.start, names, (at) => time.format(at), (at) => clock.format(at))}</Mark></Headline>
      <Switch
        name="On" on={on} {...(!may && { not: 'Needs Write' })}
        note={on && behind ? `It acts for ${names.person(behind.user) ?? 'somebody'}, only in the places it names, and never as an Admin` : 'Whoever turns it on lets it act for them'}
        onSwitch={(to) => { void act(to ? 'turn_on' : 'turn_off', {}, to ? 'It is on, and acts for you' : 'It is off'); }}
      />
      {may && (
        <ActRow>
          <Act do={{ label: 'What starts it', icon: Pencil, does: askStart }} />
          <Act do={{ label: 'Only if', icon: Filter, does: () => openConds({ title: 'It starts only if', conds: plan.start.only ?? [], puts: putsBefore({ ...plan, steps: [] }, kinds, names), onSave: (only) => { const { only: _, ...rest } = plan.start; save({ start: only.length > 0 ? { ...rest, only } : rest }, 'Saved'); } }) }} />
          <Act do={tryIt} />
        </ActRow>
      )}
      <Section title="Then" {...(may && { act: <ActMenu label="Add a step" icon={Plus} about="Add a step" acts={adds} on={undefined} /> })}>
        {rows.length === 0 ? <Text quiet>No steps yet.</Text> : <List label="Steps" rows={rows} acts={acts} few={30} />}
      </Section>
      <Section title="Runs">
        {runs.length === 0 ? <Text quiet>It has not run yet.</Text> : <Runs node={node.ref} runs={runs} steps={plan.steps} names={names} may={may} />}
      </Section>
    </NodeScreen>
  );
}
