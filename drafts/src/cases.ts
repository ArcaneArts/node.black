import { FILE } from './screens/file/cases.ts';
import { SHARING } from './screens/sharing/cases.ts';
import { TREE } from './screens/tree/cases.ts';
import { USER } from './screens/user/cases.ts';

/** One address worth looking at. The start page lists them and
 * `pnpm pictures` takes them. */
export interface Case {
  /** Names its pictures. */
  id: string;
  title: string;
  /** A path in the tree, with `?case=` where the state has to be pretended. */
  to: string;
  /** One of the few that show the screen at its best. */
  main?: true;
}

export const SCREENS: { name: string; about: string; cases: Case[] }[] = [
  { name: 'The tree', about: 'Everything in the organization, and a look at whatever you choose.', cases: TREE },
  { name: 'A file', about: 'What it is, how it got that way, and who has it.', cases: FILE },
  { name: 'Sharing', about: 'Who can get in, and how they got in.', cases: SHARING },
  { name: 'A user', about: 'One account, for a person or an AI.', cases: USER },
];
