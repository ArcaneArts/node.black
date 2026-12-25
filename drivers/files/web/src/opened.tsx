// A file, for somebody who only has a link. What the browser or we can draw from
// its bytes is drawn. The server takes nothing apart for a stranger, so whatever
// needs that can be downloaded.

import { download, OpenedText } from '@node-black/app';
import { type Entry, useAsk, useClient } from '@node-black/client';
import { Loading, Nothing, Picture } from '@node-black/ui';
import { Download } from 'lucide-react';
import { lazy, Suspense, useState } from 'react';
import { Boxed } from './boxed.tsx';
import { EnvPage } from './env-page.tsx';
import { Font } from './font.tsx';
import { framesPdf } from './frames-pdf.ts';
import { ICONS } from './icons.ts';
import { Player } from './player.tsx';
import { isText, type What, whatIs, writtenAs } from './what.ts';

const Pages = lazy(() => import('./pages.tsx'));

export default function OpenedFile({ node }: { node: Entry }) {
  const client = useClient();
  const src = client.wire.address({ ref: node.ref });
  const named = whatIs(node.name);
  // A name that says nothing: the server knows if it is text.
  const probe = useAsk('read', named === 'other' && (node.bytes ?? Infinity) < 400_000 ? { ref: node.ref } : null);
  const what: What = named === 'other' && typeof probe.data?.text === 'string' ? 'plain' : named === 'web' || named === 'env' ? named : (writtenAs(node.name) ?? named);
  const [framed] = useState(framesPdf);
  const nothing = (why: string) => (
    <Nothing icon={ICONS[what]} title={why || 'No preview for this kind of file'} act={{ label: 'Download', icon: Download, does: () => download(client.wire.address({ ref: node.ref }, { download: true }), node.name) }}>
      It opens in whatever this device uses for it.
    </Nothing>
  );
  if (isText(what)) return <OpenedText node={node} what={what} not={nothing} />;
  switch (what) {
    case 'picture':
      return <Picture src={src} name={node.name} pins={[]} chosen={null} onChoose={() => {}} />;
    case 'video': case 'sound':
      return <Player src={src} name={node.name} sound={what === 'sound'} />;
    case 'web':
      return <Boxed src={src} name={node.name} as="web" />;
    case 'pdf':
      return framed ? <Boxed src={src} name={node.name} as="pdf" /> : <Suspense fallback={<Loading />}><Pages src={src} name={node.name} not={nothing} /></Suspense>;
    case 'env':
      return <EnvPage node={node} past={undefined} not={nothing} />;
    case 'font':
      return <Font src={src} name={node.name} not={nothing} />;
    default:
      return probe.loading ? <Loading /> : nothing('');
  }
}
