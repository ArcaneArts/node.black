import type { Case } from '../../cases.ts';
import { LONG } from '../../data/tree.ts';

const HERO = '/projects/api/harbor at dusk.png';
const BRIEF = '/projects/api/launch brief.md';
const LEASE = '/projects/api/contracts/lease 2026.pdf';

export const FILE: Case[] = [
  { id: 'file-picture', title: 'A picture', to: HERO, main: true },
  { id: 'file-words', title: 'A Markdown file, with Claude writing in it', to: BRIEF, main: true },
  { id: 'file-past', title: 'An older version of the picture', to: `${HERO}?v=1`, main: true },
  { id: 'file-past-words', title: 'An older version of the text, with what changed', to: `${BRIEF}?v=6`, main: true },
  { id: 'file-comment', title: 'A comment on a spot in the picture', to: `${HERO}?comment=boats` },
  { id: 'file-comment-words', title: 'A comment on a few words', to: `${BRIEF}?comment=count` },
  { id: 'file-zoom', title: 'Zoomed in on the boats', to: `${HERO}?case=zoom` },
  { id: 'file-zoom-past', title: 'Zoomed in, on an older version', to: `${HERO}?case=zoom&v=4` },
  { id: 'file-write', title: 'Writing a comment on one word', to: `${BRIEF}?case=write` },
  { id: 'file-point', title: 'Picking the spot for a comment', to: `${HERO}?case=point` },
  { id: 'file-fork', title: 'Two versions, pick one', to: '/projects/boathouse/budget.md', main: true },
  { id: 'file-read', title: 'With only Read, as Lee', to: '/handbook.md?as=lee' },
  { id: 'file-many-versions', title: '342 versions, an older one chosen', to: '/handbook.md?v=211' },
  { id: 'file-fresh', title: 'No comments and one version', to: '/projects/api/README.md' },
  { id: 'file-menu', title: 'The menu', to: `${HERO}?case=menu` },
  { id: 'file-many', title: 'One picture of 50,000', to: '/photos/archive/IMG_24017.jpg' },
  { id: 'file-no-preview', title: 'A kind with no preview', to: LEASE },
  { id: 'file-long-name', title: 'A name with 200 characters', to: `/projects/boathouse/${LONG}` },
  { id: 'file-loading', title: 'Loading a picture', to: '/photos/summer 2026/last swim.jpg?case=loading' },
  { id: 'file-loading-words', title: 'Loading text', to: `${BRIEF}?case=loading` },
  { id: 'file-offline', title: 'Offline, with a copy', to: `${BRIEF}?case=offline` },
  { id: 'file-offline-missing', title: 'Offline, without a copy', to: '/projects/boathouse/roof plan.png?case=offline' },
  { id: 'file-no-access', title: 'No access', to: `${LEASE}?case=no-access` },
];
