import { know, USERS } from '../../data/people.ts';
import { minutesAgo, NOW } from '../../data/time.ts';
import type { Level, Share, User } from '../../data/types.ts';

/** People in the organization who have nothing here yet. */
const MORE: User[] = [
  { id: 'mika', name: 'Mika Holm', is: 'person' },
  { id: 'noor', name: 'Noor Aziz', is: 'person' },
  { id: 'milo', name: 'Milo Brandt', is: 'person' },
  { id: 'skipper', name: 'Skipper', is: 'avatar' },
];

/** Their accounts are switched off, so sharing with them does nothing. */
export const OFF: ReadonlySet<string> = new Set(['milo']);

/** Who can connect AIs to the avatars that are not in the tree. */
export const CONNECTS: Record<string, string[]> = { skipper: ['dana'] };

const FIRST = [
  'Ada', 'Anton', 'Bea', 'Bruno', 'Carla', 'Cem', 'Dora', 'Edda', 'Emil', 'Farah', 'Finn', 'Greta', 'Hugo', 'Ida', 'Ilja', 'Jana', 'Jonas', 'Kaya',
  'Kim', 'Lars', 'Lina', 'Mats', 'Mira', 'Nils', 'Olga', 'Otto', 'Pia', 'Rafa', 'Rosa', 'Said', 'Selma', 'Theo', 'Tilda', 'Uma', 'Vera', 'Yusuf',
];
const LAST = [
  'Abel', 'Bauer', 'Costa', 'Dahl', 'Engel', 'Falk', 'Grant', 'Haas', 'Ibsen', 'Jansen', 'Klein', 'Lund', 'Moreau', 'Novak', 'Olsen', 'Petit',
  'Quinn', 'Rossi', 'Sato', 'Thorn', 'Ueda', 'Vogel', 'Weiss', 'Zeller',
];

/** 340 people, for the list you have to search. */
const CROWD: User[] = Array.from({ length: 340 }, (_, i) => {
  const name = `${FIRST[i % FIRST.length]} ${LAST[(i + Math.floor(i / FIRST.length) * 5) % LAST.length]}`;
  return { id: name.toLowerCase().replace(' ', '-'), name, is: 'person' };
});

know([...MORE, ...CROWD]);

/** Everyone who could be picked. */
export const everyone = (many: boolean): User[] => [...USERS, ...MORE, ...(many ? CROWD : [])];

const DAY = 86_400_000;

/** Who has access, only while looking at that case. */
export const PRETEND: Record<string, Share[]> = {
  many: CROWD.map((one, i): Share => ({
    on: 'api', who: one.id, level: i % 9 === 0 ? 'write' : 'read',
    ...(i === 40 ? { until: NOW + DAY } : {}),
    ...(i === 77 ? { onlyThis: true } : {}),
  })),
  long: [
    { on: 'attic', who: 'noor', level: 'read' },
    { on: 'attic', who: 'claude', level: 'write', until: NOW + 30 * DAY, onlyThis: true },
  ],
};

/** Someone who tried to open it, or pressed "Ask for access". */
export interface Asked {
  who: string;
  level: Level;
  at: number;
  /** Many blocked calls are one line here. */
  tries?: number;
}

export const ASKED: Record<string, Asked[]> = {
  asked: [
    { who: 'claude', level: 'read', at: minutesAgo(50), tries: 10 },
    { who: 'noor', level: 'write', at: minutesAgo(20) },
  ],
};
