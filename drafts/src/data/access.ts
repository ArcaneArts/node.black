import type { Happened, Share } from './types.ts';
import { daysAgo, hoursAgo, minutesAgo, NOW } from './time.ts';

export const SHARES: Share[] = [
  { on: 'root', who: 'dana', level: 'admin' },
  { on: 'root', who: 'sam', level: 'write' },
  { on: 'root', who: 'lee', level: 'read' },
  { on: 'projects', who: 'sam', level: 'admin' },
  { on: 'api', who: 'lee', level: 'write' },
  { on: 'api', who: 'claude', level: 'write', until: NOW + 7 * 86_400_000 },
  { on: 'contracts', who: 'claude', level: 'read', onlyThis: true },
  { on: 'support', who: 'lee', level: 'write' },
  { on: 'photos', who: 'lee', level: 'write' },
  // Whoever is Admin on an avatar can connect AIs to it.
  { on: 'u-claude', who: 'dana', level: 'admin' },
  { on: 'u-claude', who: 'lee', level: 'admin' },
];

/** Limited to their own list. Only Admins get in from above. */
export const LIMITED: string[] = ['contracts', 'legal'];

export const ACTIVITY: Happened[] = [
  { on: 'brief', who: 'claude', did: 'is editing this now', at: minutesAgo(0) },
  { on: 'brief', who: 'sam', did: 'commented on "Who it is for"', at: minutesAgo(48) },
  { on: 'brief', who: 'dana', did: 'changed the title', at: hoursAgo(20) },
  { on: 'api', who: 'claude', did: 'changed launch brief.md', at: minutesAgo(3) },
  { on: 'api', who: 'dana', did: 'moved Launch call to 15:00', at: minutesAgo(26) },
  { on: 'api', who: 'lee', did: 'pushed 2 commits to code', at: hoursAgo(2) },
  { on: 'code', who: 'lee', did: 'pushed 2 commits to retry-uploads', at: hoursAgo(2) },
  { on: 'code', who: 'claude', did: 'opened "Retry failed uploads"', at: hoursAgo(3) },
  { on: 'code', who: 'dana', did: 'merged "Smaller images"', at: daysAgo(1) },
  { on: 'hero', who: 'dana', did: 'replaced the picture', at: hoursAgo(5) },
  { on: 'hero', who: 'lee', did: 'opened it', at: hoursAgo(6) },
  { on: 'launch', who: 'dana', did: 'moved Launch call to 15:00', at: minutesAgo(26) },
  { on: 'support', who: 'lee', did: 'replied to "Cannot sign in"', at: minutesAgo(12) },
  { on: 'projects', who: 'claude', did: 'changed launch brief.md', at: minutesAgo(3) },
  { on: 'projects', who: 'sam', did: 'added survey.pdf to boathouse', at: hoursAgo(1) },
  { on: 'projects', who: 'dana', did: 'moved Launch call to 15:00', at: minutesAgo(26) },
  { on: 'root', who: 'claude', did: 'changed launch brief.md', at: minutesAgo(3) },
  { on: 'root', who: 'lee', did: 'replied to "Cannot sign in"', at: minutesAgo(12) },
  { on: 'root', who: 'dana', did: 'moved Launch call to 15:00', at: minutesAgo(26) },
  { on: 'summer', who: 'lee', did: 'added 5 pictures', at: daysAgo(140) },
  { on: 'archive', who: 'sam', did: 'moved 50,000 pictures here', at: daysAgo(300) },
];
