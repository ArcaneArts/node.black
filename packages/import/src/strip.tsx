// The line at the top of a file that came from another service.

import { go, useAddress } from '@node-black/app';
import { type Entry, useAsk, useInside } from '@node-black/client';
import { Strip } from '@node-black/ui';
import { serviceIn, serviceOf } from './known.ts';

/** Longer files say what they are in their menu only. */
const MOST = 1 << 20;

export default function ExportStrip({ node }: { node: Entry }) {
  const address = useAddress();
  const packed = /\.zip$/i.test(node.name);
  const { items } = useInside(packed ? `${node.ref}/inside` : null);
  const { data } = useAsk('read', packed || (node.bytes ?? Infinity) > MOST ? null : { ref: node.ref });
  const service = packed ? serviceIn(items.map((one) => one.name)) : serviceOf(data?.text ?? '');
  if (!service) return null;
  return <Strip tone="quiet" title={`This is from ${service}.`} act={{ label: 'Bring it in', does: () => go(address(node, { query: 'bring' })) }}>What is in it can become part of this place.</Strip>;
}
