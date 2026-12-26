// Plays the repository driver in memory, for building the screens, their
// pictures and their checks. The real one is `drivers/repository/src`. This has
// a made-up history of a few commits, and does only what the screens show. Its
// manifest is written by the real one.

import type { Change, Manifest, NodeRecord } from '@node-black/client';
import { type Acting, type PlayedDriver, Problem, type World } from '@node-black/client/stand-in';
import { type answersFor, type Conflict, type Part, resultOf, type Side } from '../src/conflict.ts';
import type { Branch, Commit, FileChange, PullState, Spot, Tag } from '../src/model.ts';
import manifest from './manifest.json' with { type: 'json' };
import { BRANCHES, CHECKS, type Made, MADE, PULLS, RELEASES, REVIEWS, RULES, RUNS, TAGS, THREADS, UNFINISHED, WORKFLOWS } from './seeds.ts';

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
      changes.push({ what: text === null ? 'removed' : before === undefined ? 'added' : 'changed', path, was: null, lines: apart(before ?? '', text ?? ''), new: text === null ? null : ['file', idOf(text)] });
    }
    const person = { name: one.who, email: `${one.who.toLowerCase()}@example.org`, time: now - one.ago, offset: 0 };
    const id = idOf(one.id);
    out.set(id, { commit: { id, parents, author: person, committer: person, title: one.title, body: one.body ?? '' }, files, changes });
  }
  return out;
}

