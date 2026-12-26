// One pull request: what it is about and what stands in its way, what it
// changes, and its commits. Comments stand beside all of it, also those about a
// line.

import { callAction, go, NodeComments, NodeScreen, toRef, useKinds, useLinks } from '@node-black/app';
import { type Entry, refToRecord, type Thread, useAsk, useClient, useList, useRecords } from '@node-black/client';
import { Act, ActMenu, ActRow, type Acts, Ago, type ComposeHandle, count, Dialog, Facts, Feed, Form, Go, Headline, List, Loading, Mark, Nothing, type Panel, People, Prose, Section, say, show, Status, Strip, Strong, Tabs, Tag, type Talk, Text, usePerson } from '@node-black/ui';
import { Check, CircleCheck, CircleDashed, CircleX, GitCommitHorizontal, Link2, MessageSquare, Pencil, RefreshCw, RotateCcw, ThumbsUp, X } from 'lucide-react';
import { useMemo, useRef, useState } from 'react';
import { Changes } from './changes.tsx';
import { Conflicts } from './conflicts.tsx';
import { type Commit, missingIn, type Pull, pullOf, type PullState, type Review, reviewOf, short, type Spot, spotOf, useLook, type Way, whoIs, whyNot } from './data.ts';
import { usePlaces } from './places.ts';
import { eventOf, runOf } from './runs-model.ts';
import { usePeople } from './pulls.tsx';

const WAYS: Readonly<Record<Way, { label: string; said: string }>> = {
  merge: { label: 'Merge, with every commit', said: 'merged' },
  squash: { label: 'Merge as one commit', said: 'merged as one commit' },
  rebase: { label: 'Put its commits on top', said: 'merged' },
};
const VERDICTS = { approved: 'approved it', changes: 'wants changes', comment: 'wrote about it' } as const;
const CHECKS = { waiting: { icon: CircleDashed, text: 'Waiting' }, running: { icon: CircleDashed, text: 'Running' }, passed: { icon: CircleCheck, text: 'Passed' }, failed: { icon: CircleX, text: 'Failed' }, skipped: { icon: CircleCheck, text: 'Left out' } } as const;

/** Does something to a pull request, and says so. */
type Does = (action: string, input: Record<string, unknown>, said: string) => void;

