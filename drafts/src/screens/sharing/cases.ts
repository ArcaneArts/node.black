import type { Case } from '../../cases.ts';
import { LONG_FOLDER } from '../../data/tree.ts';

const attic = `/projects/boathouse/${LONG_FOLDER}`;

export const SHARING: Case[] = [
  { id: 'share-folder', title: 'A folder where you are Admin', to: '/projects/api?share', main: true },
  { id: 'share-add', title: 'Finding someone to add', to: '/projects/api?share&find=mi' },
  { id: 'share-person', title: 'Adding a person', to: '/projects/api?share&who=mika', main: true },
  { id: 'share-avatar', title: 'Adding an avatar', to: '/projects/boathouse?share&who=claude', main: true },
  { id: 'share-change', title: 'Changing what someone has', to: '/projects/api?share&who=claude', main: true },
  { id: 'share-changed', title: 'Right after adding, changing and removing someone', to: '/projects/api?share&case=changed' },
  { id: 'share-above', title: 'Someone whose access comes from above', to: '/projects/boathouse?share&who=lee' },
  { id: 'share-own-list', title: 'A folder limited to its own list', to: '/projects/api?share=/projects/api/contracts', main: true },
  { id: 'share-avatar-gap', title: 'An avatar that lets someone in who is kept out', to: '/projects/api?share=/projects/api/contracts&who=claude' },
  { id: 'share-file', title: 'A file', to: '/projects/api?share=/projects/api/launch brief.md&who=mika' },
  { id: 'share-calendar', title: 'A calendar, where Lee has Write from the folder', to: '/projects/api?share=/projects/api/launch&who=lee' },
  { id: 'share-inbox', title: 'An inbox, as Dana', to: '/support?share&as=dana&who=lee' },
  { id: 'share-write', title: 'Someone with Write', to: '/support?share' },
  { id: 'share-read', title: 'Someone with Read', to: '/projects/boathouse?share&as=lee' },
  { id: 'share-alone', title: 'Nobody else has access', to: '/users/sam?share' },
  { id: 'share-asked', title: 'Two people asked for access', to: '/projects/boathouse?share&case=asked' },
  { id: 'share-loading', title: 'Loading', to: '/projects/api?share&case=loading' },
  { id: 'share-offline', title: 'Offline', to: '/projects/api?share&case=offline' },
  { id: 'share-no-access', title: 'No access', to: '/legal?share' },
  { id: 'share-long-name', title: 'A name with 200 characters', to: `${attic}?share&case=long` },
  { id: 'share-long-above', title: 'Something inside that folder', to: `${attic}?case=long&share=${attic}/letters.pdf` },
  { id: 'share-many', title: '344 people', to: '/projects/api?share&case=many' },
  { id: 'share-many-find', title: 'Searching 344 people', to: '/projects/api?share&case=many&find=ros' },
];
