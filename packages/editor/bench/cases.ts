import type { Comment, Problem } from '../src/index.ts';
import { book, BRIEF, CHAT, CODE, LATER, long, OLD_CODE, RICH, THINGS, WRAPPED } from './texts.ts';

export type Case = { id: string; name: string } & (
  | { is: 'page'; text: string; locked?: boolean }
  | { is: 'rich'; text: string; locked?: boolean }
  | { is: 'code' | 'plain'; file: string; text: string; was?: string; comments?: Comment[]; problems?: Problem[] }
  | { is: 'small'; said: { who: string; text: string }[] }
  | { is: 'live' }
  | { is: 'changes'; before: string; after: string }
  /** Comments on words, by the words they are about. */
  | { is: 'talks'; kind: 'page' | 'code'; text: string; file: string; about: { id: string; who: string; quote: string }[] }
  | { is: 'compare'; file: string; before: string; after: string; columns: 1 | 2 }
);

const beside = {
  was: OLD_CODE,
  comments: [{ id: 'one', line: 17, who: 'Dana' }],
  problems: [
    { line: 4, column: 7, length: 8, text: 'HALF_DAY is never used.', how: 'maybe' as const },
    { line: 32, column: 23, length: 9, text: 'Property "price" does not exist on "Boat".', how: 'wrong' as const },
  ],
};

export const CASES: Case[] = [
  { id: 'brief', name: 'A page', is: 'page', text: BRIEF },
  { id: 'wrapped', name: 'Written in another program', is: 'page', text: WRAPPED },
  { id: 'things', name: 'Pictures, cards and links', is: 'page', text: THINGS },
  { id: 'embeds', name: 'Things shown in the page', is: 'page', text: `# Week\n\nWhat is open:\n\n![Tasks](node:t4ble)\n\n${'Some words in between.\n\n'.repeat(90)}The end.\n` },
  { id: 'empty', name: 'Nothing yet', is: 'page', text: '' },
  { id: 'rich', name: 'Rich text', is: 'rich', text: RICH },
  { id: 'rich-locked', name: 'Rich text, only to read', is: 'rich', text: RICH, locked: true },
  { id: 'locked', name: 'Only to read', is: 'page', text: BRIEF, locked: true },
  { id: 'book', name: 'A page of 1 MB', is: 'page', text: book(1_000_000) },
  { id: 'code', name: 'Code, with marks beside it', is: 'code', file: 'harbor.ts', text: CODE, ...beside },
  { id: 'long', name: 'Code of 50,000 lines', is: 'code', file: 'long.ts', text: long(50_000) },
  { id: 'small', name: 'A chat, and a comment', is: 'small', said: CHAT },
  { id: 'talks', name: 'Comments on words', is: 'talks', kind: 'page', file: 'brief.md', text: BRIEF, about: [
    { id: 'date', who: 'Sam', quote: '**14 January**' },
    { id: 'page', who: 'Dana', quote: 'This page says what has to be true by then' },
    { id: 'cell', who: 'Lee', quote: '210' },
  ] },
  { id: 'talks-code', name: 'Comments on words in code', is: 'talks', kind: 'code', file: 'harbor.ts', text: CODE, about: [{ id: 'half', who: 'Sam', quote: 'HALF_DAY = 12' }] },
  { id: 'changes', name: 'What changed in a page', is: 'changes', before: BRIEF, after: LATER },
  { id: 'live', name: 'With others (only from tools/live.ts)', is: 'live' },
  { id: 'plain', name: 'Plain text', is: 'plain', file: 'notes.txt', text: 'Ring the harbor office.\n\nAsk about:\n  the key\n  the engine\n' },
  { id: 'sides', name: 'Two versions beside each other', is: 'compare', file: 'harbor.ts', before: OLD_CODE, after: CODE, columns: 2 },
  { id: 'column', name: 'Two versions in one column', is: 'compare', file: 'harbor.ts', before: OLD_CODE, after: CODE, columns: 1 },
];