export function play(now: number): { driver: PlayedDriver; lists: Record<string, string>; records: NodeRecord[]; threads: NonNullable<World['threads']> } {
  const known = build(MADE, now);
  const tips = new Map(Object.entries(BRANCHES).map(([name, on]) => [name, idOf(on)]));
  const at = (name: string): Known | undefined => known.get(tips.get(name) ?? name) ?? [...known].find(([id]) => name.length >= 7 && id.startsWith(name))?.[1];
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

  const idsOf = (name: string) => new Set(past(name).map((one) => one.commit.id));
  /** The newest commit that is in both. */
  const split = (a: string, b: string): string | null => {
    const mine = idsOf(a);
    return past(b).find((one) => mine.has(one.commit.id))?.commit.id ?? null;
  };
  /** Everything that is different between two commits. */
  const between = (from: string | null, to: string): FileChange[] => {
    const [old, next] = [(from && at(from)?.files) || new Map<string, string>(), at(to)?.files ?? new Map<string, string>()];
    return [...new Set([...old.keys(), ...next.keys()])].sort().flatMap((path): FileChange[] => {
      const [before, after] = [old.get(path), next.get(path)];
      if (before === after) return [];
      return [{ what: after === undefined ? 'removed' : before === undefined ? 'added' : 'changed', path, was: null, lines: apart(before ?? '', after ?? ''), new: after === undefined ? null : ['file', idOf(after)] }];
    });
  };

  /** Files that both changed. They are cut only where they stop being the same,
   * once from the top and once from the end, which the real one does much
   * better. */
  const clashing = (from: string, into: string): Conflict[] => {
    const common = split(into, from);
    const ours = new Set(between(common, into).map((one) => one.path));
    return between(common, from).filter((one) => ours.has(one.path) && at(into)?.files.get(one.path) !== at(from)?.files.get(one.path)).map(({ path }): Conflict => {
      const [was, a, b] = [common, into, from].map((name) => (name === null ? undefined : at(name)?.files.get(path)));
      const version = (text: string | undefined) => (text === undefined ? null : { path, kind: 'file', id: idOf(text) });
      const about = { paths: [path], why: `Both changed ${path}`, base: version(was), ours: version(a), theirs: version(b) };
      if (a === undefined || b === undefined || a.includes('\0')) return { ...about, kind: a === undefined || b === undefined ? 'modify/delete' : 'binary', parts: null };
      const [first, second] = [a, b].map((text) => text.split(/(?<=\n)/)) as [string[], string[]];
      let start = 0;
      while (start < first.length && first[start] === second[start]) start += 1;
      let end = 0;
      while (end < Math.min(first.length, second.length) - start && first.at(-1 - end) === second.at(-1 - end)) end += 1;
      const middle = (all: string[]) => all.slice(start, all.length - end).join('');
      const parts: Part[] = [{ settled: first.slice(0, start).join('') }, { choice: { base: '', ours: middle(first), theirs: middle(second) } }, { settled: end > 0 ? first.slice(-end).join('') : '' }];
      return { ...about, kind: 'contents', parts: parts.filter((part) => !('settled' in part) || part.settled !== '') };
    });
  };
  /** What a file becomes. Undefined while nobody chose. */
  const answered = (one: Conflict, solved: readonly { files?: ReturnType<typeof answersFor>; rest?: Side }[], from: string, into: string): string | null | undefined => {
    const [path = ''] = one.paths;
    const said = solved.flatMap(({ files = [] }) => files).find((file) => file.path === path);
    if (said && 'text' in said) return said.text;
    if (said && 'gone' in said) return null;
    const take = said?.take ?? solved.find(({ rest }) => rest)?.rest;
    if (!take) return undefined;
    if (take === 'both') return `${one.parts?.map((part) => ('settled' in part ? part.settled : part.choice.ours + part.choice.theirs)).join('') ?? ''}`;
    return one.parts ? resultOf(one, new Map(), take) : (at(take === 'into' ? into : from)?.files.get(path) ?? null);
  };

  /** How a pull request stands. */
  const stands = (pull: NodeRecord, records: readonly NodeRecord[]): PullState => {
    const { from, into, state, base, head } = pull.fields as Record<string, string>;
    if (state !== 'open') return { base: base ?? null, head: head ?? '' };
    const [mine, theirs] = [idsOf(from ?? ''), idsOf(into ?? '')];
    const common = split(into ?? '', from ?? '');
    const conflicts = clashing(from ?? '', into ?? '').length;
    const failing = records.filter((one) => one.kind === 'check' && one.fields.commit === head && one.fields.state !== 'passed');
    const against = records.filter((one) => one.kind === 'review' && one.fields.pull === pull.id && one.fields.says === 'changes');
    return {
      base: common, head: head ?? '', ahead: [...mine].filter((id) => !theirs.has(id)).length, behind: [...theirs].filter((id) => !mine.has(id)).length,
      merges: conflicts > 0 ? 'conflicts' : 'clean', conflicts, ways: ['merge', 'squash', 'rebase'],
      missing: [
        ...(pull.fields.draft === true ? [{ what: 'draft', why: 'it is a draft' }] : []), ...(against.length > 0 ? [{ what: 'changes', why: 'somebody wants changes' }] : []),
        ...failing.map((one) => ({ what: 'check', why: `${String(one.fields.name)} is ${String(one.fields.state)}` })),
      ],
    };
  };
  // The server in memory lists what is here. The real one lists only branches at
  // the top, and finds a commit when somebody asks for it.
  const lists: Record<string, string> = {};
  const list = (name: string) => {
    for (const path of Object.keys(lists)) if (path.startsWith(`${name}/`)) delete lists[path];
    for (const [path, text] of at(name)?.files ?? []) lists[`${name}/${path}`] = text;
  };
  const put = (kind: string, id: string, fields: Record<string, unknown>): Change => ({ put: { kind, id, fields } });
  /** What changes something, or answers about a pull request. */
  const people: Record<string, string> = { sam: 'Sam', dana: 'Dana', lee: 'Lee', claude: 'Claude' };
  /** A new commit on a branch. */
  const write = (branch: string, me: string, when: number, title: string, edits: readonly [string, string | null][], also: readonly string[] = []) => {
    const parent = tips.get(branch) ?? '';
    const files = new Map(known.get(parent)?.files);
    const changes = edits.map(([path, text]): FileChange => {
      const before = files.get(path);
      if (text === null) files.delete(path);
      else files.set(path, text);
      return { what: text === null ? 'removed' : before === undefined ? 'added' : 'changed', path, was: null, lines: apart(before ?? '', text ?? ''), new: text === null ? null : ['file', idOf(text)] };
    });
    const id = idOf(`${parent} ${title} ${when}`);
    const person = { name: people[me] ?? me, email: `${me}@example.org`, time: when };
    known.set(id, { commit: { id, parents: [parent, ...also], author: person, committer: person, title, body: '' }, files, changes });
    tips.set(branch, id);
    for (const name of [branch, id]) list(name);
    return { said: `changed ${edits[0]?.[0] ?? ''} on ${branch}`, reply: { commit: id }, changes: [put('tip', branch, { name: `refs/heads/${branch}`, commit: id })] };
  };
  const act: PlayedDriver['act'] = ({ action, on, input, at: into = '' }, { records, me, now: at_, newId }: Acting) => {
    const branch = [...tips.keys()].find((name) => into.startsWith(`${name}/`)) ?? '';
    const path = into.slice(branch.length + 1);
    const message = String(input.message ?? '');
    const pulls = records.filter((one) => one.kind === 'pull');
    const patch = (fields: Record<string, unknown>): Change[] => (on ? [{ patch: { kind: 'pull', id: on.id, fields } }] : []);
    const values = { ...on?.fields };
    switch (action) {
      case 'open_pull': {
        const [id, number] = [newId(), Math.max(0, ...pulls.map((one) => Number(one.fields.number))) + 1];
        const from = String(input.from);
        const same = pulls.find((one) => one.fields.state === 'open' && one.fields.from === from);
        if (same) throw new Problem({ error: 'bad_input', field: 'from', why: `is in pull request ${String(same.fields.number)} already` });
        return { changes: [put('pull', id, { into: 'main', ...input, number, author: me, head: tips.get(from), state: 'open', opened: at_, changed: at_ })], said: 'opened pull request {number}, {title}', values: { ...input, number }, reply: { id, number } };
      }
      case 'change_pull': return { changes: patch(input), said: 'changed pull request {number}, {title}', values };
      case 'make_branch': {
        const name = String(input.name);
        if (tips.has(name)) throw new Problem({ error: 'bad_input', field: 'name', why: 'is taken' });
        tips.set(name, at(String(input.from || 'main'))?.commit.id ?? '');
        list(name);
        return { said: `made the branch ${name}`, changes: [put('tip', name, { name: `refs/heads/${name}`, commit: tips.get(name) })] };
      }
      case 'write_file':
      case 'remove_file':
      case 'move_file': {
        const [then, now_] = [at(String(input.seen))?.files.get(path), at(branch)?.files.get(path)];
        if (input.seen && then !== now_) throw new Problem({ error: 'conflict', what: branch, current: null });
        if (action === 'write_file') return write(branch, me, at_, message || `Change ${path}`, [[path, String(input.text)]]);
        if (action === 'remove_file') return write(branch, me, at_, message || `Remove ${path}`, [[path, null]]);
        return write(branch, me, at_, message || `Move ${path}`, [[path, null], [String(input.to), now_ ?? '']]);
      }
      case 'close_pull': return { changes: patch({ state: 'closed', ended: at_, by: me }), said: 'closed pull request {number}, {title}', values };
      case 'reopen_pull': return { changes: patch({ state: 'open', ended: null, by: null }), said: 'opened pull request {number} again, {title}', values };
      case 'review': return on ? { changes: [put('review', newId(), { pull: on.id, who: me, says: input.says, text: input.text ?? '', commit: input.seen, at: at_, counts: true })], said: input.says === 'approved' ? 'approved pull request {number}, {title}' : 'wrote about pull request {number}, {title}', values } : {};
      case 'view_file': {
        const id = `${on?.id}.${idOf(String(input.path)).slice(0, 12)}`;
        return { changes: [input.on === true ? put('viewed', id, { pull: on?.id, path: input.path, contents: input.contents }) : { remove: { kind: 'viewed', id } }] };
      }
      case 'merge_pull': {
        if (!on) return {};
        const { from, into, head } = on.fields as Record<string, string>;
        const base = split(into ?? '', from ?? '');
        const id = idOf(`merge ${on.id}`);
        const person = { name: 'Sam', email: 'sam@example.org', time: at_ };
        const files = new Map(at(into ?? '')?.files);
        for (const one of between(base, from ?? '')) {
          const text = at(from ?? '')?.files.get(one.path);
          if (text === undefined) files.delete(one.path);
          else files.set(one.path, text);
        }
        known.set(id, { commit: { id, parents: [tips.get(into ?? '') ?? '', tips.get(from ?? '') ?? ''], author: person, committer: person, title: `Merge pull request #${String(on.fields.number)}: ${String(on.fields.title)}`, body: '' }, files, changes: between(base, from ?? '') });
        tips.set(into ?? '', id);
        for (const name of [into ?? '', id]) list(name);
        return { changes: patch({ state: 'merged', ended: at_, by: me, base, head, merged: id, how: input.how }), said: 'merged pull request {number}, {title}', values, reply: { commit: id } };
      }
      case 'workflows': return { reply: { at: 'main', workflows: WORKFLOWS } };
      case 'pull_state': return on ? { reply: stands(on, records) } : {};
      case 'conflicts': {
        const { from = '', into = '' } = (on?.fields ?? {}) as Record<string, string>;
        const files = clashing(from, into);
        const [skip, limit] = [Number(input.skip ?? 0), Number(input.limit ?? 20)];
        return { reply: { conflicts: files.length > 0 ? { at: null, files: files.slice(skip, skip + limit) } : null, total: files.length, more: files.length > skip + limit, head: tips.get(from), into: tips.get(into) } };
      }
      case 'catch_up_pull': {
        const { from = '', into = '' } = (on?.fields ?? {}) as Record<string, string>;
        for (const [seen, name] of [[input.seen, from], [input.seen_into, into]]) if (seen && seen !== tips.get(String(name))) throw new Problem({ error: 'conflict', what: String(name), current: null });
        const both = clashing(from, into);
        const edits = both.map((one): [string, string | null | undefined] => [one.paths[0] ?? '', answered(one, (input.solved ?? []) as Parameters<typeof answered>[1], from, into)]);
        const open = edits.filter(([, text]) => text === undefined).length;
        if (open > 0) throw new Problem({ error: 'conflict', what: `${open} files, and somebody has to choose`, current: null });
        const theirs = between(split(into, from), into).filter((one) => !both.some(({ paths }) => paths.includes(one.path))).map(({ path }): [string, string | null] => [path, at(into)?.files.get(path) ?? null]);
        const { reply, changes } = write(from, me, at_, `Merge ${into} into ${from}`, [...theirs, ...(edits as [string, string | null][])], [tips.get(into) ?? '']);
        return { reply, changes: [...changes, ...patch({ head: reply.commit, changed: at_ })], said: 'brought pull request {number} up to date, {title}', values };
      }
      case 'add_rule': return { changes: [put('rule', newId(), input)], said: `protected ${String(input.branches)}` };
      case 'change_rule':
      case 'change_release': return on ? { changes: [{ patch: { kind: on.kind, id: on.id, fields: input } }], said: action === 'change_rule' ? 'changed the protection of {branches}' : 'changed the release {title}', values } : {};
      case 'remove_rule':
      case 'remove_release':
      case 'remove_release_file': return on ? { changes: [{ remove: { kind: on.kind, id: on.id } }], said: action === 'remove_rule' ? 'stopped protecting {branches}' : action === 'remove_release' ? 'removed the release {title}' : 'removed {name} from a release', values } : {};
      case 'make_release': {
        const tag = String(input.tag);
        if (records.some((one) => one.kind === 'release' && one.fields.tag === tag)) throw new Problem({ error: 'bad_input', field: 'tag', why: 'has a release already' });
        return { changes: [put('release', newId(), { title: tag, ...input, commit: tips.get('main'), at: at_, author: me })], said: `released ${tag}` };
      }
      case 'add_release_file':
        // The real one takes the ID of something that was uploaded.
        if (typeof input.file !== 'string') throw new Problem({ error: 'bad_input', field: 'file', why: 'expected Blob' });
        return { changes: [put('release_file', newId(), { ...input, release: on?.id, at: at_ })], said: 'added {name} to the release {title}', values: { ...values, name: input.name } };
      case 'set_mirror': return { changes: [put('mirror', 'mirror', { address: input.address, user: input.user, state: 'fine', at: at_ })], said: 'set up a copy at {address}', values: input };
      case 'remove_mirror': return { changes: [{ remove: { kind: 'mirror', id: 'mirror' } }], said: 'stopped the copy' };
      // Only whoever it belongs to gets it.
      case 'unfinished': return { reply: { work: me === 'sam' ? UNFINISHED.map(({ ago, ...one }) => ({ ...one, at: at_ - ago })) : [] } };
      // Nothing moves in a made-up history, so every line is where it was.
      case 'follow_lines': return { reply: { places: ((input.places ?? []) as Spot[]).map(({ path, line, count, commit }) => ({ path, line, count, commit })) } };
      default: {
        const reply = answer(action, input);
        return reply === undefined ? {} : { reply };
      }
    }
  };

  const answer = (action: string, input: Record<string, unknown>): unknown => {
    const text = (field: string) => String(input[field] ?? '');
    const from = text('at') || 'main';
    switch (action) {
      case 'branches': {
        const { some, more } = cut([...tips.keys()].filter((name) => name.includes(text('named'))).sort(), input);
        return { branches: some.map((name) => branch(name, text('against'))), more };
      }
      case 'tags': return { tags: Object.entries(TAGS).map(([name, one]): Tag => ({ name, commit: at(idOf(one.on))?.commit ?? null, message: one.message })) };
      case 'commits': {
        const [name = 'main'] = (input.from ?? []) as string[];
        const skip = Number((input.after as { skip?: number } | undefined)?.skip ?? 0);
        const without = new Set(((input.without ?? []) as string[]).flatMap((one) => [...idsOf(one)]));
        const { some, more } = cut(past((input.after as { name?: string } | undefined)?.name ?? name).filter((one) => !without.has(one.commit.id)), { skip, limit: input.limit });
        return { rows: some.map(({ commit }) => ({ commit, lane: 0, strands: [] })), next: more ? { name, skip: skip + some.length } : null };
      }
      case 'history': {
        const { some, more } = cut(past(from).filter(touches(text('path'))), input);
        return { commits: some.map(({ commit }) => ({ commit, path: text('path') })), more };
      }
      case 'commit': return at(from)?.commit;
      case 'changes': {
        const files = text('from') ? between(text('from'), text('to')) : (at(text('to'))?.changes ?? []);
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
      case 'find_files': return { files: [...(at(from)?.files.keys() ?? [])].filter((path) => text('words').toLowerCase().split(/\s+/).every((word) => path.toLowerCase().includes(word))).slice(0, Number(input.limit ?? 50)) };
      case 'search': {
        const [wanted, folders] = [text('text').toLowerCase(), (input.inside ?? []) as string[]];
        const files = [...(at(from)?.files ?? [])].filter(([path]) => folders.length === 0 || folders.some((one) => path === one || path.startsWith(`${one}/`)));
        return {
          files: files.flatMap(([path, all]) => {
            const lines = all.split('\n').flatMap((line, i) => (line.toLowerCase().includes(wanted) ? [{ line: i + 1, text: line, at: line.toLowerCase().indexOf(wanted) }] : []));
            return lines.length > 0 ? [{ path, lines }] : [];
          }),
          more: false,
        };
      }
      case 'blame': {
        // Whoever first had this line in the file.
        const [path, line] = [text('path'), Number(input.line ?? 1)];
        const words = at(from)?.files.get(path)?.split('\n')[line - 1] ?? '';
        const found = past(from).filter(touches(path)).findLast((one) => one.files.get(path)?.split('\n').includes(words));
        return found ? { parts: [{ line, count: 1, commit: found.commit.id, path, was: line, before: null }], commits: [found.commit] } : { parts: [], commits: [] };
      }
      default: return undefined;
    }
  };

  for (const name of [...tips.keys(), ...known.keys()]) list(name);
  const headOf = (id: string) => PULLS.find((one) => one.id === id)?.head ?? '';
  return {
    lists,
    records: [
      ...PULLS.map(({ id, head, base, ago, ended, ...fields }): NodeRecord => ({ kind: 'pull', id, fields: { ...fields, head: idOf(head), ...(base && { base: idOf(base) }), opened: now - ago, changed: now - ago, ...(ended && { ended: now - ended }) } })),
      ...REVIEWS.map(({ id, pull, ago, ...fields }): NodeRecord => ({ kind: 'review', id, fields: { ...fields, pull, commit: idOf(headOf(pull)), counts: true, at: now - ago } })),
      { kind: 'runs', id: 'runs', fields: { on: true, github: true, cores: 2 } },
      ...RUNS.map(({ id, on, ago, event, ...fields }): NodeRecord => ({ kind: 'run', id, fields: { ...fields, event, path: '.github/workflows/tests.yml', ref: `refs/heads/${fields.branch}`, commit: idOf(headOf(on)), source: idOf(headOf(on)), who: 'sam', at: now - ago, attempt: 1, began: now - ago, ended: fields.state === 'running' ? null : now - ago + 74_000, notes: [] } })),
      ...RELEASES.map(({ id, on, ago, files: _, ...fields }): NodeRecord => ({ kind: 'release', id, fields: { ...fields, commit: idOf(on), at: now - ago } })),
      ...RELEASES.flatMap(({ id, ago, files }) => files.map((name): NodeRecord => ({ kind: 'release_file', id: `${id}.${name}`, fields: { release: id, name, file: `blob ${name}`, at: now - ago } }))),
      ...RULES.map(({ id, ...fields }): NodeRecord => ({ kind: 'rule', id, fields })),
      ...CHECKS.map(({ id, pull, ago, ...fields }): NodeRecord => ({ kind: 'check', id, fields: { ...fields, commit: idOf(headOf(pull)), at: now - ago } })),
    ],
    threads: THREADS.map(({ pull, path, line, id, remarks }) => ({ on: `code#pull/${pull}`, id, place: { path, commit: idOf(headOf(pull)), line, count: 1 }, remarks: remarks.map(({ ago, ...one }) => ({ ...one, at: now - ago })) })),
    driver: {
      manifest: manifest as unknown as Manifest,
      act,
    },
  };
}

/** The made-up organization, with files and a history in its repository. */
export const withRepositories = (now: number) => (world: World): World => {
  const { driver, lists, records, threads } = play(now);
  return {
    ...world,
    drivers: [...world.drivers.filter((one) => !one.manifest.kinds.some((kind) => kind.id === 'repository')), driver],
    nodes: world.nodes.map((one) => (one.kind === 'repository' ? { ...one, lists, records, status: { health: one.status?.health ?? 'fine', stats: [{ id: 'pulls', name: 'Open pull requests', count: 3 }] } } : one)),
    threads: [...(world.threads ?? []), ...threads],
  };
};
