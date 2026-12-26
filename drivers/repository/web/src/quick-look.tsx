// What a repository is about: the pull requests that wait, the last commits, and the
// readme.

import type { KindQuick } from '@node-black/app';
import { type Entry, refInto, useAsk, useInside, useRecords } from '@node-black/client';
import { List, Loading, Nothing, QuickPage, Section, useWords } from '@node-black/ui';
import { type Commit, pullOf, useBranches, useLook, whoIs } from './data.ts';
import { Page } from './page.tsx';
import { usePlaces } from './places.ts';
import { iconOf } from './pulls.tsx';

const [COMMITS, PULLS] = [6, 10];

export default function RepositoryQuick({ node }: KindQuick) {
  const { branches, main, error } = useBranches(node.ref);
  const { ago } = useWords();
  const places = usePlaces(node);
  const { records } = useRecords(node.ref, { kind: 'pull', only: [{ field: 'state', is: 'equal', value: 'open' }], sort: [{ field: 'number', down: true }], limit: PULLS });
  const { data: past, loading } = useLook<{ rows: { commit: Commit }[] }>(node.ref, 'commits', main ? { from: [main], limit: COMMITS } : null);
  const pulls = records.map(pullOf);
  const commits = past?.rows.map((one) => one.commit) ?? [];
  if (error) return <QuickPage><Nothing title="It cannot be shown right now">{error.message}</Nothing></QuickPage>;
  if (!branches || loading) return <QuickPage><Loading /></QuickPage>;
  if (!main) return <QuickPage><Nothing title="Nothing was pushed yet">Its page says how to push something.</Nothing></QuickPage>;
  return (
    <QuickPage room="reading">
      {pulls.length > 0 && <Section title="Open pull requests" quiet><List label="Open pull requests" rows={pulls.map((one) => ({ id: one.id, name: one.title, icon: iconOf(one), note: `#${one.number} from ${one.from}, ${ago(one.opened)}${one.draft ? ', a draft' : ''}`, to: places.toPull(one.id) }))} /></Section>}
      <Section title={`Last commits on ${main}`} quiet><List label="Last commits" rows={commits.map((one) => ({ id: one.id, name: one.title || 'No message', face: whoIs(one.author), note: `${one.author.name}, ${ago(one.committer.time)}`, to: places.toCommit(one.id) }))} /></Section>
      <Readme node={node} main={main} />
    </QuickPage>
  );
}

function Readme({ node, main }: { node: Entry; main: string }) {
  const { items } = useInside(refInto(node.ref, main));
  const file = items.find((one) => one.kind === 'file' && /^readme(\.(md|markdown|txt))?$/i.test(one.name));
  const { data } = useAsk('read', file ? { ref: file.ref } : null);
  if (!file || typeof data?.text !== 'string' || data.text.trim() === '') return null;
  return <Section title={file.name} quiet><Page key={file.ref} node={node} place={{ name: main, path: file.name, fixed: false }} text={data.text} /></Section>;
}
