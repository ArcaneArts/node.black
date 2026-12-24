import type { Case } from '../../cases.ts';
import { LONG, LONG_FOLDER } from '../../data/tree.ts';

export const TREE: Case[] = [
  { id: 'tree', title: 'The organization', to: '/', main: true },
  { id: 'tree-folder', title: 'Inside a folder, with something chosen', to: '/projects/api?pick=harbor at dusk.png', main: true },
  { id: 'tree-menu', title: 'The menu, from right-click or touch and hold', to: '/projects/api?pick=contracts&case=menu', main: true },
  { id: 'tree-pictures', title: 'A folder of pictures', to: '/photos/summer 2026' },
  { id: 'tree-repository', title: 'Inside a repository', to: '/projects/api/code' },
  { id: 'tree-empty', title: 'Empty', to: '/projects/api/interviews' },
  { id: 'tree-loading', title: 'Loading', to: '/projects/api?case=loading' },
  { id: 'tree-offline', title: 'Offline', to: '/?case=offline' },
  { id: 'tree-no-access', title: 'No access', to: '/legal' },
  { id: 'tree-offline-missing', title: 'Offline, in a folder that is not on this device', to: '/photos/archive?case=offline' },
  { id: 'tree-long-name', title: 'Names with 200 characters', to: `/projects/boathouse?pick=${LONG}` },
  { id: 'tree-long-path', title: 'Inside a folder with 200 characters', to: `/projects/boathouse/${LONG_FOLDER}` },
  { id: 'tree-many', title: '50,000 files', to: '/photos/archive?as=rows' },
  { id: 'tree-many-grid', title: '50,000 files, as pictures', to: '/photos/archive' },
  { id: 'tree-drop', title: 'Dropping files on a folder', to: '/projects?case=drop' },
];
