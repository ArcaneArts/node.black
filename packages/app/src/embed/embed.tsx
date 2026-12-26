// A node in the middle of a text, alive. Whoever reads the text sees it as they
// may see it: everything is asked for as them, and somebody without access is not
// even told what it is.

import { type Entry, isRef, Problem, refInto, refToRecord, useAsk, useNode } from '@node-black/client';
import { Embed, EmbedEmpty, EmbedPicture, type Lead, type Live, size } from '@node-black/ui';
import { Component, createContext, type ReactNode, useContext, useMemo, useState } from 'react';
import { Meanwhile } from '../later.tsx';
import { load, useAddress, useKinds, useWay } from '../setup.tsx';
import { toRef } from '../route.ts';
import { titleOf } from '../text/names.ts';
import { readEmbed } from './address.ts';

/** What this text is in, from the page down, as refs. */
const Above = createContext<readonly string[]>([]);
/** A note in a note, and no deeper. After that there are cards. */
const DEEPEST = 2;
/** In a cell of a table or the middle of a line there is only room for a card. */
const NARROW = 300;

/** Around the text of something, so that nothing in it shows that again. */
export function Within({ of, children }: {
  /** Its ref. */
  of: string;
  children: ReactNode;
}) {
  const above = useContext(Above);
  return <Above value={useMemo(() => [...above, of], [above, of])}>{children}</Above>;
}

/** Draws nothing of a kind that fails, and leaves the rest of the page alone. */
class Safe extends Component<{ children: ReactNode }, { broken: boolean }> {
  override state = { broken: false };
  static getDerivedStateFromError() {
    return { broken: true };
  }
  override render() {
    return this.state.broken ? <EmbedEmpty why="broken" /> : this.props.children;
  }
}

/** Whatever the reason, it looks the same, also for an address that is no
 * address. */
const CLOSED: ReadonlySet<string> = new Set(['no_access', 'not_found', 'bad_input']);

/** For `TextEditor` and `writing`: what `![words](node:k29x)` looks like in a
 * page. */
export function NodeEmbed({ address }: { address: string; words: string }) {
  return <Shown address={address} small={false} />;
}

/** The same where there is little room, such as in a message or a comment. */
export function NodeCard({ address }: { address: string; words: string }) {
  return <Shown address={address} small />;
}

function Shown({ address, small }: { address: string; small: boolean }) {
  // Whatever is far from the screen asks for nothing.
  const [width, setWidth] = useState<number | null>(null);
  const { ref, path, part } = useMemo(() => readEmbed(address), [address]);
  const above = useContext(Above);
  const { data: node, error } = useNode(width === null || !isRef(address) ? null : ref);
  const { web, shut } = useKinds();
  // What they had seen before does not stay when their access ends.
  const why = !error ? 'waiting' : !(error instanceof Problem) ? 'away' : CLOSED.has(error.wrong.error) ? 'closed' : 'broken';
  if (why === 'closed' || !node) return <EmbedEmpty key={why} why={why} onNear={setWidth} />;
  if (shut(node) || node.trashed) return <EmbedEmpty why="closed" />;
  const embed = web(node.kind)?.embed;
  const itself = path === undefined ? node.ref : refInto(node.ref, path);
  const again = above.includes(itself) || above.length > DEEPEST;
  // Of a person everybody sees the name, and nothing that is theirs.
  const narrow = (width ?? 0) < NARROW;
  if (!embed || node.level === null || small || again || narrow) return <Card node={node} address={address} inline={narrow} />;
  const Own = load(embed);
  return (
    <Safe key={address}>
      <Within of={itself}><Meanwhile value={<EmbedEmpty why="waiting" />}><Own node={node} path={path} part={part} /></Meanwhile></Within>
    </Safe>
  );
}

/** What stands at the top of an embed of a node: spread it into `Embed`. */
export interface OfNode {
  name: string;
  lead: Lead;
  live?: Live | undefined;
  to: string;
}
export function useOfNode(node: Entry, path?: string): OfNode {
  const { leadOf, nowOf } = useKinds();
  const address = useAddress();
  const way = useWay();
  const { data: status } = useAsk('get_status', path === undefined ? { ref: node.ref } : null);
  const live = path === undefined ? nowOf(node, status) : undefined;
  const to = path === undefined ? way(node.ref, node.kind) : address(node, { at: { kind: 'path', path } });
  return { name: path === undefined ? titleOf(node.name) : (path.split('/').at(-1) ?? path), lead: leadOf(node), to, ...(live && { live }) };
}

/** Parts that only an embed knows. Anything else after a `#` is a record. */
const PLACES = new Set(['heading', 'lines', 'page', 'view']);

/** Its name, what it is and what is going on with it. For every kind that says
 * nothing else, and wherever there is little room. */
function Card({ node, address, inline }: { node: Entry; address: string; inline: boolean }) {
  const { coverOf, nameOf } = useKinds();
  const { path, part } = readEmbed(address);
  const of = useOfNode(node, path);
  // Right to the message or the row it is about.
  const to = path === undefined && part && !PLACES.has(part.type) ? toRef(refToRecord(node.ref, part.type, part.id)) : of.to;
  const card = <Embed {...of} to={to} inline={inline} note={path === undefined ? (node.bytes ? size(node.bytes) : nameOf(node)) : undefined} />;
  const cover = path === undefined ? coverOf(node) : undefined;
  return cover ? <EmbedPicture src={cover} name={node.name} to={to} instead={card} /> : card;
}
