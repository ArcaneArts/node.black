import { driver } from '@node-black/app';
import { nodeOf } from '@node-black/client';
import { UserRound } from 'lucide-react';

export default driver({
  id: 'users',
  kinds: {
    user: {
      icon: UserRound,
      lead: (node) => ({ face: nodeOf(node.ref) }),
      look: () => import('./src/look.tsx'),
    },
  },
});
