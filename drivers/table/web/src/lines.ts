// The lines of a list, from top to bottom: rows, their subtasks, the heads of
// groups, and the place to add one. A hundred thousand of them are made in a few
// milliseconds, and what is on the screen is looked up by its number.

import type { Group, Looked } from './model.ts';

export type Line =
  | { is: 'row'; id: string; /** How deep it is below a task. */ depth: number; /** Its group, by number. */ group: number; /** Subtasks in this list. */ has: number; open: boolean }
  | { is: 'group'; group: number; open: boolean }
  | { is: 'add'; group: number };

export interface Lines {
  all: readonly Line[];
  /** Where a row is. The first line, if it were there twice. */
  at: ReadonlyMap<string, number>;
  groups: readonly Group[];
}

const DEEPEST = 30;
const NONE: readonly Group[] = [];

/** @param open Tasks whose subtasks are shown.
 * @param shut Groups that are folded, by name.
 * @param adds Whether there is a place to add a row. */
export function linesOf(looked: Pick<Looked, 'order' | 'under' | 'groups'>, open: ReadonlySet<string>, shut: ReadonlySet<string>, adds: boolean): Lines {
  const { order = [], under = {}, groups = NONE } = looked;
  const all: Line[] = [];
  const at = new Map<string, number>();
  const put = (id: string, depth: number, group: number) => {
    // A row inside itself cannot be, and must never hang the screen.
    if (depth > DEEPEST || at.has(id)) return;
    const below = under[id] ?? [];
    const shown = below.length > 0 && open.has(id);
    at.set(id, all.length);
    all.push({ is: 'row', id, depth, group, has: below.length, open: shown });
    if (shown) for (const one of below) put(one, depth + 1, group);
  };
  if (groups.length === 0) {
    for (const id of order) put(id, 0, 0);
    if (adds) all.push({ is: 'add', group: 0 });
    return { all, at, groups };
  }
  let next = 0;
  groups.forEach((group, n) => {
    const end = next + (group.rows ?? group.count);
    const isOpen = !shut.has(group.name);
    all.push({ is: 'group', group: n, open: isOpen });
    if (isOpen) {
      for (let i = next; i < end && i < order.length; i += 1) put(order[i]!, 0, n);
      if (adds) all.push({ is: 'add', group: n });
    }
    next = end;
  });
  return { all, at, groups };
}