export function PullPage({ node, id }: { node: Entry; id: string }) {
  const client = useClient();
  const places = usePlaces(node);
  const links = useLinks();
  const { kind } = useKinds();
  const people = usePeople(node);
  const ref = refToRecord(node.ref, 'pull', id);
  const { data, error } = useAsk('get_record', { ref });
  const pull = useMemo(() => data && pullOf(data.record), [data]);
  const { data: state } = useLook<PullState>(node.ref, 'pull_state', pull ? {} : null, id);
  const { items: threads } = useList('comments', { ref });
  const { records } = useRecords(node.ref, { kind: 'review', only: [{ field: 'pull', is: 'equal', value: id }], sort: [{ field: 'at' }], limit: 200 });
  const reviews = useMemo(() => records.map(reviewOf), [records]);
  const [chosen, setChosen] = useState<string | null>(null);
  const [open, setOpen] = useState<boolean | undefined>(undefined);
  const [spot, setSpot] = useState<Spot | null>(null);
  const composer = useRef<ComposeHandle>(null);
  const talks = useMemo(() => threads.flatMap(talkOf), [threads]);
  const back = { to: places.home('pulls'), name: 'Pull requests' };

  if (error) return <NodeScreen node={node} title="Pull request" back={back} panel={null}><Nothing title="There is no such pull request here" /></NodeScreen>;
  if (!pull) return <NodeScreen node={node} title="Pull request" back={back} panel={null}><Loading /></NodeScreen>;

  const does: Does = (action, input, said) => {
    const it = client.do('call', { ref: node.ref, action, on: id, input });
    it.done.then(() => say(said, it.undo), () => {});
  };
  const mayWrite = node.level === 'write' || node.level === 'admin';
  const isOpen = pull.state === 'open';
  const edit = () => {
    const known = kind('repository');
    const action = known?.actions.find((one) => one.id === 'change_pull');
    if (known && action) callAction({ client, kind: known, action, node, on: id, people, start: { title: pull.title, text: pull.text, into: pull.into, draft: pull.draft, reviewers: [...pull.reviewers], labels: [...pull.labels] } });
  };
  const needs = () => (mayWrite ? undefined : 'Needs Write');
  const acts: Acts<Entry> = [
    { id: 'pull.edit', label: 'Edit', icon: Pencil, not: needs, does: edit },
    { id: 'pull.ready', label: 'It is ready for review', icon: Check, fits: () => isOpen && pull.draft, not: needs, does: () => does('change_pull', { draft: false }, 'Ready for review') },
    { id: 'pull.link', label: 'Copy link', icon: Link2, does: () => links.copy(toRef(ref)) },
    '-',
    { id: 'pull.close', label: 'Close without merging', icon: X, fits: () => isOpen, not: needs, does: () => does('close_pull', {}, 'Closed') },
    { id: 'pull.reopen', label: 'Open again', icon: RotateCcw, fits: () => pull.state === 'closed', not: needs, does: () => does('reopen_pull', {}, 'Open again') },
  ];
  const panel: Panel = {
    name: 'Comments', icon: MessageSquare, count: talks.length, onOpen: setOpen, ...(open !== undefined && { open }),
    children: (
      <NodeComments
        node={node} about={ref} talks={talks} chosen={chosen} onChoose={setChosen} ref={composer}
        place={spot && { value: spot, shown: `${spot.path}, line ${spot.line}`, onNot: () => setSpot(null) }}
        onWritten={() => { setSpot(null); setChosen(null); }}
      />
    ),
  };
  return (
    <NodeScreen
      node={node} title={pull.title} back={back} acts={acts} panel={panel}
      {...(isOpen && { main: <Bring pull={pull} state={state} may={mayWrite} does={does} /> })}
      strip={isOpen && state?.merges === 'conflicts' && <Strip tone="attention" title={`${whyNot({ ...state, missing: [] }, pull.into)}.`} {...(places.pullSide !== 'conflicts' && { act: { label: mayWrite ? 'Choose what stays' : 'Show them', does: () => go(places.toPull(id, 'conflicts')) } })} />}
    >
      <Tabs
        label="Pull request" at={places.pullSide} onGo={(side) => go(places.toPull(id, side))}
        tabs={[{ id: 'talk', name: 'About' }, { id: 'changes', name: 'Changes' }, { id: 'commits', name: 'Commits', ...(state?.ahead !== undefined && { count: state.ahead }) }, ...(isOpen && state?.merges === 'conflicts' ? [{ id: 'conflicts' as const, name: 'Conflicts', count: state.conflicts ?? 0 }] : [])]}
      />
      {places.pullSide === 'talk' ? <About node={node} pull={pull} state={state} reviews={reviews} does={does} may={mayWrite} />
        : !state ? <Loading />
        : places.pullSide === 'conflicts' ? <Conflicts node={node} pull={pull} state={state} may={mayWrite} />
        : places.pullSide === 'commits' ? <Commits node={node} pull={pull} state={state} />
        : (
          <Changes
            node={node} pull={pull} state={state} threads={threads}
            onTalk={(one) => { setChosen(one); setOpen(true); }}
            {...(mayWrite && { onNew: (to: Spot) => { setSpot(to); setChosen(null); setOpen(true); setTimeout(() => composer.current?.focus(), 60); } })}
          />
        )}
    </NodeScreen>
  );
}

/** A conversation, with the line it is about. */
function talkOf(thread: Thread): Talk[] {
  const [first, ...rest] = thread.remarks.map((each) => ({ id: each.id, who: each.who.user?.id ?? '', at: each.at, text: each.text }));
  const spot = spotOf(thread.place);
  return first ? [{ id: thread.id, remarks: [first, ...rest], quote: spot ? `${spot.path}, line ${spot.line}` : undefined }] : [];
}

