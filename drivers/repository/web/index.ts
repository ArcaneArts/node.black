// What repositories bring to the screen: files with their history, and the Code
// app with every repository in it.

import { driver } from '@node-black/app';
import { FolderGit2 } from 'lucide-react';

export default driver({
  id: 'repository',
  kinds: {
    repository: {
      icon: FolderGit2,
      screen: () => import('./src/repository.tsx'),
      look: () => import('./src/look.tsx'),
      quick: () => import('./src/quick-look.tsx'),
      adds: { label: 'Repository', name: 'code' },
      menu: ['make_branch', 'make_tag', 'make_release', 'add_rule', 'set_mirror', 'remove_mirror'],
    },
  },
  apps: [{ id: 'code', name: 'Code', icon: FolderGit2, finds: { kind: 'repository' }, screen: () => import('./src/app.tsx'), beside: { which: 'lately' } }],
});
