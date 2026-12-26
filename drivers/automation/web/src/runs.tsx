// What it did: each run with what started it, what every step did, and a way to
// take all of it back.

import { useWay } from '@node-black/app';
import { type NodeRecord, Problem, refOf, useClient, useNode } from '@node-black/client';
import { type Acts, Ago, Go, List, type Row, say, Text } from '@node-black/ui';
import { RotateCw, Square, Undo2 } from 'lucide-react';
import type { ReactNode } from 'react';
import { allSteps, type Step } from './model.ts';
import { type Names, sayError, sayStep } from './say.ts';

interface Did { state: 'done' | 'skipped' | 'waiting'; ref?: string; until?: number }
interface RunRow extends Row { run: NodeRecord }

const STATE: Record<string, string> = { waiting: 'Waiting', done: 'Done', nothing: 'Nothing to do', failed: 'Did not work', stopped: 'Stopped' };

/** A thing by its name, or that it is closed. A run only knows where it is. */
function Thing({ at }: { at: string }): ReactNode {
  const { data, error } = useNode(refOf(at.split('#')[0]?.replace('node:', '') ?? ''));
  const way = useWay();
  if (error) return <>something you cannot open</>;
  if (!data) return <>…</>;
  return <Go to={way(at, data.kind)}>{at.includes('#') ? `one in ${data.name}` : data.name}</Go>;
}

/** What each step of a run did, by the place it has: `files.0.file`. */
function Steps({ run, steps, names }: { run: NodeRecord; steps: readonly Step[]; names: Names }): ReactNode {
  const log = (run.fields.log ?? {}) as Record<string, Did>;
  const known = new Map(allSteps(steps).map((one) => [one.id, one]));
  const rows = Object.entries(log).map(([place, did]): Row => {
    const step = known.get(place.split('.').at(-1) ?? '');
    const note = did.ref ? <Thing at={did.ref} /> : did.state === 'skipped' ? 'Ended here' : did.until && did.state === 'waiting' ? <>Goes on <Ago at={did.until} /></> : undefined;
    return { id: place, name: step ? step.title || sayStep(step, names) : 'A step that is gone', note };
  });
  const { error, step, field, because } = run.fields as Record<string, string | undefined>;
  const failed = step ? known.get(step) : undefined;
  return (
    <>
      {because && <Text small quiet>Started by <Thing at={because} /></Text>}
      {rows.length > 0 && <List label="Steps" rows={rows} few={20} />}
      {error && <Text small>{failed ? `${failed.title || sayStep(failed, names)}: ` : ''}{sayError(error, field)}.</Text>}
    </>
  );
}

/** One run as a row: how it went, and what was wrong. */
export function sayRun(run: NodeRecord): Row {
  const state = String(run.fields.state);
  const wrong = state === 'failed' || state === 'stopped';
  return { id: run.id, name: STATE[state] ?? state, ...(wrong && { live: { tone: 'trouble' as const, text: sayError(String(run.fields.error ?? ''), run.fields.field as string | undefined) } }) };
}

export function Runs({ node, runs, steps, names, may }: { node: string; runs: readonly NodeRecord[]; steps: readonly Step[]; names: Names; may: boolean }): ReactNode {
  const client = useClient();
  const press = async (action: 'again' | 'stop', id: string, said: string) => {
    try {
      await client.do('call', { ref: node, action, on: id, input: {} }).done;
      say(said);
    } catch (e) {
      say(e instanceof Problem ? e.message : 'That did not work');
    }
  };
  const takeBack = async (run: NodeRecord) => {
    const undone = client.do('undo', { changes: (run.fields.changes ?? []) as number[] });
    try {
      const { skipped } = await undone.done;
      // What somebody worked on since stays, and so does a mail that is gone.
      say(skipped.length === 0 ? 'All of it is taken back' : `Taken back, apart from ${skipped.length === 1 ? 'one thing that was changed or sent since' : `${skipped.length} things that were changed or sent since`}`, undone.undo);
    } catch (e) {
      say(e instanceof Problem ? e.message : 'That did not work');
    }
  };
  const write = () => (may ? undefined : 'Needs Write');
  const acts: Acts<RunRow> = [
    { id: 'run.back', label: 'Take it all back', icon: Undo2, not: ({ run }) => (((run.fields.changes ?? []) as number[]).length > 0 ? undefined : 'It changed nothing'), does: ({ run }) => { void takeBack(run); } },
    { id: 'run.again', label: 'Run again', icon: RotateCw, not: write, does: ({ id }) => { void press('again', id, 'It runs again'); } },
    { id: 'run.stop', label: 'Stop', icon: Square, fits: ({ run }) => run.fields.state === 'waiting', not: write, does: ({ id }) => { void press('stop', id, 'It is stopped'); } },
  ];
  const rows = runs.map((run): RunRow => ({ ...sayRun(run), run, end: <Ago at={Number(run.fields.at)} /> }));
  return <List label="Runs" rows={rows} acts={acts} few={20} unfold={({ run }) => <Steps run={run} steps={steps} names={names} />} />;
}
