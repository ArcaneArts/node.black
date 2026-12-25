import { type Entry, refInto, useAsk } from '@node-black/client';
import { Look, Prose, useWords } from '@node-black/ui';
import { type Commit, useBranches, useLook } from './data.ts';

/** How the README begins, or else the last commits, for the panel beside a
 * list. */
export default function RepositoryLook({ node }: { node: Entry }) {
  const { main } = useBranches(node.ref);
  const { ago } = useWords();
  const { data, error } = useAsk('read', main ? { ref: refInto(node.ref, `${main}/README.md`) } : null);
  const { data: past } = useLook<{ rows: { commit: Commit }[] }>(node.ref, 'commits', main && error ? { from: [main], limit: 5 } : null);
  if (data?.text) return <Look of={{ as: 'page', page: <Prose text={data.text.slice(0, 2000)} /> }} />;
  if (past && past.rows.length > 0) return <Look of={{ as: 'inside', inside: past.rows.map(({ commit }) => ({ name: commit.title, note: `${commit.author.name}, ${ago(commit.committer.time)}` })) }} />;
  return <Look of={{ as: 'nothing' }} />;
}
