// The page of a computer: whether it is there, what it does, and what it allows.

import { go, type KindScreen, NodeScreen, toApp, useAddress, useRoute, useSetup } from '@node-black/app';
import { type CodeToJoin, type Entry, type Program, useAsk, useClient, useDo, useList, useRecords } from '@node-black/client';
import { Act, type Acts, Ago, Copy, Dialog, Facts, Form, Go, Heading, List, Loading, Nothing, type Row, say, Section, show, Status, Strip, Tabs, Tag, Text, useWords } from '@node-black/ui';
import { KeyRound, Play, Square, Tags, Unplug } from 'lucide-react';
import { type ReactNode, useMemo, useState } from 'react';
import { FileSide } from './files.tsx';
import { JobList } from './jobs.tsx';
import { ScreenSide } from './screen.tsx';
import { askWhatToRun } from './start.tsx';
import { TerminalSide } from './terminal.tsx';
import { type About, aboutOf, cores, forWhom, GIVES, inShort, isOver, memory, processorOf, systemOf, tagsIn, thereOf } from './words.ts';

/** The sides of the page. Whoever takes up more room than a section has one. */
type Side = 'about' | 'terminal' | 'files' | 'screen';

/** How the Computers app shows one: by its name, with the way back to all. */
interface InApp { title?: string; back?: { to: string; name: string } }

export default function ComputerPage({ node, at, title, back }: KindScreen & InApp) {
  const { query } = useRoute();
  const show = query.get('show');
  if (at.kind === 'path') return <FileSide node={node} at={at} />;
  if (show === 'files') return <FileSide node={node} at={at} />;
  if (show === 'screen') return <ScreenSide node={node} />;
  return show === 'terminal' ? <TerminalSide node={node} /> : <Overview node={node} own={{ ...(title !== undefined && { title }), ...(back && { back }) }} />;
}

/** The ways from one side to the other. A phone has no room for them beside a
 * terminal, and goes back instead. */
export function Sides({ node, at }: { node: Entry; at: Side }) {
  const address = useAddress();
  return <Tabs<Side> label="Computer" at={at} onGo={(to) => go(address(node, { query: to === 'about' ? '' : `show=${to}` }))} tabs={[{ id: 'about', name: 'Overview' }, { id: 'terminal', name: 'Terminal' }, { id: 'files', name: 'Files' }, { id: 'screen', name: 'Screen' }]} />;
}

function Overview({ node, own }: { node: Entry; own: InApp }) {
  const client = useClient();
  const words = useWords();
  const { records, loading } = useRecords(node.ref, { kind: 'about', limit: 1 });
  const { data, error } = useAsk('programs', { ref: node.ref });
  const program = data?.[0];
  const it = aboutOf(records[0]);
  const writes = node.level === 'write' || node.level === 'admin';
  const act = useDo();
  const needs = writes ? undefined : 'Needs Write';
  const cutOff = () => {
    act('cut_off', { ref: node.ref });
    say(`${node.name} has to join again`);
  };
  const all: Acts<Entry> = [
    { id: 'computer.tags', label: 'Change tags', icon: Tags, not: () => needs, does: () => askTags(node, it, act) },
    { id: 'computer.join', label: 'Let another computer in', icon: KeyRound, fits: () => program?.joined === true, not: () => needs, does: () => show((close) => <Dialog title="Let a computer in" onClose={close}><Invite node={node} instead /></Dialog>) },
    { id: 'computer.cut', label: 'Cut off', icon: Unplug, fits: () => program?.joined === true, not: () => needs, command: () => `nbk op cut_off ref=${node.ref}`, does: cutOff },
  ];
  const run = <Act main do={{ label: 'Run something', icon: Play, not: () => needs, does: () => askWhatToRun(client, node) }} />;
  const live = thereOf(program, words.ago);
  const page = (children: ReactNode, main?: ReactNode) => <NodeScreen node={node} {...own} acts={all} {...(main !== undefined && { main })}>{children}</NodeScreen>;
  if (error) return page(<Nothing title="We cannot say whether it is there">{error.message}</Nothing>);
  if (!program || loading) return page(<Loading as="page" />);
  if (!program.joined) return page(writes ? <Invite node={node} /> : <Nothing title="No computer has joined yet">Whoever has Write here can let one in.</Nothing>);
  return page(
    <>
      {writes && <Sides node={node} at="about" />}
      <Heading name={node.name}>{inShort(it)}</Heading>
      {program.here ? live && <Status live={live} /> : <Strip tone="attention" title="It is not connected.">{program.since === null ? 'It has not been seen since the server was started.' : <>Last seen <Ago at={program.since} />. Jobs for it wait until it is back.</>}</Strip>}
      <Doing node={node} program={program} />
      <Jobs node={node} />
      <Allows it={it} />
      <Section title="About it">
        <Facts facts={[
          { name: 'System', value: systemOf(it) },
          { name: 'Processor', value: [processorOf(it), it.cores > 0 && cores(it.cores)].filter(Boolean).join(', ') },
          { name: 'Memory', value: memory(it.memory) },
          { name: 'Containers', value: it.containers || 'It cannot run any' },
          ...(it.contained ? [{ name: 'Runs in', value: 'A container itself' }] : []),
          { name: 'Tags', value: [...it.tags, ...it.own].flatMap((one) => [<Tag key={one}>{one}</Tag>, ' ']) },
          ...(it.host ? [{ name: 'Its own name', value: it.host }] : []),
          ...(it.joined > 0 ? [{ name: 'Here since', value: <Ago at={it.joined} /> }] : []),
          { name: 'Key', value: it.key },
        ]} />
      </Section>
      {writes && <Used node={node} />}
    </>, run);
}

