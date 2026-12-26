// One job: where it is, what it prints, and what it was asked to do.

import { toApp, toRef, useOfflineStrip, usePrinted } from '@node-black/app';
import { type Job, useAsk, useClient, useNode } from '@node-black/client';
import { Act, Ago, Code, Face, Facts, Go, List, Loading, Nothing, OneOf, Printed, type Row, Screen, Section, Status, Strip, Tag, Text, useWords } from '@node-black/ui';
import { CircleHelp, Info, SquareTerminal } from 'lucide-react';
import { Fragment, useEffect, useState } from 'react';
import { useJobActs } from './jobs.tsx';
import { cores, howOf, isOver, long, memory, stateOf, triesOf, whyOf } from './words.ts';

const BACK = { to: toApp('computers', 'jobs'), name: 'Jobs' };

export function JobPage({ id }: { id: string }) {
  const { data: job, error } = useAsk('get_job', { id });
  const offline = useOfflineStrip();
  if (!job) {
    return (
      <Screen title="Job" back={BACK} strip={offline}>
        {error ? <Nothing title="This job is not here" icon={CircleHelp}>It was removed, or it belongs to something you cannot open.</Nothing> : <Loading as="page" />}
      </Screen>
    );
  }
  return <Page job={job} />;
}

/** The clock, while something goes on. */
function useSeconds(on: boolean): void {
  const [, again] = useState(0);
  useEffect(() => {
    if (!on) return;
    const timer = setInterval(() => again((n) => n + 1), 1000);
    return () => clearInterval(timer);
  }, [on]);
}

function Page({ job }: { job: Job }) {
  const client = useClient();
  const words = useWords();
  const its = useJobActs();
  const offline = useOfflineStrip();
  const tries = triesOf(job);
  const last = tries.at(-1);
  // The last one, unless somebody looks at an earlier one.
  const [picked, setPicked] = useState<number | null>(null);
  const turn = tries.find((one) => one.turn === picked) ?? last;
  const over = isOver(job.state);
  const printed = usePrinted(job.id, turn?.turn ?? null);
  useSeconds(!over);
  const now = stateOf(job, words.ago);
  const why = whyOf(job);
  const first = tries[0];
  return (
    <Screen
      title={job.title} back={BACK} strip={offline} acts={[its.stop, its.again]} on={job}
      main={<Act main do={over ? its.again : its.stop} on={job} />}
      panel={{ name: 'About', icon: Info, children: <About job={job} /> }}
    >
      {job.state === 'failed'
        ? <Strip tone="trouble" title="It failed.">{why}</Strip>
        : <Status live={{ ...now, text: [now.text, first && `${long(first.began, job.ended ?? client.now())}`, last?.computer && `on ${last.computer.name}`].filter(Boolean).join(', ') }} />}
      {job.state !== 'failed' && why && <Text quiet>{why}</Text>}
      {tries.length > 1 && (tries.length <= 5
        ? <OneOf label="Which try" value={String(turn?.turn)} onPick={(one) => setPicked(Number(one) === last?.turn ? null : Number(one))} options={tries.map((one, i) => ({ id: String(one.turn), name: `Try ${i + 1}` }))} />
        : <Text quiet>Try {tries.length} of {job.tries}. The others are under About.</Text>)}
      {turn && turn !== last && <Text quiet>{howOf(turn)}.</Text>}
      {turn ? (
        printed.loading ? <Loading /> : (
          <Printed
            label="What it printed" text={printed.text} live={!printed.over}
            {...(printed.cut && { before: <>Only the end is here. <Act plain do={{ label: 'Show all of it', does: printed.whole }} /></> })}
          />
        )
      ) : <Nothing title={over ? 'It never ran' : 'Waiting for a computer'} icon={SquareTerminal}>{over ? undefined : 'It begins as soon as one is free.'}</Nothing>}
      <Left job={job} />
    </Screen>
  );
}

/** What it left, as folders to open. */
function Left({ job }: { job: Job }) {
  if (job.left.length === 0) return null;
  return <Section title="What it left">{job.left.map((ref) => <Go key={ref} to={toRef(ref)}>Open the folder</Go>)}</Section>;
}

function About({ job }: { job: Job }) {
  const home = useNode(job.ref).data?.name;
  const turns = job.turns.map((one, i): Row => ({
    id: String(one.turn), name: one.computer?.name ?? 'A computer you cannot see', note: howOf(one), dim: one.refused,
    end: one.ended === null ? undefined : long(one.began, one.ended), aside: i === job.turns.length - 1 && job.turns.length > 1 ? 'Last' : undefined,
    ...(one.computer && { to: toRef(one.computer.ref) }),
  }));
  const names = (all: readonly string[]) => all.map((one, i) => <Fragment key={one}>{i > 0 && ', '}<Code>{one}</Code></Fragment>);
  const env = Object.entries(job.env);
  return (
    <>
      <Facts facts={[
        { name: 'For', value: job.who.user ? <><Face who={job.who.user.id} /> {job.who.user.name}</> : 'Somebody' },
        ...(job.who.through ? [{ name: 'Through', value: job.who.through.name }] : []),
        { name: 'Started', value: <><Ago at={job.asked} />{job.automatic && ', by itself'}</> },
        ...(job.ended !== null ? [{ name: 'Over', value: <Ago at={job.ended} /> }] : []),
        { name: 'Belongs to', value: <Go to={toRef(job.ref)}>{home ?? 'Open'}</Go> },
        { name: 'Runs in', value: job.image ? <Code>{job.image}</Code> : 'The computer itself' },
        { name: 'Needs', value: [cores(job.cores), job.memory !== null && memory(job.memory)].filter(Boolean).join(', ') },
        ...(job.tags.length > 0 ? [{ name: 'Tags', value: job.tags.flatMap((one) => [<Tag key={one}>{one}</Tag>, ' ']) }] : []),
        ...(job.computer ? [{ name: 'Only on', value: job.computer.name }] : []),
        { name: 'Tries', value: job.tries === 1 ? 'Once' : `Up to ${job.tries}` },
        { name: 'Ends after', value: long(0, job.limit * 1000) },
        ...(job.secrets.length > 0 ? [{ name: 'Secrets', value: names(job.secrets) }] : []),
        ...(env.length > 0 ? [{ name: 'Environment', value: names(env.map(([name, value]) => `${name}=${value}`)) }] : []),
        ...(job.files.length > 0 ? [{ name: 'Files', value: names(job.files) }] : []),
      ]} />
      {(job.run ?? job.args.join(' ')) && <Section title="What it runs"><Printed label="What it runs" text={job.run ?? job.args.join(' ')} /></Section>}
      {turns.length > 0 && <Section title="Tries"><List label="Tries" rows={turns} /></Section>}
      <Text quiet small>Job <Code>{job.id}</Code></Text>
    </>
  );
}
