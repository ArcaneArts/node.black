// Files that two branches changed at the same place, and what somebody chose to
// keep. Nothing here needs a browser. The driver makes the conflicts, in
// `src/git/merge.rs`: `ours` is the branch that a pull request goes into, and
// `theirs` is its own.

/** A piece of a text in conflict: what is settled, or what both changed. */
export type Part = { settled: string } | { choice: { base: string; ours: string; theirs: string } };
/** One version of a file. */
export interface Version {
  path: string;
  kind: string;
  id: string;
}
export interface Conflict {
  /** Every path that needs an answer. Mostly one. */
  paths: string[];
  kind: string;
  why: string;
  base: Version | null;
  ours: Version | null;
  theirs: Version | null;
  /** Only for a text that both have. */
  parts: Part[] | null;
}
/** What `conflicts` answers, for some of the files. */
export interface Conflicts {
  conflicts: { files: Conflict[] } | null;
  total: number;
  more: boolean;
  /** The two commits it is about. */
  head: string;
  into: string;
}

/** Named after the branches of the pull request. */
export type Side = 'into' | 'from';
export type Chosen = Side | 'both' | { own: string };
/** What was chosen, by the question. */
export type Picks = ReadonlyMap<string, Chosen>;

/** One place that both changed, with a few lines around it. */
export interface Place {
  key: string;
  into: string;
  from: string;
  before: string;
  after: string;
}

const AROUND = 3;
const linesOf = (text: string): string[] => text.split(/(?<=\n)/);

// A question is known by what it is about, and not by its number. So whatever
// somebody chose stays when others push, unless they changed that very place.
const keyOf = (conflict: Conflict, ...about: unknown[]): string => JSON.stringify([...conflict.paths, about]);
/** The file that a question is about. */
export const pathOfKey = (key: string): string => String((JSON.parse(key) as unknown[])[0]);

export function placesOf(conflict: Conflict): Place[] {
  const { parts } = conflict;
  const had = new Map<string, number>();
  return (parts ?? []).flatMap((part, i): Place[] => {
    if (!('choice' in part)) return [];
    const { base, ours, theirs } = part.choice;
    const same = JSON.stringify([base, ours, theirs]);
    const nth = had.get(same) ?? 0;
    had.set(same, nth + 1);
    const [above, below] = [parts?.[i - 1], parts?.[i + 1]];
    return [{
      key: keyOf(conflict, base, ours, theirs, nth), into: ours, from: theirs,
      before: above && 'settled' in above ? linesOf(above.settled).slice(-AROUND).join('') : '',
      after: below && 'settled' in below ? linesOf(below.settled).slice(0, AROUND).join('') : '',
    }];
  });
}

/** Both gave it another name, so one of the names has to go. */
export const nameKeyOf = (conflict: Conflict): string | null =>
  conflict.parts && conflict.ours && conflict.theirs && conflict.ours.path !== conflict.theirs.path ? keyOf(conflict, 'name') : null;

/** For a file that stays as it is on one side, or goes. */
export const wholeKeyOf = (conflict: Conflict): string | null => (conflict.parts ? null : keyOf(conflict, conflict.ours?.id, conflict.theirs?.id));

/** Everything that has to be chosen for a file. */
export const keysOf = (conflict: Conflict): string[] =>
  [nameKeyOf(conflict), wholeKeyOf(conflict), ...placesOf(conflict).map((one) => one.key)].filter((key) => key !== null);

export const isDone = (conflict: Conflict, picks: Picks, rest: Side | null): boolean => rest !== null || keysOf(conflict).every((key) => picks.has(key));

/** One after the other, also if the first one does not end its last line. */
export const both = (first: string, second: string): string => ended(first, second !== '', second) + second;
const ended = (text: string, more: boolean, like: string): string => (more && text !== '' && !text.endsWith('\n') ? `${text}${like.includes('\r\n') ? '\r\n' : '\n'}` : text);

