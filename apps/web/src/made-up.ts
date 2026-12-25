// Icons for the kinds in the made-up organization whose drivers are still being
// built. Take a line out when its driver brings its own.

import { driver } from '@node-black/app';
import { GitBranch } from 'lucide-react';

export const madeUp = driver({
  id: 'made-up',
  kinds: {
    repository: { icon: GitBranch, screen: () => import('./made-up-repository.tsx') },
  },
});
