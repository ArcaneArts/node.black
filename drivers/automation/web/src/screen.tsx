// The page of an automation: what it does as a sentence, whether it is on and for
// whom, its steps, and its runs.

import { type KindScreen, NodeScreen, useAdmins } from '@node-black/app';
import { nodeOf, Problem, refOf, useAsk, useClient, useList, useRecords } from '@node-black/client';
import { type Acts, Headline, List, Loading, Mark, Nothing, type Row, say, Section, Strip, Switch, Text } from '@node-black/ui';
import { ArrowDown, ArrowUp, Play, Trash2 } from 'lucide-react';
import { type ReactNode, useMemo } from 'react';
import { allSteps, moveStep, outOfOrder, readPlan, type Step, withStep } from './model.ts';
import { Runs } from './runs.tsx';
import { type Names, sayStart, sayStep } from './say.ts';

const START = { kind: 'start', limit: 1 };
const STEPS = { kind: 'step', limit: 200 };
const RUNS = { kind: 'run', sort: [{ field: 'at', down: true }], limit: 50 };
const time = new Intl.DateTimeFormat(undefined, { weekday: 'short', hour: 'numeric', minute: '2-digit' });

/** The names of every place, action and person it mentions. A place that this
 * person cannot open has none. */
function useNames(places: readonly string[]): Names {
  const { data: manifests } = useAsk('kinds', {});
  const { items: users } = useList('users', {});
  const client = useClient();
  return useMemo(() => {
    const actions = new Map((manifests ?? []).flatMap((one) => one.kinds).map((kind) => [kind.id, new Map(kind.actions.map((one) => [one.id, one.name]))]));
    const entry = (ref: string) => (places.includes(ref) ? client.entry(refOf(nodeOf(ref))) : undefined);
    return {
      place: (ref) => entry(ref)?.name,
      action: (ref, action) => actions.get(entry(ref)?.kind ?? '')?.get(action),
      person: (id) => users.find((one) => one.id === id)?.name,
    };
  }, [manifests, users, client, places]);
}

export default function Automation({ node }: KindScreen): ReactNode {
  const client = useClient();
  const { admins } = useAdmins(node);
  const start = useRecords(node.ref, START);
  const steps = useRecords(node.ref, STEPS);
  const { records: runs } = useRecords(node.ref, RUNS);
  const records = useMemo(() => [...start.records, ...steps.records], [start.records, steps.records]);
  const plan = useMemo(() => readPlan(records), [records]);
  const places = useMemo(() => (start.records[0]?.fields.places ?? []) as string[], [start.records]);
  const names = useNames(places);
  const may = node.level === 'write' || node.level === 'admin';
  const not = () => (may ? undefined : 'Needs Write');

  const act = async (action: string, input: Record<string, unknown>, said: string) => {
    const doing = client.do('call', { ref: node.ref, action, on: null, input });
    try {
      await doing.done;
      say(said, action === 'save' ? doing.undo : undefined);
    } catch (e) {
      say(e instanceof Problem ? e.message : 'That did not work');
    }
  };
  // Whoever changes it and had it on stands behind the new version at once.
  const save = (now: Step[], said: string) => {
    if (!plan) return;
    const wrong = outOfOrder(now);
    if (wrong) return void say(`${sayStep(wrong.step, names)} needs something that a step before it makes`);
    void act('save', { start: plan.start, steps: now, on: plan.on }, said);
  };

  if (start.loading || steps.loading) return <NodeScreen node={node}><Loading as="page" /></NodeScreen>;
  if (!plan) {
    return (
      <NodeScreen node={node} room="reading">
        <Nothing title="It does nothing yet">Say what starts it and what it does with the command line or an AI, with the action Save.</Nothing>
      </NodeScreen>
    );
  }

  const { behind, on } = plan;
  const who = behind ? names.person(behind.by) ?? 'somebody who left' : '';
  const stopped = behind && !on;
  const acts: Acts<Row> = [
    { id: 'step.up', label: 'Move up', icon: ArrowUp, not, does: ({ id }) => save(moveStep(plan.steps, id, -1), 'Moved up') },
    { id: 'step.down', label: 'Move down', icon: ArrowDown, not, does: ({ id }) => save(moveStep(plan.steps, id, 1), 'Moved down') },
    '-',
    { id: 'step.remove', label: 'Remove', icon: Trash2, not, does: ({ id }) => save(withStep(plan.steps, id, () => null), 'The step is removed') },
  ];
  const inner = new Set(plan.steps.flatMap((one) => allSteps(one.steps ?? [])).map((one) => one.id));
  const rows = allSteps(plan.steps).map((one): Row => ({ id: one.id, name: one.title || sayStep(one, names), note: one.title ? sayStep(one, names) : undefined, ...(inner.has(one.id) && { aside: 'for each' }) }));
  return (
    <NodeScreen
      node={node} room="reading"
      acts={[{ id: 'automation.run', label: 'Run now', icon: Play, not: () => not() ?? (on ? undefined : 'It is off'), does: () => { void act('run', {}, 'It runs'); } }]}
      strip={stopped ? (
        <Strip tone="attention" title={behind.stopped === 'changed' ? 'It was changed, and does nothing until somebody turns it on again.' : 'It does nothing any more.'} {...(may && { act: { label: 'Turn on', does: () => { void act('turn_on', {}, 'It is on, and acts for you'); } } })}>
          {behind.stopped === 'changed' ? `${who} turned on what was there before. Look at the steps first.` : `${who} has no access any more.`}
        </Strip>
      ) : behind && behind.closed.length > 0 ? <Strip tone="trouble" title="It cannot reach one of its places any more.">{who} lost access there.</Strip> : undefined}
    >
      <Headline>When <Mark>{sayStart(plan.start, names, (at) => time.format(at))}</Mark></Headline>
      <Switch
        name="On" on={on} {...(!may && { not: 'Needs Write' })}
        note={on && behind ? `It acts for ${names.person(behind.user) ?? 'somebody'}, only in the places named here, and never as an Admin` : 'Whoever turns it on lets it act for them'}
        onSwitch={(to) => { void act(to ? 'turn_on' : 'turn_off', {}, to ? 'It is on, and acts for you' : 'It is off'); }}
      />
      <Section title="Then">
        {rows.length === 0 ? <Text quiet>No steps yet.</Text> : <List label="Steps" rows={rows} acts={acts} few={30} />}
      </Section>
      <Section title="Runs">
        {runs.length === 0 ? <Text quiet>It has not run yet.</Text> : <Runs node={node.ref} runs={runs} steps={plan.steps} names={names} may={may} />}
      </Section>
      {!may && admins.length > 0 && <Text small quiet>Ask an Admin to change it.</Text>}
    </NodeScreen>
  );
}