/** The whole text as it will be, or null while a place is open. */
export function resultOf(conflict: Conflict, picks: Picks, rest: Side | null): string | null {
  const { parts } = conflict;
  if (!parts) return null;
  const places = placesOf(conflict);
  let at = 0;
  let out = '';
  for (const [i, part] of parts.entries()) {
    if ('settled' in part) {
      out += part.settled;
      continue;
    }
    const place = places[at++];
    const pick = (place && picks.get(place.key)) ?? rest;
    if (!place || pick === null) return null;
    out += pick === 'both' ? both(place.into, place.from) : typeof pick === 'string' ? place[pick] : ended(pick.own, i < parts.length - 1, place.into + place.from);
  }
  return out;
}

/** The path a text will have, or null while that is open. */
export function pathIn(conflict: Conflict, picks: Picks, rest: Side | null): string | null {
  const key = nameKeyOf(conflict);
  const pick = key === null ? 'from' : (picks.get(key) ?? rest);
  return (pick === 'into' ? conflict.ours : pick === null ? null : conflict.theirs)?.path ?? null;
}

type Answer = { path: string } & ({ take: Side | 'both' } | { text: string } | { gone: true });

/** What to send for one file. Nothing if nobody chose anything in it, because
 * then it is one of the rest. */
export function answersFor(conflict: Conflict, picks: Picks, rest: Side | null): Answer[] {
  const { paths: [first = ''] } = conflict;
  const keys = keysOf(conflict);
  if (!keys.some((key) => picks.has(key)) || !isDone(conflict, picks, rest)) return [];
  const chosen = new Set(keys.map((key) => picks.get(key) ?? rest));
  const [only] = chosen;
  // The driver does it by itself where one side stays, whatever kind of thing
  // it is.
  if (chosen.size === 1 && typeof only === 'string') return [{ path: first, take: only }];
  const [text, path] = [resultOf(conflict, picks, rest), pathIn(conflict, picks, rest)];
  return text === null || path === null ? [] : conflict.paths.map((one) => (one === path ? { path, text } : { path: one, gone: true }));
}

const KINDS: Readonly<Record<string, string>> = { file: 'a file', program: 'a program', link: 'a link', submodule: 'another repository' };

/** What happened to a file that has no places to choose, in words, and what can
 * become of it. */
export function saysOf({ paths, ours, theirs }: Conflict, into: string, from: string): { why: string; options: { id: Side; name: string }[] } {
  const there = ours ?? theirs;
  if (there && !(ours && theirs)) {
    const [has, not] = ours ? [into, from] : [from, into];
    // Git keeps a file apart like this, if a folder has its name now.
    const folder = paths.find((path) => there.path.startsWith(`${path}~`));
    const old = paths.find((path) => path !== there.path);
    const why = folder ? `On ${not} there is a folder with this name. If the file stays, it is called ${there.path} from now on.`
      : old ? `${not} removed it. On ${has} it is called ${there.path} now.`
      : `${not} removed it, and ${has} changed it.`;
    const keep = { id: ours ? 'into' as const : 'from' as const, name: 'Keep the file' };
    const remove = { id: ours ? 'from' as const : 'into' as const, name: 'Remove it' };
    return { why, options: [keep, remove] };
  }
  const options = [{ id: 'into' as const, name: into }, { id: 'from' as const, name: from }];
  if (ours && theirs && ours.kind !== theirs.kind && !(ours.kind in { file: 1, program: 1 } && theirs.kind in { file: 1, program: 1 })) return { why: `It is ${KINDS[ours.kind] ?? 'something'} on ${into} and ${KINDS[theirs.kind] ?? 'something'} on ${from}.`, options };
  if (ours?.kind === 'link') return { why: 'It is a link, and leads somewhere else on each branch.', options };
  if (ours?.kind === 'submodule') return { why: 'It is another repository, and each branch wants a different version of it.', options };
  return { why: 'Both changed it, and it has no lines to choose from. It is not text, or very large, or in an old encoding. One of the two stays as it is.', options };
}
