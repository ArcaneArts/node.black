// What one change did to a file, line by line.

import { type Entry, refInto, useAsk, useClient } from '@node-black/client';
import { Compare, type Side } from '@node-black/editor';
import { Canvas, Loading, Look, Text } from '@node-black/ui';
import { useEffect, useRef } from 'react';
import './code.css';
import type { FileChange } from './data.ts';
import { isPicture } from './what.ts';

/** A comment beside a line. */
export interface Beside {
  id: string;
  side: Side;
  line: number;
  who: string;
}
interface Talking {
  talks?: readonly Beside[];
  onTalk?: (id: string) => void;
  /** Offers a comment on every line. */
  onNew?: (side: Side, line: number) => void;
}

/** `before` and `after` are commits. */
export function Difference({ node, change, before, after, ...talking }: { node: Entry; change: FileChange; before: string | null; after: string } & Talking) {
  const client = useClient();
  const at = (commit: string | null, path: string | null) => (commit && path ? refInto(node.ref, `${commit}/${path}`) : null);
  const was = change.what === 'added' ? null : at(before, change.was ?? change.path);
  const now = change.what === 'removed' ? null : at(after, change.path);
  const isText = change.lines !== null;
  const old = useAsk('read', isText && was ? { ref: was } : null);
  const next = useAsk('read', isText && now ? { ref: now } : null);
  if (!isText) {
    const shown = now ?? was;
    if (shown && isPicture(change.path)) return <Look of={{ as: 'picture', picture: client.wire.address({ ref: shown }) }} />;
    return <Text quiet>It is not text, so there are no lines to compare.</Text>;
  }
  if (old.error ?? next.error) return <Text quiet>It cannot be shown here.</Text>;
  if ((was && !old.data) || (now && !next.data)) return <Loading />;
  if (old.data?.text === null || next.data?.text === null) return <Text quiet>It is too long to show here.</Text>;
  return <Lines name={change.path} before={old.data?.text ?? ''} after={next.data?.text ?? ''} {...talking} />;
}

const NONE: readonly Beside[] = [];

function Lines({ name, before, after, talks = NONE, onTalk, onNew }: { name: string; before: string; after: string } & Talking) {
  const box = useRef<HTMLDivElement>(null);
  const made = useRef<Compare | null>(null);
  // It is made once for these two texts, and asks for these when it needs them.
  const latest = useRef({ onTalk, onNew });
  latest.current = { onTalk, onNew };
  const talking = onNew !== undefined;
  useEffect(() => {
    if (!box.current) return;
    const one = new Compare({
      parent: box.current, name, before, after, columns: 1,
      ...(talking && { onComment: (id: string) => latest.current.onTalk?.(id), onNewComment: (side: Side, line: number) => latest.current.onNew?.(side, line) }),
    });
    made.current = one;
    one.comments(talks);
    return () => { made.current = null; one.destroy(); };
  }, [name, before, after, talking]);
  useEffect(() => made.current?.comments(talks), [talks]);
  return <Canvas reason="A comparison of two texts" label={`What changed in ${name}`}><div className="rp-difference" ref={box} /></Canvas>;
}
