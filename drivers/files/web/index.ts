import { driver } from '@node-black/app';
import { File, Folder } from 'lucide-react';
import { ICONS } from './src/icons.ts';
import { whatIs } from './src/what.ts';

export default driver({
  id: 'files',
  kinds: {
    folder: { icon: Folder },
    file: {
      icon: File,
      iconOf: ({ name }) => ICONS[whatIs(name)],
      lead: (node, address) => (whatIs(node.name) === 'picture' ? { picture: address() } : undefined),
      cover: (node, address) => (whatIs(node.name) === 'picture' ? address() : undefined),
      look: () => import('./src/look.tsx'),
      screen: () => import('./src/file.tsx'),
    },
  },
});
