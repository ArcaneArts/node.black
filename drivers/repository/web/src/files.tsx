// The files in a folder of a repository, each with what last changed it, and
// what the README says below them.

import { quickNode, useKinds } from '@node-black/app';
import { type Entry, refInto, useAsk, useInside } from '@node-black/client';
import { ActRow, Browse, type Column, Go, Loading, Nothing, PickOne, Section, size, type Thing, useWords } from '@node-black/ui';
import { File, FileSymlink, Folder, FolderGit2, GitBranch } from 'lucide-react';
import { useCallback, useEffect, useMemo } from 'react';
import { CommitLine } from './history.tsx';
import { type Branch, type Commit, endOf, type Place, pathOf, short, useLook } from './data.ts';
import { Page } from './page.tsx';
import { usePlaces } from './places.ts';
import { Unfinished } from './unfinished.tsx';

interface Last { files: Record<string, string>; commits: Record<string, Commit> }
interface Row { entry: Entry; last: Commit | undefined }

/** `README.md`, however somebody wrote it. */
const isReadme = (name: string) => /^readme(\.(md|markdown|txt))?$/i.test(name);
const ICONS = { folder: Folder, file: File, link: FileSymlink, submodule: FolderGit2 } as const;

/** Which version of the files is on screen, and a way to another. */
export function Versions({ place, branches, onPick }: { place: Place; branches: readonly Branch[]; onPick: (name: string) => void }) {
  const options = [
    ...(place.fixed ? [{ id: place.name, name: `Commit ${short(place.name)}`, icon: GitBranch }] : []),
    ...branches.map((one) => ({ id: one.name, name: one.name, icon: GitBranch, ...(one.default && { note: 'The main one' }) })),
  ];
  return <PickOne label="Branch" none="No such branch" options={options} value={place.name} onPick={(name) => name && onPick(name)} />;
}

export function Files({ node, place, branches, main }: { node: Entry; place: Place; branches: readonly Branch[]; main: string }) {
  const places = usePlaces(node);
  const { ago } = useWords();
  const { leadOf } = useKinds();
  const ref = refInto(node.ref, pathOf(place));
  const { items, more, bringMore, loading, error } = useInside(ref);
  // Folders come first, so all of it has to be here.
  useEffect(() => { if (more && !loading) bringMore(); }, [more, loading, bringMore, items.length]);
  const { data: last } = useLook<Last>(node.ref, 'last_changes', { at: place.name, path: place.path });
  const { data: newest } = useLook<{ commits: { commit: Commit }[] }>(node.ref, 'history', { at: place.name, path: place.path, limit: 1 });
  const rows = useMemo(() => items
    .map((entry): Row => ({ entry, last: last?.commits[last.files[entry.name] ?? ''] }))
    .toSorted((a, b) => Number(b.entry.kind === 'folder') - Number(a.entry.kind === 'folder')), [items, last]);
  const readme = items.find((one) => one.kind === 'file' && isReadme(one.name));

  const draw = useCallback(({ entry, last }: Row): Thing => ({
    ...(entry.kind === 'file' ? leadOf(entry) : { icon: ICONS[entry.kind as keyof typeof ICONS] ?? File }),
    id: entry.ref, name: entry.name, holds: entry.kind === 'folder',
    note: last ? `${last.title}, ${ago(last.committer.time)}` : undefined,
  }), [leadOf, ago]);
  const columns = useMemo((): Column<Row>[] => [
    { id: 'last', name: 'Last change', size: 'long', matters: 2, of: ({ last }) => last?.title ?? '' },
    { id: 'when', name: 'When', size: 'short', matters: 3, of: ({ last }) => (last ? ago(last.committer.time) : '') },
    { id: 'size', name: 'Size', size: 'number', matters: 1, of: ({ entry }) => (entry.bytes === null ? '' : size(entry.bytes)) },
  ], [ago]);

  if (error) return <Nothing title={`There is no ${place.path || place.name} here`}>It may be on another branch, or it was moved.</Nothing>;
  const [first] = newest?.commits ?? [];
  return (
    <>
      <ActRow><Versions place={place} branches={branches} onPick={(name) => places.open({ name, path: place.path })} /></ActRow>
      {first && <CommitLine commit={first.commit} to={places.toCommit(first.commit.id)} />}
      {loading ? <Loading /> : <Browse label={endOf(place.path) || node.name} quick={({ entry }) => quickNode(entry)} things={rows} draw={draw} columns={columns} onOpen={({ entry }) => places.open({ name: place.name, path: place.path ? `${place.path}/${entry.name}` : entry.name })} />}
      {place.path === '' && <Unfinished node={node} />}
      {readme && <Readme key={readme.ref} node={node} place={{ ...place, path: place.path ? `${place.path}/${readme.name}` : readme.name }} file={readme} />}
      {place.name !== main && !place.fixed && <Go quiet to={places.to({ name: main, path: place.path })}>The same on {main}</Go>}
    </>
  );
}

function Readme({ node, place, file }: { node: Entry; place: Place; file: Entry }) {
  const { data } = useAsk('read', { ref: file.ref });
  if (typeof data?.text !== 'string' || data.text.trim() === '') return null;
  return <Section title={file.name}><Page node={node} place={place} text={data.text} /></Section>;
}
