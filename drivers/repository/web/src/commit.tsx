// One commit: what somebody said about it, and every file it changed.

import { NodeScreen, toRef, useLinks } from '@node-black/app';
import type { Entry } from '@node-black/client';
import { type Acts, Ago, Code, count, Go, Heading, List, Loading, Nothing, type Row, Section, Text } from '@node-black/ui';
import { FileMinus, FilePen, FilePlus, FileSymlink, FolderOpen, Link2 } from 'lucide-react';
import { type Commit, endOf, type FileChange, short, useLook, whoIs } from './data.ts';
import { Difference } from './difference.tsx';
import { usePlaces } from './places.ts';

const MOST = 500;
const ICONS = { added: FilePlus, removed: FileMinus, changed: FilePen, renamed: FileSymlink, replaced: FilePen } as const;
const SAID = { added: 'New', removed: 'Removed', changed: '', renamed: 'Moved', replaced: 'Became something else' } as const;

interface Changed extends Row { change: FileChange }

export function CommitPage({ node, id }: { node: Entry; id: string }) {
  const places = usePlaces(node);
  const links = useLinks();
  const { data: commit, error } = useLook<Commit>(node.ref, 'commit', { at: id });
  const { data: changes } = useLook<{ files: FileChange[]; total: number }>(node.ref, 'changes', { to: id, limit: MOST });
  const [parent] = commit?.parents ?? [];
  const acts: Acts<Entry> = [
    { id: 'commit.files', label: 'Files at this commit', icon: FolderOpen, does: () => places.open({ name: commit?.id ?? id, path: '' }) },
    { id: 'commit.link', label: 'Copy link to this commit', icon: Link2, does: () => links.copy(`${toRef(node.ref)}?commit=${id}`) },
  ];
  return (
    <NodeScreen node={node} room="reading" title={commit?.title || `Commit ${short(id)}`} back={{ to: places.home('history'), name: 'History' }} acts={acts}>
      {error ? <Nothing title={`There is no commit ${short(id)} here`}>It may have been on a branch that was removed.</Nothing> : !commit ? <Loading as="page" /> : (
        <>
          <Heading lead={{ face: whoIs(commit.author) }} name={commit.title || 'No message'}>{commit.author.name}, <Ago at={commit.author.time} /></Heading>
          {commit.body.trim() && commit.body.trim().split(/\n{2,}/).map((part, i) => <Text key={i}>{part}</Text>)}
          <Text quiet small>
            Commit <Code>{short(commit.id)}</Code>{commit.parents.length > 0 && ' after '}
            {commit.parents.map((one, i) => <Go key={one} to={places.toCommit(one)}>{`${i > 0 ? ' and ' : ''}${short(one)}`}</Go>)}
            {commit.committer.name !== commit.author.name && `. ${commit.committer.name} put it in.`}
          </Text>
          {!changes ? <Loading /> : changes.total === 0 ? <Text quiet>It changed no files.</Text> : (
            <Section title={`${count(changes.total, 'file')} changed`} act={<Go quiet to={places.to({ name: commit.id, path: '' })}>All files at this commit</Go>}>
              <List
                label="Changed files" few={50}
                rows={changes.files.map((one): Changed => ({
                  id: one.path, change: one, name: endOf(one.path), icon: ICONS[one.what],
                  aside: SAID[one.what] || undefined,
                  note: one.was && one.was !== one.path ? `${one.was} is now ${one.path}` : one.path,
                  end: one.lines ? `+${one.lines[0]} −${one.lines[1]}` : undefined,
                }))}
                unfold={({ change }) => <Difference node={node} change={change} before={parent ?? null} after={commit.id} />}
              />
              {changes.files.length < changes.total && <Text quiet>{`${changes.total - changes.files.length} more are not shown.`}</Text>}
            </Section>
          )}
        </>
      )}
    </NodeScreen>
  );
}
