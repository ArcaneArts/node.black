// The text of something inside another text, as it looks when it is done.

import { type Entry, useAsk, useClient } from '@node-black/client';
import { Said } from '@node-black/editor/small';
import { Canvas, Loading, Text } from '@node-black/ui';
import { useMemo } from 'react';
import { useSetup, useVisit } from '../setup.tsx';
import { textHosts } from '../text.tsx';
import { underHeading, withoutTop } from './address.ts';
import { NodeEmbed } from './embed.tsx';

/** So much of a long one is shown. To read on, people open it. */
const MOST = 30_000;

export function EmbedText({ node, from = node.ref, heading }: {
  /** Pictures and links with a plain path start where this is. */
  node: Entry;
  /** Where the Markdown is, if the node itself is none. */
  from?: string;
  /** Only what is under this heading. */
  heading?: string | undefined;
}) {
  const client = useClient();
  const visit = useVisit();
  const { origin } = useSetup();
  // A heading can be anywhere in it.
  const { data, error } = useAsk('read', { ref: from, ...(heading === undefined && { to: MOST }) });
  const hosts = useMemo(() => ({ ...textHosts(client, node, visit, origin), Card: NodeEmbed }), [client, node.above.at(-1)?.ref, visit, origin]);
  const all = data?.text;
  const text = useMemo(() => {
    if (typeof all !== 'string') return all;
    if (heading !== undefined) return underHeading(all, heading)?.text.slice(0, MOST) ?? null;
    return withoutTop(all);
  }, [all, heading]);
  if (error) return <Text quiet>It cannot be shown here.</Text>;
  if (!data) return <Loading as="page" />;
  if (text === null || text === undefined) return <Text quiet>{heading !== undefined && typeof all === 'string' ? `There is no heading “${heading}” in it any more.` : 'It is too long to show here.'}</Text>;
  if (text.trim() === '') return <Text quiet>Nothing is written here yet.</Text>;
  return <Canvas reason="Markdown is drawn by the editor package" label={node.name}><Said text={text} as="file" hosts={hosts} /></Canvas>;
}
