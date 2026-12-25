// What the screens say about computers and jobs.

import type { Job, JobState, JobTurn, NodeRecord, Program } from '@node-black/client';
import type { Live } from '@node-black/ui';

const SYSTEMS: Readonly<Record<string, string>> = { linux: 'Linux', macos: 'macOS', windows: 'Windows' };
const PROCESSORS: Readonly<Record<string, string>> = { arm64: 'ARM, 64 bit', x64: 'x86, 64 bit' };
/** What a computer can give, in the order it is shown. */
export const GIVES: readonly { id: string; name: string }[] = [
  { id: 'jobs', name: 'Jobs' },
  { id: 'terminal', name: 'Terminal' },
  { id: 'files', name: 'Files' },
  { id: 'desktop', name: 'Screen' },
];

const textOf = (value: unknown): string => (typeof value === 'string' ? value : '');
const numberOf = (value: unknown): number => (typeof value === 'number' ? value : 0);
const textsOf = (value: unknown): readonly string[] => (Array.isArray(value) ? value.filter((one): one is string => typeof one === 'string') : []);

/** What a computer said about itself, and its tags. Whoever wrote the program on it
 * can say anything, so nothing here is taken for granted. */
export interface About {
  system: string;
  version: string;
  processor: string;
  host: string;
  containers: string;
  contained: boolean;
  cores: number;
  memory: number;
  tags: readonly string[];
  own: readonly string[];
  key: string;
  joined: number;
  joinedBy: string;
  gives: { cores: number; memory: number; commands: boolean; to: Readonly<Record<string, readonly string[]>> } | undefined;
}

export function aboutOf(record: NodeRecord | undefined): About {
  const it = record?.fields ?? {};
  const gives = typeof it.gives === 'object' && it.gives !== null ? (it.gives as Record<string, unknown>) : undefined;
  const to = typeof gives?.to === 'object' && gives.to !== null ? Object.entries(gives.to) : [];
  return {
    system: textOf(it.system),
    version: textOf(it.version),
    processor: textOf(it.processor),
    host: textOf(it.host),
    containers: textOf(it.containers),
    contained: it.contained === true,
    cores: numberOf(it.cores),
    memory: numberOf(it.memory),
    tags: textsOf(it.tags),
    own: textsOf(it.own),
    key: textOf(it.key),
    joined: numberOf(it.joined),
    joinedBy: textOf(it.joined_by),
    gives: gives && { cores: numberOf(gives.cores), memory: numberOf(gives.memory), commands: gives.commands === true, to: Object.fromEntries(to.map(([what, who]) => [what, textsOf(who)])) },
  };
}

/** `Ubuntu 24.04`, or `Linux` if that is all it said. */
export const systemOf = (it: About): string => it.version || SYSTEMS[it.system] || it.system;
export const processorOf = (it: About): string => PROCESSORS[it.processor] ?? it.processor;

/** Memory, the way it is sold. */
export function memory(bytes: number): string {
  const gigabytes = bytes / 2 ** 30;
  return gigabytes >= 1 ? `${Math.round(gigabytes * 10) / 10} GB` : `${Math.round(bytes / 2 ** 20)} MB`;
}
export const cores = (count: number): string => (count === 1 ? '1 core' : `${count} cores`);

/** `Ubuntu 24.04, 16 cores, 64 GB` */
export const inShort = (it: About): string => [systemOf(it), it.cores > 0 && cores(it.cores), it.memory > 0 && memory(it.memory)].filter(Boolean).join(', ');

/** For whom something is: `Everybody with Write`, `Sam and 2 others`. */
export function forWhom(to: readonly string[] | undefined, nameOf: (handle: string) => string): string {
  if (!to || to.length === 0) return 'Off';
  if (to.includes('*')) return 'Everybody with Write';
  const names = to.map(nameOf);
  if (names.length <= 2) return names.join(' and ');
  return `${names[0]} and ${names.length - 1} others`;
}

/** Whether a computer is there. */
export function thereOf(it: Program | undefined, ago: (at: number) => string): Live | undefined {
  if (!it) return undefined;
  if (it.here) return { tone: 'moving', text: 'Connected' };
  if (!it.joined) return { tone: 'quiet', text: 'Nothing joined yet' };
  return { tone: 'attention', text: it.since === null ? 'Not connected' : `Not connected, last seen ${ago(it.since)}` };
}

export const STATES: readonly { id: JobState; name: string }[] = [
  { id: 'running', name: 'Running' },
  { id: 'waiting', name: 'Waiting' },
  { id: 'done', name: 'Done' },
  { id: 'failed', name: 'Failed' },
  { id: 'stopped', name: 'Stopped' },
];
export const isOver = (state: JobState): boolean => state !== 'waiting' && state !== 'running';

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

/** Where a job is, in a few words. */
export function stateOf(job: Job, ago?: (at: number) => string): Live {
  switch (job.state) {
    case 'running': return { tone: 'moving', text: 'Running' };
    case 'done': return { tone: 'quiet', text: 'Done' };
    case 'failed': return { tone: 'trouble', text: 'Failed' };
    case 'stopped': return { tone: 'quiet', text: 'Stopped' };
    case 'waiting': return job.due !== null ? { tone: 'attention', text: `Trying again ${ago ? ago(job.due) : 'soon'}` } : { tone: 'quiet', text: 'Waiting' };
  }
}
/** What there is to say about it beyond that, as a sentence. */
export const whyOf = (job: Job): string | undefined => (job.why ? `${capital(job.why)}.` : undefined);

/** The tries that count. One that a computer did not want is none. */
export const triesOf = (job: Job): readonly JobTurn[] => job.turns.filter((one) => !one.refused);

/** What became of one try. */
export function howOf(turn: JobTurn): string {
  if (turn.refused) return turn.why ? `Did not want it: ${turn.why}` : 'Did not want it';
  if (turn.ended === null) return 'Running';
  if (turn.lost) return capital(turn.why ?? 'it went away in the middle');
  if (turn.code === 0) return 'Worked';
  return capital(turn.why ?? `it ended with ${turn.code ?? 'nothing'}`);
}

/** How long something took: `4 s`, `2 min 10 s`, `3 h 5 min`. */
export function long(from: number, to: number): string {
  const seconds = Math.max(0, Math.round((to - from) / 1000));
  if (seconds < 60) return `${seconds} s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return seconds % 60 ? `${minutes} min ${seconds % 60} s` : `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return minutes % 60 ? `${hours} h ${minutes % 60} min` : `${hours} h`;
}

/** `NAME=value`, one in each line. A line without a name is an error. */
export function pairs(text: string): { values: Record<string, string> } | { wrong: string } {
  const values: Record<string, string> = {};
  for (const line of text.split('\n')) {
    if (line.trim() === '') continue;
    const at = line.indexOf('=');
    const name = line.slice(0, at).trim();
    if (at < 1 || !/^[A-Za-z_]\w*$/.test(name)) return { wrong: 'Write each one as NAME=value, in a line of its own' };
    values[name] = line.slice(at + 1);
  }
  return { values };
}

/** `gpu, office` as a list. */
export const tagsIn = (text: string): string[] => [...new Set(text.toLowerCase().split(/[\s,]+/).filter(Boolean))].sort();