/** The button that brings it in, in every way this branch allows. */
function Bring({ pull, state, may, does }: { pull: Pull; state: PullState | undefined; may: boolean; does: Does }) {
  const not = !may ? 'Needs Write' : !state ? 'Looking whether it fits' : whyNot(state, pull.into);
  const ways = state?.ways ?? ['merge'];
  const acts = ways.map((how) => ({ id: `pull.${how}`, label: ways.length > 1 ? WAYS[how].label : 'Merge', icon: Check, not: () => not, does: () => does('merge_pull', { how, seen: pull.head }, `${pull.title} is ${WAYS[how].said}`) }));
  const [only] = acts;
  return acts.length === 1 && only ? <Act main do={only} /> : <ActMenu main label="Merge" icon={Check} about="Merge" acts={acts} on={undefined} />;
}

function About({ node, pull, state, reviews, does, may }: { node: Entry; pull: Pull; state: PullState | undefined; reviews: readonly Review[]; does: Does; may: boolean }) {
  const client = useClient();
  const places = usePlaces(node);
  const author = usePerson(pull.author).name;
  const ender = usePerson(pull.by ?? '').name;
  const isOpen = pull.state === 'open';
  const mine = pull.author === client.me;
  const commits = state?.ahead === undefined ? 'its commits' : count(state.ahead, 'commit');
  const not = state && isOpen ? whyNot(state, pull.into) : undefined;
  return (
    <>
      <Headline>
        <Strong>{author}</Strong>{pull.state === 'merged' ? ' made this, and ' : isOpen ? ` wants to merge ${commits} into ` : ' wanted to merge this into '}
        {pull.state === 'merged' ? <><Strong>{ender}</Strong> merged it into <Mark>{pull.into}</Mark></> : <Mark>{pull.into}</Mark>}.
        {isOpen && state && (pull.draft ? ' It is not finished.' : not ? ` ${not}.` : ' It can go in.')}
      </Headline>
      {isOpen && (
        <ActRow>
          {!mine && <Act do={{ label: 'Approve', icon: ThumbsUp, does: () => does('review', { says: 'approved', seen: pull.head }, 'Approved') }} />}
          <Act do={{ label: mine ? 'Write about all of it' : 'Say what should change', icon: MessageSquare, does: () => askReview(mine ? 'comment' : 'changes', pull, does) }} />
          {may && state?.merges === 'clean' && (state.behind ?? 0) > 0 && <Act do={{ label: `Bring ${pull.into} in`, icon: RefreshCw, does: () => does('catch_up_pull', {}, `${pull.from} has everything from ${pull.into}`) }} />}
        </ActRow>
      )}
      {pull.text.trim() && <Section title="What and why"><Prose text={pull.text} /></Section>}
      <Checks node={node} pull={pull} state={state} />
      {reviews.length > 0 && (
        <Section title="Reviews">
          <Feed title="" most={20} happened={reviews.map((one) => ({ id: one.id, who: one.who, did: saidIn(one, pull), at: one.at }))} />
        </Section>
      )}
      <Section title="Details">
        <Facts
          facts={[
            { name: 'Number', value: `#${pull.number}` },
            { name: 'Branch', value: <Go to={places.to({ name: pull.from, path: '' })}>{pull.from}</Go> },
            { name: 'Opened', value: <Ago at={pull.opened} /> },
            ...(pull.ended !== null ? [{ name: pull.state === 'merged' ? 'Merged' : 'Closed', value: <Ago at={pull.ended} /> }] : []),
            ...(pull.reviewers.length > 0 ? [{ name: 'Asked to look', value: <People who={pull.reviewers} /> }] : []),
            ...(pull.labels.length > 0 ? [{ name: 'Labels', value: <>{pull.labels.map((one) => <Tag key={one}>{one}</Tag>)}</> }] : []),
          ]}
        />
      </Section>
    </>
  );
}

