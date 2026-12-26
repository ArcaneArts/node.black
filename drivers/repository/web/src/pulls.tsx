// Every pull request, and making a new one.

import { go } from '@node-black/app';
import { type Client, type Entry, Problem, useAsk, useClient, useRecords } from '@node-black/client';
import { Act, ActRow, Ago, Browse, type Column, Dialog, Form, Loading, Nothing, OneOf, say, show, type Thing, usePerson, useWords } from '@node-black/ui';
import { GitPullRequestArrow, GitPullRequestClosed, GitPullRequestDraft, Merge, Plus } from 'lucide-react';
import { useCallback, useMemo, useState } from 'react';
import { type Branch, type Pull, pullOf } from './data.ts';
import { type Places, usePlaces } from './places.ts';

const PAGE = 100;
export const iconOf = ({ state, draft }: Pull) => (state === 'merged' ? Merge : state === 'closed' ? GitPullRequestClosed : draft ? GitPullRequestDraft : GitPullRequestArrow);

const Name = ({ of }: { of: string }) => usePerson(of).name;
const COLUMNS: readonly Column<Pull>[] = [
  { id: 'number', name: 'Number', size: 'number', matters: 3, of: (one) => `#${one.number}` },
  { id: 'who', name: 'Who', matters: 1, of: (one) => <Name of={one.author} /> },
  { id: 'from', name: 'From', matters: 1, of: (one) => one.from },
  { id: 'when', name: 'When', size: 'short', matters: 2, of: (one) => <Ago at={one.ended ?? one.opened} /> },
];

/** Everybody who can open it, apart from whoever asks. */
export function usePeople(node: Entry): readonly string[] {
  const { me } = useClient();
  const { data } = useAsk('get_access', { ref: node.ref });
  return useMemo(() => (data?.users ?? []).map((one) => one.user.id).filter((id) => id !== me), [data, me]);
}

export function Pulls({ node, branches, main }: { node: Entry; branches: readonly Branch[]; main: string }) {
  const client = useClient();
  const places = usePlaces(node);
  const { ago } = useWords();
  const people = usePeople(node);
  const [which, setWhich] = useState<'open' | 'over'>('open');
  const [limit, setLimit] = useState(PAGE);
  const { records, more, loading } = useRecords(node.ref, { kind: 'pull', only: [{ field: 'state', is: which === 'open' ? 'equal' : 'not', value: 'open' }], sort: [{ field: 'number', down: true }], limit });
  const pulls = useMemo(() => records.map(pullOf), [records]);
  const draw = useCallback((one: Pull): Thing => ({
    id: one.id, name: one.title, icon: iconOf(one), note: `#${one.number} from ${one.from}, ${ago(one.ended ?? one.opened)}`,
    ...(one.draft && one.state === 'open' && { live: { tone: 'quiet' as const, text: 'Draft' } }), ...(one.state === 'merged' && { live: { tone: 'quiet' as const, text: 'Merged' } }),
  }), [ago]);
  // One that already has a pull request is hardly the one that is meant.
  const free = which === 'open' ? branches.find((one) => one.name !== main && !pulls.some((pull) => pull.from === one.name)) : undefined;
  const add = { label: 'New pull request', icon: Plus, not: () => (node.level === 'read' ? 'Needs Write' : branches.length < 2 ? 'There is only one branch' : undefined), does: () => askPull({ client, node, places, branches, main, people, from: free?.name }) };
  return (
    <>
      <ActRow>
        <OneOf label="Which" value={which} onPick={(to) => { setWhich(to as 'open' | 'over'); setLimit(PAGE); }} options={[{ id: 'open', name: 'Open' }, { id: 'over', name: 'Merged and closed' }]} />
        <Act do={add} />
      </ActRow>
      {loading ? <Loading /> : pulls.length === 0 ? <Nothing title={which === 'open' ? 'Nothing is waiting' : 'Nothing was merged or closed yet'}>A pull request asks others to look at a branch before it goes into {main}.</Nothing>
        : <Browse label="Pull requests" things={pulls} draw={draw} columns={COLUMNS} onOpen={(one) => go(places.toPull(one.id))} {...(more && { onEnd: () => setLimit(limit + PAGE) })} />}
    </>
  );
}

/** Asks what a new pull request is about, and opens it. */
export function askPull(asked: Asked): void {
  show((close) => <AskPull {...asked} onClose={close} />);
}

interface Asked { client: Client; node: Entry; places: Places; branches: readonly Branch[]; main: string; people: readonly string[]; from?: string | undefined }
function AskPull({ client, node, places, branches, main, people, from, onClose: close }: Asked & { onClose: () => void }) {
  const names = branches.map((one) => one.name);
  const others = names.filter((name) => name !== main);
  const [start] = useState(from ?? others[0] ?? '');
  const [picked, setPicked] = useState(start);
  // Follows the branch until somebody writes a title of their own.
  const title = branches.find((one) => one.name === picked)?.commit.title ?? '';
  return (
    <Dialog title="New pull request" onClose={close} stays>
      <Form
        does="Ask for a review" onCancel={close} onChange={(values) => setPicked(String(values.from ?? ''))}
        start={{ from: start, into: main }}
        fields={[
          { id: 'from', name: 'Branch', holds: { one_of: others }, required: true },
          { id: 'title', name: 'Title', holds: 'text', usual: title },
          { id: 'text', name: 'What and why', holds: 'text', long: true },
          { id: 'reviewers', name: 'Who should look', holds: { many: 'user' }, people },
          { id: 'into', name: 'Goes into', holds: { one_of: names }, required: true },
          { id: 'draft', name: 'It is not finished', holds: 'bool' },
        ]}
        onSave={async (values) => {
          const input = Object.fromEntries(Object.entries({ ...values, title: values.title ?? title }).filter(([, value]) => value !== undefined && value !== null && value !== '' && value !== false));
          try {
            const { reply } = await client.do('call', { ref: node.ref, action: 'open_pull', input }, { quiet: true }).done;
            close();
            say('Pull request opened');
            go(places.toPull(String((reply as { id: string }).id)));
            return undefined;
          } catch (e) {
            const field = e instanceof Problem && e.wrong.error === 'bad_input' ? e.wrong.field : '';
            // By its name: the field is called "Branch" here, and "from" everywhere else.
            if (e instanceof Problem && e.wrong.error === 'bad_input' && field === 'from') return { from: `${String(values.from)} ${e.wrong.why}` };
            return { [['from', 'into', 'title', 'text', 'reviewers'].includes(field) ? field : '']: e instanceof Error ? e.message : String(e) };
          }
        }}
      />
    </Dialog>
  );
}
