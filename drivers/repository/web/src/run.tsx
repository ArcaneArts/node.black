// One run of a workflow: its jobs, what each step printed, and what it left.

import { NodeScreen, toApp, useLinks, usePrinted } from '@node-black/app';
import { type Entry, refToRecord, useAsk, useAskAll, useClient, useRecords } from '@node-black/client';
import { Act, ActRow, type Acts, acts, Ago, Code, Face, Facts, Go, Headline, List, Loading, Mark, Nothing, type Panel, Printed, Prose, type Row, Section, say, Status, Strip, Strong, Text, usePerson, useWords } from '@node-black/ui';
import { CircleCheck, CircleDashed, CircleMinus, CircleX, Download, Info, Link2, LoaderCircle, RotateCcw, Square } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { short } from './data.ts';
import { usePlaces } from './places.ts';
import { eventOf, inOrder, isOver, jobOf, liveOf, type PrintedStep, type Run, type RunJob, runOf, type RunState, saidOf, type Step, stepsIn, took } from './runs-model.ts';

export const ICONS: Readonly<Record<RunState, typeof CircleCheck>> = { waiting: CircleDashed, running: LoaderCircle, passed: CircleCheck, failed: CircleX, stopped: CircleMinus, skipped: CircleMinus };

/** The clock, while something goes on. */
function useSeconds(on: boolean): void {
  const [, again] = useState(0);
  useEffect(() => {
    if (!on) return;
    const timer = setInterval(() => again((n) => n + 1), 1000);
    return () => clearInterval(timer);
  }, [on]);
}

/** What can be done to a run, on its page and in the list. */
export function useRunActs(node: Entry) {
  const client = useClient();
  return useMemo(() => {
    const not = () => (node.level === 'read' ? 'Needs Write' : undefined);
    const does = (action: string, input: Record<string, unknown>, said: string) => (run: Run) => {
      client.do('call', { ref: node.ref, action, on: run.id, input }).done.then(() => say(said), () => {});
    };
    return acts<Run>()('run', {
      stop: { label: 'Stop', icon: Square, fits: (run: Run) => !isOver(run.state), not: (run: Run) => not() ?? (run.stopping ? 'It is ending' : undefined), does: does('stop_run', {}, 'It ends') },
      again: { label: 'Run again', icon: RotateCcw, fits: (run: Run) => isOver(run.state), not, does: does('run_again', {}, 'It runs again, for you') },
      failed: { label: 'Run what failed again', icon: RotateCcw, fits: (run: Run) => run.state === 'failed' || run.state === 'stopped', not, does: does('run_again', { failed: true }, 'What failed runs again, for you') },
    });
  }, [client, node]);
}

export function RunPage({ node, id }: { node: Entry; id: string }) {
  const places = usePlaces(node);
  const links = useLinks();
  const ref = refToRecord(node.ref, 'run', id);
  const { data, error } = useAsk('get_record', { ref });
  const run = useMemo(() => data && runOf(data.record), [data]);
  const { records, loading } = useRecords(node.ref, { kind: 'run_job', only: [{ field: 'run', is: 'equal', value: id }], limit: 1000 });
  const jobs = useMemo(() => inOrder(records.map(jobOf)), [records]);
  const { records: left } = useRecords(node.ref, { kind: 'run_file', only: [{ field: 'run', is: 'equal', value: id }], limit: 200 });
  const its = useRunActs(node);
  // A job that was given out waits until a computer is free, which only it knows.
  const out = useMemo(() => jobs.filter((one) => one.state === 'running' && one.job).map((one) => one.job as string), [jobs]);
  const answers = useAskAll('get_job', useMemo(() => out.map((id) => ({ id })), [out]));
  const waits = useMemo(() => new Set(out.filter((_, i) => answers[i]?.data?.state === 'waiting')), [out, answers]);
  const back = { to: places.home('runs'), name: 'Runs' };
  if (error) return <NodeScreen node={node} title="Run" back={back} panel={null}><Nothing title="There is no such run here">Only the newest thousand are kept.</Nothing></NodeScreen>;
  if (!run) return <NodeScreen node={node} title="Run" back={back} panel={null}><Loading /></NodeScreen>;
  const over = isOver(run.state);
  const real = jobs.filter((one) => !one.isMany);
  // What somebody came for: the one they pressed, or else the one that failed.
  const open = real.find((one) => one.id === places.job) ?? real.find((one) => one.state === 'failed') ?? real.find((one) => one.state === 'running') ?? real.find((one) => one.state !== 'skipped') ?? real[0];
  const more: Acts<Entry> = [
    { id: 'run.link', label: 'Copy link', icon: Link2, does: () => links.copy(places.toRun(id)) },
  ];
  const panel: Panel = { name: 'About', icon: Info, children: <About node={node} run={run} /> };
  return (
    <NodeScreen
      node={node} title={run.title} back={back} acts={more} panel={panel}
      main={<Act main do={over ? (run.state === 'failed' && jobs.length > 1 ? its.failed : its.again) : its.stop} on={run} />}
      strip={run.changed && <Strip tone="attention" title="This pull request changes the workflow.">Look at what it changes before you trust the result.</Strip>}
    >
      <Told run={run} />
      {run.why && over && <Strip tone={run.state === 'failed' ? 'trouble' : 'attention'} title={run.state === 'failed' ? 'It did not run.' : 'It was ended.'}>{sentence(run.why)}</Strip>}
      {run.state === 'failed' && jobs.length > 1 && <ActRow><Act do={its.again} on={run} /></ActRow>}
      {loading ? <Loading /> : real.length === 0 ? null : (
        <>
          {real.length > 1 && (
            <Section title="Jobs">
              <List label="Jobs" few={30} chosen={open?.id ?? null} rows={real.map((one): Row => ({ id: one.id, name: one.name, icon: ICONS[one.state], note: one.state === 'skipped' || one.state === 'stopped' ? sentence(one.why) : undefined, end: endOfJob(one, one.job !== null && waits.has(one.job)), to: places.toRun(id, one.id) }))} />
            </Section>
          )}
          {open && <JobSteps key={`${open.id} ${open.job}`} job={open} alone={real.length === 1} />}
        </>
      )}
      <Marks node={node} run={run} jobs={real} />
      {real.filter((one) => one.summary.trim()).map((one) => <Section key={one.id} title={real.length > 1 ? `Summary of ${one.name}` : 'Summary'}><Prose text={one.summary} /></Section>)}
      {left.length > 0 && <Left node={node} files={left.map(({ id, fields }) => ({ id, name: String(fields.name ?? ''), blob: String(fields.file ?? ''), until: typeof fields.until === 'number' ? fields.until : null }))} />}
      <Notes run={run} jobs={real} />
    </NodeScreen>
  );
}

