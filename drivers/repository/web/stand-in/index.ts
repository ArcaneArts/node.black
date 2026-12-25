// Plays the repository driver in memory, for building the screens, their
// pictures and their checks. The real one is `drivers/repository/src`. This has
// a made-up history of a few commits, and does only what the screens show. Its
// manifest is written by the real one.

import type { Manifest } from '@node-black/client';
import type { PlayedDriver, World } from '@node-black/client/stand-in';
import type { Branch, Commit, FileChange, Tag } from '../src/model.ts';
import manifest from './manifest.json' with { type: 'json' };
import { BRANCHES, type Made, MADE, TAGS } from './seeds.ts';

type Files = ReadonlyMap<string, string>;
interface Known { commit: Commit; files: Files; changes: FileChange[] }

/** Forty letters that are always the same for the same commit. */
export function idOf(name: string): string {
  let out = '';
  for (let round = 0; out.length < 40; round++) {
    let hash = 2_166_136_261 ^ round;
    for (const letter of name) hash = Math.imul(hash ^ (letter.codePointAt(0) ?? 0), 16_777_619);
    hash = Math.imul(hash ^ (hash >>> 13), 1_540_483_477);
    out += ((hash ^ (hash >>> 15)) >>> 0).toString(16).padStart(8, '0');
  }
  return out;
}

const linesIn = (text: string) => (text === '' ? [] : text.replace(/\n$/, '').split('\n'));
/** How many lines are new and how many are gone, roughly: the same lines in
 * another order count as no change. */
function apart(before: string, after: string): [number, number] {
  const left = new Map<string, number>();
  for (const line of linesIn(before)) left.set(line, (left.get(line) ?? 0) + 1);
  let added = 0;
  for (const line of linesIn(after)) {
    const had = left.get(line) ?? 0;
    if (had > 0) left.set(line, had - 1);
    else added += 1;
  }
  return [added, [...left.values()].reduce((sum, one) => sum + one, 0)];
}

/** Every commit with the files it left behind. */
function build(made: readonly Made[], now: number): Map<string, Known> {
  const out = new Map<string, Known>();
  for (const one of made) {
    const parents = (one.after ?? []).map(idOf);
    const old = (parents[0] && out.get(parents[0])?.files) || new Map<string, string>();
    const files = new Map(old);
    const changes: FileChange[] = [];
    for (const [path, text] of Object.entries(one.files)) {
      const before = old.get(path);
      if (text === null) files.delete(path);
      else files.set(path, text);
      changes.push({ what: text === null ? 'removed' : before === undefined ? 'added' : 'changed', path, was: null, lines: apart(before ?? '', text ?? '') });
    }
    const person = { name: one.who, email: `${one.who.toLowerCase()}@example.org`, time: now - one.ago, offset: 0 };
    const id = idOf(one.id);
    out.set(id, { commit: { id, parents, author: person, committer: person, title: one.title, body: one.body ?? '' }, files, changes });
  }
  return out;
}

export function play(now: number): { driver: PlayedDriver; lists: Record<string, string> } {
  const known = build(MADE, now);
  const at = (name: string): Known | undefined => known.get(BRANCHES[name] ? idOf(BRANCHES[name]) : name) ?? [...known].find(([id]) => name.length >= 7 && id.startsWith(name))?.[1];
  /** Newest first, each once. */
  const past = (from: string): Known[] => {
    const out = new Map<string, Known>();
    const look = [at(from)];
    for (let one = look.pop(); one; one = look.pop()) {
      if (out.has(one.commit.id)) continue;
      out.set(one.commit.id, one);
      look.push(...one.commit.parents.map((id) => known.get(id)));
    }
    return [...out.values()].sort((a, b) => b.commit.committer.time - a.commit.committer.time);
  };
  const touches = (path: string) => ({ changes }: Known) => path === '' || changes.some((one) => one.path === path || one.path.startsWith(`${path}/`));
  const cut = <T>(all: readonly T[], input: Record<string, unknown>) => {
    const [skip, limit] = [Number(input.skip ?? 0), Number(input.limit ?? 50)];
    return { some: all.slice(skip, skip + limit), more: all.length > skip + limit };
  };
  const branch = (name: string, against: string): Branch => {
    const [mine, main] = [past(name), past(against || 'main')].map((all) => new Set(all.map((one) => one.commit.id))) as [Set<string>, Set<string>];
    const commit = (at(name) as Known).commit;
    return { name, commit, default: name === 'main', ahead: against ? [...mine].filter((id) => !main.has(id)).length : null, behind: against ? [...main].filter((id) => !mine.has(id)).length : null };
  };

  const answer = (action: string, input: Record<string, unknown>): unknown => {
    const text = (field: string) => String(input[field] ?? '');
    const from = text('at') || 'main';
    switch (action) {
      case 'branches': {
        const { some, more } = cut(Object.keys(BRANCHES).filter((name) => name.includes(text('named'))).sort(), input);
        return { branches: some.map((name) => branch(name, text('against'))), more };
      }
      case 'tags': return { tags: Object.entries(TAGS).map(([name, one]): Tag => ({ name, commit: at(idOf(one.on))?.commit ?? null, message: one.message })) };
      case 'commits': {
        const [name = 'main'] = (input.from ?? []) as string[];
        const skip = Number((input.after as { skip?: number } | undefined)?.skip ?? 0);
        const { some, more } = cut(past((input.after as { name?: string } | undefined)?.name ?? name), { skip, limit: input.limit });
        return { rows: some.map(({ commit }) => ({ commit, lane: 0, strands: [] })), next: more ? { name, skip: skip + some.length } : null };
      }
      case 'history': {
        const { some, more } = cut(past(from).filter(touches(text('path'))), input);
        return { commits: some.map(({ commit }) => ({ commit, path: text('path') })), more };
      }
      case 'commit': return at(from)?.commit;
      case 'changes': {
        const files = at(text('to'))?.changes ?? [];
        return { files, total: files.length };
      }
      case 'last_changes': {
        const start = text('path') && `${text('path')}/`;
        const names = new Set([...(at(from)?.files.keys() ?? [])].filter((path) => path.startsWith(start)).map((path) => path.slice(start.length).split('/')[0] ?? ''));
        const commits = past(from);
        const files: Record<string, string> = {};
        for (const name of names) files[name] = commits.find(touches(start + name))?.commit.id ?? '';
        return { files, commits: Object.fromEntries(Object.values(files).map((id) => [id, known.get(id)?.commit])) };
      }
      default: return undefined;
    }
  };

  const lists: Record<string, string> = {};
  // The server in memory lists what is here. The real one lists only branches at
  // the top, and finds a commit when somebody asks for it.
  for (const name of [...Object.keys(BRANCHES), ...known.keys()]) for (const [path, text] of at(name)?.files ?? []) lists[`${name}/${path}`] = text;
  return {
    lists,
    driver: {
      manifest: manifest as unknown as Manifest,
      act: ({ action, input }) => {
        const reply = answer(action, input);
        return reply === undefined ? {} : { reply };
      },
    },
  };
}

/** The made-up organization, with files and a history in its repository. */
export const withRepositories = (now: number) => (world: World): World => {
  const { driver, lists } = play(now);
  return {
    ...world,
    drivers: [...world.drivers.filter((one) => !one.manifest.kinds.some((kind) => kind.id === 'repository')), driver],
    nodes: world.nodes.map((one) => (one.kind === 'repository' ? { ...one, lists } : one)),
  };
};
