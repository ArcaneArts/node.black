import { driver } from '@node-black/app';
import { nodeOf } from '@node-black/client';
import { show } from '@node-black/ui';
import { UserRound } from 'lucide-react';
import { createElement } from 'react';

export default driver({
  id: 'users',
  pages: { connect: () => import('./src/let-in.tsx'), 'let-in': () => import('./src/beside.tsx') },
  kinds: {
    user: {
      icon: UserRound,
      open: true,
      adds: { label: 'Avatar', in: 'users', does: () => { void import('./src/invite.tsx').then(({ Invite }) => show((close) => createElement(Invite, { onClose: close }))); } },
      lead: (node) => ({ face: nodeOf(node.ref) }),
      look: () => import('./src/look.tsx'),
      quick: () => import('./src/quick-look.tsx'),
      screen: () => import('./src/user.tsx'),
    },
  },
});
