import { driver } from '@node-black/app';
import { File, Folder } from 'lucide-react';
import { ICONS } from './src/icons.ts';
import { smallOf, whatIs } from './src/what.ts';

export default driver({
  id: 'files',
  kinds: {
    folder: { icon: Folder },
    file: {
      icon: File,
      iconOf: ({ name }) => ICONS[whatIs(name)],
      lead: ({ name }, address) => {
        const picture = smallOf(name, address);
        return picture ? { picture } : undefined;
      },
      cover: ({ name }, address) => smallOf(name, address),
      look: () => import('./src/look.tsx'),
      screen: () => import('./src/file.tsx'),
    },
  },
});
