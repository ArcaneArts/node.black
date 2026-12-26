// How a node looks to everybody who sees it: a color, and an emoji or a picture. From
// the menu of any node, or of several at once.

import { type Client, type Entry, type Input, type Kind, nodeOf, useAskAll, useClient } from '@node-black/client';
import { type Action, Appearance, Dialog, type Further, type Lead, sameShade, say, type Shade, show } from '@node-black/ui';
import { Ban, Palette, SlidersHorizontal } from 'lucide-react';
import { useMemo, useRef, useState } from 'react';
import { useKinds } from './setup.tsx';

type Change = Omit<Input<'customize'>, 'ref'>;
type LeadOf = (node: Entry) => Lead;

/** How wide and high a picture is kept. Three times what the largest of them takes. */
const SIDE = 256;
/** What the server takes at most. */
const LARGEST = 256 * 1024;

/** Whether there is a place where this could be kept. An avatar has a picture of its
 * own, and what a driver lists or another server has is not a node of ours. */
export const hasLook = (node: Entry, kind: (id: string) => Kind | undefined): boolean =>
  node.level !== null && node.trashed === null && node.kind !== 'user' && !/[/#]/.test(node.ref.slice(5)) && (node.away === null || kind(node.kind)?.elsewhere === true);

/** Changes several nodes, and gives what takes all of that back. */
function change(client: Client, nodes: readonly Entry[], to: Change): string[] {
  return nodes.map((one) => client.do('customize', { ref: one.ref, ...to }).request);
}
/** In one step. Taken back one by one, each would be in the way of the one before. */
const undo = (client: Client, requests: readonly string[]) => () => { client.do('undo', { changes: [], requests: [...requests] }); };

const about = (nodes: readonly Entry[]): string => (nodes.length === 1 ? (nodes[0]?.name ?? '') : `${nodes.length} things`);
const inColor = (shade: Shade | null): Change => ({ color: shade ?? { hue: 0, saturation: 0 } });

/** The colors in the menu, and the way to everything else. */
export function moreLooks(client: Client, nodes: readonly Entry[], leadOf: LeadOf): Further {
  const [first, ...others] = nodes.map((one) => one.look?.color ?? null);
  const same = others.every((one) => sameShade(one, first));
  const pick = (shade: Shade | null) => {
    const done = change(client, nodes, inColor(shade));
    say(shade ? `${about(nodes)} ${nodes.length === 1 ? 'has' : 'have'} another color` : `${about(nodes)} ${nodes.length === 1 ? 'has' : 'have'} no color`, undo(client, done));
  };
  return {
    shades: { value: same ? first : undefined, onPick: pick },
    acts: [
      { id: 'node.customize.none', label: 'No color', icon: Ban, keys: undefined, command: undefined, not: undefined, on: undefined, does: () => pick(null) },
      { id: 'node.customize.all', label: 'Customize…', icon: SlidersHorizontal, keys: undefined, command: undefined, not: undefined, on: undefined, does: () => customize(client, nodes, leadOf) },
    ],
  };
}

/** The same for several that are chosen together. What cannot be changed is left out. */
export function useCustomizeMany(): Action<readonly Entry[]> {
  const client = useClient();
  const { leadOf, kind } = useKinds();
  return useMemo(() => {
    const fit = (all: readonly Entry[]) => all.filter((one) => hasLook(one, kind) && one.level !== 'read');
    return {
      id: 'nodes.customize', label: 'Customize', icon: Palette, fits: (all) => fit(all).length > 0,
      more: (all) => moreLooks(client, fit(all), leadOf), does: (all) => customize(client, fit(all), leadOf),
    };
  }, [client, leadOf, kind]);
}

/** Opens everything there is to choose. */
export function customize(_: Client, nodes: readonly Entry[], leadOf: LeadOf): void {
  if (nodes.length > 0) show((close) => <Customize nodes={nodes} leadOf={leadOf} onClose={close} />);
}

function Customize({ nodes, leadOf, onClose }: { nodes: readonly Entry[]; leadOf: LeadOf; onClose: () => void }) {
  const client = useClient();
  // As they are by now. Somebody else may change them at the same time.
  const now = useAskAll('get', useMemo(() => nodes.map(({ ref }) => ({ ref })), [nodes]));
  const node = now[0]?.data ?? nodes[0];
  const [problem, setProblem] = useState<string>();
  const done = useRef<string[]>([]);
  const turn = useRef(0);
  if (!node) return null;
  const to = (what: Change) => { done.current.push(...change(client, nodes, what)); };
  const close = () => {
    onClose();
    if (done.current.length > 0) say(`${about(nodes)} ${nodes.length === 1 ? 'looks' : 'look'} different now`, undo(client, done.current));
  };
  const picture = async (file: File) => {
    const mine = ++turn.current;
    setProblem(undefined);
    try {
      const bytes = await small(file);
      const { id } = await client.do('upload', { label: 'picture' }, { bytes, quiet: true }).done;
      // They may have chosen something else meanwhile.
      if (mine === turn.current) to({ picture: id });
    } catch (e) {
      if (mine === turn.current) setProblem(e instanceof Unreadable ? 'This picture cannot be read here. PNG, JPEG and WebP work everywhere.' : `That did not work. ${e instanceof Error ? e.message : ''}`.trim());
    }
  };
  return (
    <Dialog title={nodes.length === 1 ? 'Customize' : `Customize ${about(nodes)}`} onClose={close}>
      <Appearance
        key={nodes.map((one) => nodeOf(one.ref)).join()} name={node.name} lead={leadOf(node)} problem={problem}
        onShade={(shade) => to(inColor(shade))}
        onEmoji={(emoji) => { turn.current += 1; setProblem(undefined); to(emoji ? { emoji } : { emoji: '', picture: '' }); }}
        onPicture={(file) => { void picture(file); }}
      />
    </Dialog>
  );
}

class Unreadable extends Error {}

/** The middle of a picture as a small square. A drawing with a program in it comes out
 * as dots, and so does everything else that is not a plain picture. */
async function small(file: File): Promise<Blob> {
  const address = URL.createObjectURL(file);
  try {
    const image = new Image();
    image.src = address;
    await image.decode().catch(() => { throw new Unreadable(); });
    // A drawing may not say how large it is.
    const [wide, high] = [image.naturalWidth || SIDE, image.naturalHeight || SIDE];
    const from = Math.min(wide, high);
    const side = Math.min(SIDE, Math.max(from, 64));
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = side;
    const pen = canvas.getContext('2d');
    if (!pen) throw new Unreadable();
    pen.imageSmoothingQuality = 'high';
    pen.drawImage(image, (wide - from) / 2, (high - from) / 2, from, from, 0, 0, side, side);
    const as = (type: string) => new Promise<Blob | null>((made) => { canvas.toBlob(made, type, 0.9); });
    // Safari makes a PNG when it is asked for a WebP, and that may be too large.
    for (const type of ['image/webp', 'image/jpeg']) {
      const made = await as(type);
      if (made && made.size <= LARGEST) return made;
    }
    throw new Unreadable();
  } finally {
    URL.revokeObjectURL(address);
  }
}
