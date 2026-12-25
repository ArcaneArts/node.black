// What happened to a branch, a folder or a file: its commits, newest first.

import type { Entry } from '@node-black/client';
import { Ago, Browse, Code, type Column, List, Loading, Nothing, type Thing, useWords } from '@node-black/ui';
import { useCallback, useMemo } from 'react';
import { type Commit, type Place, short, usePages, whoIs } from './data.ts';
import { usePlaces } from './places.ts';
import { go } from '@node-black/app';

const PAGE = 100;
/** Of a branch, and of one file or folder in it. */
type Part = { rows: { commit: Commit }[]; next: unknown } | { commits: { commit: Commit }[]; more: boolean };

const COLUMNS: readonly Column<Commit>[] = [
  { id: 'who', name: 'Who', matters: 2, of: (one) => one.author.name },
  { id: 'id', name: 'Commit', size: 'short', matters: 1, of: (one) => <Code>{short(one.id)}</Code> },
  { id: 'when', name: 'When', size: 'short', matters: 3, of: (one) => <Ago at={one.committer.time} /> },
];

export function History({ node, place }: { node: Entry; place: Place }) {
  const { toCommit } = usePlaces(node);
  const { heading, ago } = useWords();
  const whole = place.path === '';
  const first = whole ? { from: [place.name], limit: PAGE } : { at: place.name, path: place.path, limit: PAGE };
  const { parts, loading, error, onEnd } = usePages<Part>(node.ref, whole ? 'commits' : 'history', first, (part, had) =>
    ('rows' in part ? (part.next ? { limit: PAGE, after: part.next } : null) : part.more ? { ...first, skip: had * PAGE } : null));
  const commits = useMemo(() => parts.flatMap((one) => ('rows' in one ? one.rows : one.commits)).map((one) => one.commit), [parts]);
  const draw = useCallback((one: Commit): Thing => ({ id: one.id, name: one.title || 'No message', face: whoIs(one.author), note: `${one.author.name}, ${ago(one.committer.time)}` }), [ago]);
  const group = useCallback((one: Commit) => heading(one.committer.time), [heading]);
  if (error) return <Nothing title="Its history cannot be read">{error.message}</Nothing>;
  if (loading) return <Loading />;
  if (commits.length === 0) return <Nothing title="Nothing happened to it yet" />;
  return <Browse label="Commits" things={commits} draw={draw} columns={COLUMNS} group={group} onOpen={(one) => go(toCommit(one.id), one.id)} onEnd={onEnd} />;
}

/** One commit in one line, such as the last one that changed a folder. */
export function CommitLine({ commit, to }: { commit: Commit; to: string }) {
  return <List label="Last change" rows={[{ id: commit.id, name: commit.title || 'No message', face: whoIs(commit.author), note: <>{commit.author.name}, <Ago at={commit.committer.time} /></>, end: <Code>{short(commit.id)}</Code>, to }]} />;
}
