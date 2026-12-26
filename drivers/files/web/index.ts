import { driver } from '@node-black/app';
import { File, Folder } from 'lucide-react';
import { ICONS } from './src/icons.ts';
import { isOurs, smallOf, whatIs } from './src/what.ts';

export default driver({
  id: 'files',
  kinds: {
    folder: { icon: Folder, embed: () => import('./src/folder-embed.tsx') },
    file: {
      icon: File,
      iconOf: ({ name }) => ICONS[whatIs(name)],
      lead: (node, address) => {
        const picture = smallOf(node, address);
        return picture ? { picture } : undefined;
      },
      cover: smallOf,
      unsaid: isOurs,
      // The page of a file with settings does this by itself.
      menu: [],
      look: () => import('./src/look.tsx'),
      embed: () => import('./src/embed.tsx'),
      quick: () => import('./src/quick-look.tsx'),
      screen: () => import('./src/file.tsx'),
      opened: { screen: () => import('./src/opened.tsx'), room: ({ name }) => (['picture', 'video', 'web', 'pdf'].includes(whatIs(name)) ? 'full' : 'normal') },
    },
  },
});
