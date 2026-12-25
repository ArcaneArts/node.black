// Jobs in a list: all of them, or those of one computer.

import { go, toApp } from '@node-black/app';
import { type Job, useClient, useDo } from '@node-black/client';
import { type Acts, acts, Browse, Status, type Thing, useWords } from '@node-black/ui';
import { Play, RotateCcw, Square } from 'lucide-react';
import { useCallback, useMemo } from 'react';
import { isOver, long, stateOf, triesOf } from './words.ts';

/** What can be done to a job, in the list and on its page. */
export function useJobActs() {
  const act = useDo();
  return useMemo(() => acts<Job>()('job', {
    open: { label: 'Open', icon: Play, does: (job) => go(toApp('computers', `job/${job.id}`)) },
    stop: {
      label: 'Stop', icon: Square, fits: (job) => !isOver(job.state), not: (job) => (job.yours ? undefined : 'Needs Write'),
      command: (job) => `nbk job stop ${job.id}`,
      does: (job) => { act('stop_job', { id: job.id }); },
    },
    again: {
      label: 'Run again', icon: RotateCcw, fits: (job) => isOver(job.state),
      not: (job) => (!job.yours ? 'Needs Write' : job.secrets.length > 0 && !job.automatic ? 'Its secrets are gone' : undefined),
      command: (job) => `nbk job again ${job.id}`,
      does: (job) => { void act('run_job_again', { id: job.id }).done.then((next) => go(toApp('computers', `job/${next.id}`))).catch(() => {}); },
    },
  }), [act]);
}

/** Where it ran last, or who started it if that is not known. */
const where = (job: Job): string => triesOf(job).at(-1)?.computer?.name ?? job.turns.at(-1)?.computer?.name ?? '';

export function JobList({ jobs, onEnd, at = true }: { jobs: readonly Job[]; onEnd?: () => void; /** Whether to say on which computer. */ at?: boolean }) {
  const client = useClient();
  const words = useWords();
  const its = useJobActs();
  const all = useMemo((): Acts<Job> => [its.open, its.stop, its.again], [its]);
  const draw = useCallback((job: Job): Thing => ({
    id: job.id, name: job.title,
    live: stateOf(job, words.ago),
    note: [at && where(job), job.who.user?.name, words.ago(job.asked)].filter(Boolean).join(', '),
  }), [words, at]);
  return (
    <Browse
      label="Jobs" things={jobs} draw={draw} acts={all} onOpen={(job) => its.open.does(job)} {...(onEnd && { onEnd })}
      columns={[
        { id: 'state', name: 'State', matters: 9, of: (job: Job) => <Status live={stateOf(job, words.ago)} /> },
        ...(at ? [{ id: 'where', name: 'Computer', matters: 2, of: where }] : []),
        { id: 'who', name: 'For', matters: 1, of: (job: Job) => job.who.user?.name ?? '' },
        { id: 'took', name: 'Took', size: 'number', matters: 0, of: (job: Job) => { const first = triesOf(job)[0]; return first ? long(first.began, job.ended ?? client.now()) : ''; } },
        { id: 'at', name: 'Started', matters: 3, of: (job: Job) => words.ago(job.asked) },
      ]}
    />
  );
}
