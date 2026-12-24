import { BRIEF, THINGS, WRAPPED } from './texts.ts';

export interface Case {
  id: string;
  name: string;
  text: string;
  locked?: boolean;
}

export const CASES: Case[] = [
  { id: 'brief', name: 'A page', text: BRIEF },
  { id: 'wrapped', name: 'Written in another program', text: WRAPPED },
  { id: 'things', name: 'Pictures, cards and links', text: THINGS },
  { id: 'empty', name: 'Nothing yet', text: '' },
  { id: 'locked', name: 'Only to read', text: BRIEF, locked: true },
];