/** `approved it`, with what somebody should know about that. */
function saidIn({ says, text, commit, counts }: Review, { head }: Pull): string {
  const verdict = says === 'approved' && commit !== head ? 'approved an earlier version' : VERDICTS[says];
  const about = says !== 'comment' && !counts ? `${verdict}, which does not count without Write` : verdict;
  return text ? `${about}: ${text}` : about;
}

function askReview(says: 'changes' | 'comment', { head }: Pull, does: Does): void {
  const title = says === 'changes' ? 'What should change?' : 'What do you want to say?';
  show((close) => (
    <Dialog title={title} onClose={close}>
      <Form
        fields={[
          { id: 'text', name: 'Your words', holds: 'text', long: true, required: true },
          ...(says === 'changes' ? [{ id: 'blocks', name: 'It should not go in before that', holds: 'bool' as const }] : []),
        ]}
        start={{ blocks: says === 'changes' }} does="Send" onCancel={close}
        onSave={(values) => {
          does('review', { says: values.blocks === true ? 'changes' : 'comment', text: values.text, seen: head }, 'Sent');
          close();
        }}
      />
    </Dialog>
  ));
}

/** What programs outside say about its newest commit, and what else is
 * missing. */
function Checks({ node, pull, state }: { node: Entry; pull: Pull; state: PullState | undefined }) {
  const { records } = useRecords(node.ref, { kind: 'check', only: [{ field: 'commit', is: 'equal', value: pull.head }], limit: 100 });
  // Two workflows can have a job of the same name, and one runs for the push and for
  // the pull request.
  const { records: runs } = useRecords(node.ref, { kind: 'run', only: [{ field: 'commit', is: 'equal', value: pull.head }], limit: 100 });
  const from = new Map(runs.map(runOf).map((one) => [one.id, `${one.name}, for ${eventOf(one.event)}`]));
  const places = usePlaces(node);
  const missing = (state?.missing ?? []).filter((one) => one.what !== 'how' && one.what !== 'draft' && !(one.what === 'check' && records.some(({ fields }) => one.why.startsWith(`${String(fields.name)} is `))));
  if (pull.state !== 'open' || (records.length === 0 && missing.length === 0)) return null;
  return (
    <Section title="Before it goes in">
      <List
        label="Before it goes in"
        rows={[
          ...missing.map((one) => ({ id: one.why, name: missingIn(one), icon: CircleDashed })),
          ...records.map(({ id, fields }) => {
            const { icon, text } = CHECKS[fields.state as keyof typeof CHECKS] ?? CHECKS.waiting;
            return {
              id, name: String(fields.name ?? ''), icon, note: [fields.text, fields.link, from.get(String(fields.run))].filter((one) => typeof one === 'string' && one).join(', ') || undefined,
              ...(typeof fields.run === 'string' && { to: places.toRun(fields.run, typeof fields.job === 'string' ? fields.job : undefined) }),
              end: fields.state === 'failed' ? <Status live={{ tone: 'trouble', text }} /> : text,
            };
          }),
        ]}
      />
    </Section>
  );
}

function Commits({ node, pull, state }: { node: Entry; pull: Pull; state: PullState }) {
  const places = usePlaces(node);
  const { data } = useLook<{ rows: { commit: Commit }[]; next: unknown }>(node.ref, 'commits', { from: [pull.head], ...(state.base && { without: [state.base] }), limit: 250 });
  if (!data) return <Loading />;
  return (
    <>
      <List
        label="Commits" few={50}
        rows={data.rows.map(({ commit }) => ({ id: commit.id, name: commit.title || 'No message', icon: GitCommitHorizontal, face: whoIs(commit.author), note: <>{commit.author.name}, <Ago at={commit.committer.time} /></>, end: short(commit.id), to: places.toCommit(commit.id) }))}
      />
      {data.next !== null && <Text quiet>Older ones are not shown.</Text>}
    </>
  );
}
