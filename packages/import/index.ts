import { driver } from '@node-black/app';
import { show } from '@node-black/ui';
import { PackageOpen } from 'lucide-react';
import { createElement } from 'react';

const page = () => import('./src/page.tsx');

/** Bringing in what another service gave somebody. It is no driver: the server
 * does it with the operations everybody has, and these are its screens. */
export default driver({
  id: 'import',
  kinds: {
    // No kind of node. It is only for the Add menu.
    export: {
      icon: PackageOpen,
      adds: { label: 'From another service', does: (folder) => { void import('./src/choose.tsx').then(({ Choose }) => show((close) => createElement(Choose, { folder, onClose: close }))); } },
    },
  },
  offers: [{
    id: 'bring', label: 'Bring it in', icon: PackageOpen,
    fits: (name) => /\.(zip|json)$/i.test(name),
    strip: () => import('./src/strip.tsx'),
    page,
  }],
});
