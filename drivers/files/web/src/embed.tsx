// A file in the middle of a text: the picture, the page of a PDF, the film, the
// words. What only another program opens stays a card.

import { EmbedCode, EmbedText, type KindEmbed, NodeCard, readLines, sayLines, useOfNode, variablesIn } from '@node-black/app';
import { type Entry, partOf, refInto, useAsk, useClient, useGoing, useNode } from '@node-black/client';
import { Canvas, Code, Embed, EmbedEmpty, EmbedPicture, Loading, Text } from '@node-black/ui';
import { lazy, Suspense, useState } from 'react';
import { Contents } from './folder-embed.tsx';
import { PeopleIn } from './people.tsx';
import { usePlaying } from './player.tsx';
import { codecOf } from './plays.ts';
import { draws, isPacked, whatIs, writtenAs } from './what.ts';

/** pdf.js is large, and only for this. */
const PdfPage = lazy(() => import('./pdf-page.tsx'));

export default function FileEmbed({ node, path, part }: KindEmbed) {
  return path === undefined ? <File node={node} part={part} /> : <Within holder={node} path={path} part={part} />;
}

/** Something in an archive. */
function Within({ holder, path, part }: { holder: Entry; path: string; part: KindEmbed['part'] }) {
  const { data, error } = useNode(refInto(holder.ref, path));
  if (error) return <EmbedEmpty why="closed" />;
  return data ? <File node={data} holder={holder} part={part} /> : <EmbedEmpty why="waiting" />;
}

function File({ node, holder, part }: { node: Entry; holder?: Entry; part: KindEmbed['part'] }) {
  const client = useClient();
  const inside = partOf(node.ref);
  const of = { ...useOfNode(holder ?? node, holder && inside.kind === 'path' ? inside.path : undefined), name: node.name };
  const src = client.wire.address({ ref: node.ref, rev: node.rev ?? undefined });
  const what = whatIs(node.name);
  if (node.holds_nodes) return <Contents of={of} folder={node.ref} holder={holder} />;
  switch (what) {
    case 'picture':
      return <EmbedPicture src={draws(node.name) ? src : client.wire.address({ ref: `${node.ref}/preview.jpg` })} name={node.name} to={of.to} instead={<Embed {...of} />} />;
    case 'sound': case 'video':
      return <Embed {...of}><Plays src={src} name={node.name} sound={what === 'sound'} /></Embed>;
    case 'pdf':
      return <Suspense fallback={<Embed {...of}><Loading as="page" /></Embed>}><PdfPage of={of} src={src} at={part?.type === 'page' ? Number.parseInt(part.id, 10) : 1} /></Suspense>;
    case 'page':
      return <Embed {...of} note={part?.type === 'heading' ? part.id : undefined}><EmbedText node={holder ?? node} from={node.ref} heading={part?.type === 'heading' ? part.id : undefined} /></Embed>;
    case 'code': case 'plain':
      return <Lines node={node} of={of} part={part} />;
    case 'log':
      return part?.type === 'lines' ? <Lines node={node} of={of} part={part} /> : isPacked(node.name) ? <Embed {...of} /> : <Latest node={node} of={of} />;
    case 'env':
      return <Names node={node} of={of} />;
    case 'people':
      return <Embed {...of}><PeopleIn node={node} not={(why) => <Text quiet>{why}</Text>} /></Embed>;
    case 'archive':
      return <Contents of={of} folder={`${node.ref}/inside`} holder={holder ?? node} />;
    // From other programs. The server gives their text.
    case 'grid': case 'reading': case 'web':
      return <Embed {...of}><EmbedText node={holder ?? node} from={`${node.ref}/text.md`} /></Embed>;
    default:
      return writtenAs(node.name) ? <Lines node={node} of={of} part={part} /> : holder ? <Embed {...of} /> : <NodeCard address={node.ref} words={node.name} />;
  }
}

function Lines({ node, of, part }: { node: Entry; of: ReturnType<typeof useOfNode>; part: KindEmbed['part'] }) {
  const lines = part?.type === 'lines' ? readLines(part.id) : null;
  // Which lines they are is only known from the beginning.
  const { data, error } = useAsk('read', lines ? { ref: node.ref } : { ref: node.ref, to: 40_000 });
  return (
    <Embed {...of} note={sayLines(lines)}>
      {error || data?.text === null ? <Text quiet>It cannot be shown here.</Text> : !data ? <Loading as="page" /> : <EmbedCode name={node.name} text={data.text} lines={lines} />}
    </Embed>
  );
}

/** The names of the variables in it, and no values. Whoever wants one goes there. */
function Names({ node, of }: { node: Entry; of: ReturnType<typeof useOfNode> }) {
  const { data, error } = useAsk('read', { ref: node.ref });
  const names = data?.text ? [...new Set(variablesIn(data.text).map((one) => one.name))] : [];
  return (
    <Embed {...of}>
      {error || data?.text === null ? <Text quiet>It cannot be shown here.</Text> : !data ? <Loading /> : names.length === 0 ? <Text quiet>No variables yet.</Text> : names.map((name) => <Text key={name}><Code>{name}</Code></Text>)}
    </Embed>
  );
}

/** The end of a log, which is what happened last. */
function Latest({ node, of }: { node: Entry; of: ReturnType<typeof useOfNode> }) {
  const from = Math.max(0, (node.bytes ?? 0) - 6000);
  const { data, error } = useAsk('read', { ref: node.ref, from });
  const text = data?.text?.slice(from > 0 ? data.text.indexOf('\n') + 1 : 0).trimEnd().split('\n').slice(-12).join('\n');
  return (
    <Embed {...of} note="its last lines">
      {error || data?.text === null ? <Text quiet>It cannot be shown here.</Text> : text === undefined ? <Loading as="page" /> : <EmbedCode name={node.name} text={text} lines={null} />}
    </Embed>
  );
}

function Plays({ src, name, sound }: { src: string; name: string; sound: boolean }) {
  const { online } = useGoing();
  const [silent, setSilent] = useState(false);
  const playing = usePlaying(src, () => { if (online) setSilent(true); });
  if (silent) return <Text quiet>This browser does not play {codecOf(name, sound, undefined).name}. Its own page says what does.</Text>;
  return (
    <Canvas reason="The browser plays these itself" label={name}>
      {sound ? <audio {...playing} src={src} controls style={{ display: 'block', width: '100%' }} />
        // From a moment in, or Safari shows nothing until somebody presses play.
        : <video {...playing} src={`${src}#t=0.01`} controls playsInline preload="metadata" style={{ display: 'block', width: '100%', maxHeight: 420, borderRadius: 10 }} />}
    </Canvas>
  );
}