/** Lets a computer in: a line to type there. */
function Invite({ node, instead = false }: { node: Entry; instead?: boolean }) {
  const client = useClient();
  const { origin } = useSetup();
  const words = useWords();
  const [code, setCode] = useState<CodeToJoin>();
  const [busy, setBusy] = useState(false);
  const make = async () => {
    setBusy(true);
    try {
      setCode(await client.wire.run('join_code', { ref: node.ref }));
    } catch (e) {
      say(e instanceof Error ? e.message : 'That did not work');
    }
    setBusy(false);
  };
  if (!code) {
    const act = { label: 'Make a code', icon: KeyRound, not: () => (busy ? 'It is on its way' : undefined), does: () => void make() };
    if (instead) return <><Text>The computer that is here now is out once another one joins.</Text><Act main do={act} /></>;
    return <Nothing title="No computer here yet" act={act}>Make a code, and type it on the computer. It dials out by itself, so nobody has to open a port.</Nothing>;
  }
  return (
    <Section title="Type this on the computer">
      <Copy text={`nbk worker join ${origin} ${code.code}`} />
      <Text quiet>It works once, until {words.clock(code.until)}. What the computer gives, and to whom, is decided on the computer itself. At first it gives everything to you, and only jobs in containers to others.</Text>
      <Text quiet small>The computer shows the key of this server. It has to be {code.server}.</Text>
    </Section>
  );
}

function askTags(node: Entry, it: About, act: ReturnType<typeof useDo>): void {
  show((close) => (
    <Dialog title={`Tags of ${node.name}`} onClose={close}>
      <Form
        does="Save" onCancel={close} start={{ tags: it.tags.join(', ') }}
        fields={[{ id: 'tags', name: 'Tags', holds: 'text', example: 'gpu, office', help: `Jobs choose computers by these. It has ${it.own.join(', ') || 'none'} by itself.` }]}
        onSave={(values) => {
          const tags = tagsIn(typeof values.tags === 'string' ? values.tags : '');
          if (tags.some((one) => !/^[\p{L}\p{N}_.:-]+$/u.test(one))) return { tags: 'Letters, digits, and - _ . : between them' };
          const doing = act('call', { ref: node.ref, action: 'set_tags', input: { tags } });
          say('Tags saved', doing.undo);
          close();
          return undefined;
        }}
      />
    </Dialog>
  ));
}

const WHAT: Readonly<Record<string, string>> = Object.fromEntries(GIVES.map(({ id, name }) => [id, name]));

/** Who is using it right now. Jobs are in their own list. */
function Doing({ node, program }: { node: Entry; program: Program }) {
  const words = useWords();
  const act = useDo();
  const uses = program.uses.filter((one) => one.what !== 'jobs');
  if (uses.length === 0) return null;
  return (
    <Section title="Right now">
      <List
        label="Right now"
        rows={uses.map((one): Row => ({ id: one.id, name: one.who.user?.name ?? 'Somebody', note: `${WHAT[one.what] ?? one.what}, since ${words.clock(one.at)}` }))}
        acts={[{ id: 'use.end', label: 'End it', icon: Square, does: (row) => { act('end_use', { ref: node.ref, id: row.id }); } }]}
      />
    </Section>
  );
}

function Jobs({ node }: { node: Entry }) {
  const { items } = useList('jobs', { computer: node.ref, limit: 10 });
  // What goes on comes first, whenever it was started.
  const sorted = useMemo(() => [...items].sort((a, b) => Number(isOver(a.state)) - Number(isOver(b.state))), [items]);
  return (
    <Section title="Jobs" act={<Go quiet to={toApp('computers', 'jobs')}>All jobs</Go>}>
      {items.length === 0 ? <Text quiet>Nothing has run here that you can see.</Text> : <JobList jobs={sorted} at={false} />}
    </Section>
  );
}

/** What its owner lets people do. It decides on the computer, so it is not to be
 * changed here. */
function Allows({ it }: { it: About }) {
  const { data: users } = useAsk('avatars', {});
  const nameOf = (handle: string) => users?.items.find((one) => one.handle === handle || one.id === handle)?.name ?? handle;
  if (!it.gives) return null;
  const { to, commands } = it.gives;
  return (
    <Section title="What it allows">
      <List
        label="What it allows"
        rows={GIVES.map(({ id, name }): Row => ({
          id, name, dim: !to[id]?.length,
          note: [forWhom(to[id], nameOf), id === 'jobs' && to[id]?.length && `up to ${cores(it.gives?.cores ?? 0)} and ${memory(it.gives?.memory ?? 0)}`, id === 'jobs' && to[id]?.length && !commands && 'only in containers'].filter(Boolean).join(', '),
        }))}
      />
      <Text quiet small>This is set on the computer, and it has the last word.</Text>
    </Section>
  );
}

function Used({ node }: { node: Entry }) {
  const words = useWords();
  const { items } = useList('uses', { ref: node.ref, limit: 20 });
  const past = items.filter((one) => one.ended !== null);
  if (past.length === 0) return null;
  return (
    <Section title="Who used it" quiet>
      <List label="Who used it" few={5} rows={past.map((one): Row => ({ id: one.id, name: one.who.user?.name ?? 'Somebody', aside: WHAT[one.what] ?? one.what, note: one.how ?? undefined, end: words.ago(one.at) }))} />
    </Section>
  );
}