const sentence = (text: string): string => (text === '' ? '' : `${text.slice(0, 1).toUpperCase()}${text.slice(1)}${/[.!?]$/.test(text) ? '' : '.'}`);

function endOfJob(job: RunJob, waits: boolean) {
  if (waits) return 'Waits for a computer';
  if (job.state === 'failed') return <Status live={liveOf('failed')} />;
  if (job.state === 'running') return <Status live={liveOf('running')} />;
  if (job.state === 'passed' && job.began !== null && job.ended !== null) return took(job.began, job.ended);
  return liveOf(job.state).text;
}

/** One sentence about the whole: who, why, where and how it went. */
function Told({ run }: { run: Run }) {
  const client = useClient();
  const who = usePerson(run.who).name;
  useSeconds(!isOver(run.state));
  const where = run.branch || run.ref.replace(/^refs\/(heads|tags)\//, '');
  const time = run.began !== null ? took(run.began, run.ended ?? client.now()) : null;
  const how = { waiting: 'waits', running: 'is running', passed: 'passed', failed: 'failed', stopped: 'was stopped', skipped: 'had nothing to do' }[run.state];
  return <Headline><Strong>{run.name}</Strong> {how}{time && (run.state === 'running' ? ` since ${time}` : ` after ${time}`)}. It ran because of {eventOf(run.event)} on <Mark>{where}</Mark>, for <Strong>{who}</Strong>.</Headline>;
}

/** The steps of a job, each with what it printed. What goes on right now is open. */
function JobSteps({ job, alone }: { job: RunJob; alone: boolean }) {
  const { data: known } = useAsk('get_job', job.job ? { id: job.job } : null);
  const turn = known?.turns.findLast((one) => !one.refused)?.turn ?? null;
  const printed = usePrinted(job.job ?? '', job.job ? turn : null);
  const { before, steps } = useMemo(() => stepsIn(printed.text), [printed.text]);
  useSeconds(job.state === 'running');
  // Once it is over, what the computer said at the end counts.
  const all: PrintedStep[] = job.steps.length > 0 ? job.steps.map((one, i) => ({ ...one, text: steps[i]?.text ?? '' })) : steps.filter((one) => one.name !== '');
  const now = all.findLastIndex((one) => one.end === null);
  const failed = all.findIndex((one) => one.end === 'failure' && !one.forgiven);
  const opens = now >= 0 ? now : failed;
  const where = known?.turns.findLast((one) => !one.refused)?.computer?.name;
  const title = alone ? 'Steps' : job.name;
  return (
    <Section title={title} act={job.job ? <Go quiet to={toApp('computers', `job/${job.job}`)}>{where ? `On ${where}` : 'The job'}</Go> : undefined}>
      {job.why && job.state === 'failed' && failed < 0 && <Text>{sentence(job.why)}</Text>}
      {!job.job ? <Text quiet>{job.state === 'waiting' ? 'It waits for others before it.' : job.state === 'failed' ? 'It never began.' : 'It did not run.'}</Text>
        : all.length === 0 ? (printed.loading && job.state !== 'running' ? <Loading /> : <Text quiet>{known?.state === 'waiting' ? sentence(known.why ?? 'It waits for a computer') : before.trim() ? 'It gets ready.' : 'It begins.'}</Text>)
        : (
          <List
            label={`Steps of ${job.name}`} few={60} opens={opens >= 0 ? String(opens) : null}
            rows={all.map((one, i): Row => ({ id: String(i), name: one.name || `Step ${i + 1}`, icon: iconOf(one), dim: one.end === 'skipped', leaf: one.end === 'skipped', end: endOfStep(one) }))}
            unfold={(row) => { const one = all[Number(row.id)]; return <Printed label={`What ${row.name} printed`} live={one?.end === null} text={one?.text ?? ''} />; }}
          />
        )}
      {before.trim() && all.length === 0 && <Printed label="Getting ready" live text={before} />}
      {printed.cut && <Text quiet small>The beginning is not here. <Act plain do={{ label: 'Show all of it', does: printed.whole }} /></Text>}
    </Section>
  );
}

const iconOf = (one: Step) => (one.end === null ? LoaderCircle : one.end === 'success' ? CircleCheck : one.end === 'failure' ? CircleX : CircleMinus);
function endOfStep(one: Step) {
  if (one.end === 'failure' && !one.forgiven) return <Status live={liveOf('failed')} />;
  if (one.end === null) return <Status live={liveOf('running')} />;
  if (one.end === 'success' && one.began !== null && one.ended !== null) return took(one.began, one.ended);
  return saidOf(one);
}

/** What steps wanted people to see, with the lines it is about. */
function Marks({ node, run, jobs }: { node: Entry; run: Run; jobs: readonly RunJob[] }) {
  const places = usePlaces(node);
  const all = jobs.flatMap((job) => job.marks.map((one, i) => ({ ...one, id: `${job.id} ${i}`, job: job.name }))).filter((one) => one.path !== null || one.level !== 'error');
  if (all.length === 0) return null;
  return (
    <Section title="What it says about the code">
      <List
        label="Marks" few={12}
        rows={all.map((one): Row => ({
          id: one.id, name: one.title || one.text.split('\n')[0] || 'Look here', icon: one.level === 'error' ? CircleX : Info,
          note: one.path ? `${one.path}${one.line ? `, line ${one.line}` : ''}${jobs.length > 1 ? `, in ${one.job}` : ''}` : one.job,
          ...(one.path && { to: places.to({ name: run.commit, path: one.path }, 'files', one.line ?? undefined) }),
        }))}
      />
    </Section>
  );
}

function Left({ node, files }: { node: Entry; files: readonly { id: string; name: string; blob: string; until: number | null }[] }) {
  const client = useClient();
  const { ago } = useWords();
  return (
    <Section title="Files it left">
      <List
        label="Files it left"
        rows={files.map((one): Row => ({ id: one.id, name: one.name, icon: Download, note: one.until === null ? undefined : `Kept until ${ago(one.until)}` }))}
        onOpen={(row) => { const one = files.find((file) => file.id === row.id); if (one) window.location.assign(client.wire.address({ ref: refToRecord(node.ref, 'run_file', one.id), blob: one.blob }, { download: true })); }}
      />
    </Section>
  );
}

/** What was different from what the file says. */
function Notes({ run, jobs }: { run: Run; jobs: readonly RunJob[] }) {
  const missing = [...new Set(jobs.flatMap((one) => one.missing))];
  const notes = run.notes.filter((one) => !one.stops);
  if (missing.length + notes.length === 0) return null;
  return (
    <Section title="Good to know" quiet>
      {missing.length > 0 && <Text quiet>{missing.join(', ')} {missing.length === 1 ? 'was' : 'were'} empty here. {missing.length === 1 ? 'That secret is' : 'Those secrets are'} not for this branch, or nobody set {missing.length === 1 ? 'it' : 'them'}.</Text>}
      {notes.map((one) => <Text key={`${one.line} ${one.text}`} quiet>Line {one.line}: {one.text}.</Text>)}
    </Section>
  );
}

function About({ node, run }: { node: Entry; run: Run }) {
  const places = usePlaces(node);
  const person = usePerson(run.who);
  return (
    <Facts
      facts={[
        { name: 'Number', value: `#${run.number}` },
        { name: 'Workflow', value: <Go to={places.to({ name: run.commit, path: run.path })}>{run.path}</Go> },
        { name: 'For', value: <><Face who={run.who} /> {person.name}</> },
        { name: 'Commit', value: <Go to={places.toCommit(run.commit)}><Code>{short(run.commit)}</Code></Go> },
        ...(run.pull ? [{ name: 'Pull request', value: <Go to={places.toPull(run.pull)}>Open</Go> }] : []),
        { name: 'Started', value: <Ago at={run.at} /> },
        ...(run.attempt > 1 ? [{ name: 'Attempt', value: String(run.attempt) }] : []),
      ]}
    />
  );
}
