// Every branch, with how far it is from the main one, and every tag.

import type { Entry } from '@node-black/client';
import { Ago, Browse, type Column, List, Section, Tag, type Thing, useWords } from '@node-black/ui';
import { GitBranch, Tag as TagIcon } from 'lucide-react';
import { useCallback } from 'react';
import { type Branch, type Tag as GitTag, useLook } from './data.ts';
import { usePlaces } from './places.ts';
import { Copied, Releases, Rules } from './releases.tsx';

/** `3 ahead, 1 behind` */
export function apart({ ahead, behind, default: main }: Pick<Branch, 'ahead' | 'behind' | 'default'>): string {
  if (main || ahead === null || behind === null) return '';
  if (ahead === 0) return behind === 0 ? 'The same' : `All merged, ${behind} behind`;
  return `${ahead} ahead${behind > 0 ? `, ${behind} behind` : ''}`;
}

const COLUMNS: readonly Column<Branch>[] = [
  { id: 'apart', name: 'Against the main one', matters: 2, of: (one) => (one.default ? <Tag>Main</Tag> : apart(one)) },
  { id: 'last', name: 'Last commit', size: 'long', matters: 1, of: (one) => one.commit.title },
  { id: 'when', name: 'When', size: 'short', matters: 3, of: (one) => <Ago at={one.commit.committer.time} /> },
];

export function Branches({ node, main, branches: known }: { node: Entry; main: string; branches: readonly Branch[] }) {
  const places = usePlaces(node);
  const { ago } = useWords();
  // How far each is takes longer than knowing that it is there.
  const { data } = useLook<{ branches: Branch[] }>(node.ref, 'branches', { against: main, limit: known.length });
  const { data: tags } = useLook<{ tags: GitTag[] }>(node.ref, 'tags', {});
  const branches = known.map((one) => data?.branches.find((each) => each.name === one.name) ?? one);
  const draw = useCallback((one: Branch): Thing => ({ id: one.name, name: one.name, icon: GitBranch, note: [one.default ? 'Main' : apart(one), ago(one.commit.committer.time)].filter(Boolean).join(', ') }), [ago]);
  return (
    <>
      <Browse label="Branches" things={branches} draw={draw} columns={COLUMNS} onOpen={(one) => places.open({ name: one.name, path: '' })} />
      <Releases node={node} />
      {tags && tags.tags.length > 0 && (
        <Section title="Tags">
          <List label="Tags" rows={tags.tags.map((one) => ({ id: one.name, name: one.name, icon: TagIcon, note: one.message?.split('\n')[0] || one.commit?.title, ...(one.commit && { end: <Ago at={one.commit.committer.time} />, to: places.to({ name: one.commit.id, path: '' }) }) }))} />
        </Section>
      )}
      <Rules node={node} />
      <Copied node={node} />
    </>
  );
}
