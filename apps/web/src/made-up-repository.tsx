// Stands in for the repository's own screen until its driver brings one. It
// shows how a screen gets the part of a node that somebody came for.

import { go, type KindScreen, NodeScreen, useAddress, useKinds, useRoute } from '@node-black/app';
import { refWith, useAsk, useInside, useNode } from '@node-black/client';
import { Browse, Code, Loading, Look, Text } from '@node-black/ui';

export default function MadeUpRepository({ node, at }: KindScreen) {
  const address = useAddress();
  const { leadOf } = useKinds();
  const { query } = useRoute();
  const ref = refWith(node.ref, at.kind === 'path' ? at : { kind: 'node' });
  const { data: here } = useNode(ref);
  const isFile = here?.kind === 'file';
  const { items, loading } = useInside(here && !isFile ? ref : null);
  const { data: file } = useAsk('read', isFile ? { ref } : null);
  return (
    <NodeScreen node={node} at={at}>
      {at.kind === 'record' ? <Text>The {at.type} <Code>{at.id}</Code></Text>
        : isFile && file ? <><Look of={{ as: 'code', text: file.text ?? '' }} />{query.has('line') && <Text quiet>Line {query.get('line')}</Text>}</>
        : loading || !here ? <Loading />
        : <Browse label="Files" things={items} draw={(one) => ({ ...leadOf(one), id: one.ref, name: one.name })} onOpen={(one) => go(address(one), one.ref)} />}
    </NodeScreen>
  );
}
