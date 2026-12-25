// What one change did to a file, line by line.

import { type Entry, refInto, useAsk, useClient } from '@node-black/client';
import { Compare } from '@node-black/editor';
import { Canvas, Loading, Look, Text } from '@node-black/ui';
import { useEffect, useRef } from 'react';
import './code.css';
import type { FileChange } from './data.ts';
import { isPicture } from './what.ts';

/** `before` and `after` are commits. */
export function Difference({ node, change, before, after }: { node: Entry; change: FileChange; before: string | null; after: string }) {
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
  return <Lines name={change.path} before={old.data?.text ?? ''} after={next.data?.text ?? ''} />;
}

function Lines({ name, before, after }: { name: string; before: string; after: string }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!box.current) return;
    const made = new Compare({ parent: box.current, name, before, after, columns: 1 });
    return () => made.destroy();
  }, [name, before, after]);
  return <Canvas reason="A comparison of two texts" label={`What changed in ${name}`}><div className="rp-difference" ref={box} /></Canvas>;
}
