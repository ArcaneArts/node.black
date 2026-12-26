// Who somebody is, and what is in their folder for whoever may open it.

import { FolderQuick, type KindQuick } from '@node-black/app';
import { nodeOf, useAsk, useList } from '@node-black/client';
import { Heading, QuickPage, Text, useWords } from '@node-black/ui';

export default function UserQuick({ node }: KindQuick) {
  const { ago } = useWords();
  const { items: users } = useList('avatars', {});
  const user = users.find((one) => one.id === nodeOf(node.ref));
  const here = (useAsk('here', node.level === null ? null : { ref: node.ref }).data ?? []).some((one) => one.user.id === user?.id);
  const about = (
    <Heading lead={{ face: nodeOf(node.ref) }} name={user?.name ?? node.name}>
      <Text quiet>{[user && `@${user.handle}`, user && !user.person && 'Nobody signs in to it', user?.state === 'off' && 'Turned off', here && 'Here right now'].filter(Boolean).join(', ')}</Text>
      {user && <Text quiet small>Here since {ago(user.made)}</Text>}
    </Heading>
  );
  return node.level === null || !node.holds_nodes ? <QuickPage>{about}</QuickPage> : <FolderQuick node={node} above={about} />;
}
