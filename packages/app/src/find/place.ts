// Where in something a result of a search opens. The address says which words
// were found and about where, and the screen of the thing shows them.

import { useMemo } from 'react';
import { replace, useRoute, withQuery } from '../route.ts';

export interface FoundAt {
  /** The words as they are written there. Between them can be more space than
   * here, such as the end of a line. */
  words: string;
  /** About how many letters into the text they are. */
  near: number;
  /** The page, slide or sheet they are on, counted from 1. */
  page: number | null;
  /** Forgets it, once somebody has seen it. */
  done: () => void;
}

/** What somebody was looking for when they came here, or null. */
export function useFoundAt(): FoundAt | null {
  const { query } = useRoute();
  const [words, near, page] = [query.get('find'), query.get('near'), query.get('page')];
  return useMemo(() => (words ? { words, near: Number(near) || 0, page: Number(page) || null, done: () => replace(withQuery(query, { find: null, near: null, page: null })) } : null), [words, near, page, query]);
}

const escaped = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** Where some words are in a text: the place that is closest to where they
 * should be. */
export function placeOf(text: string, words: string, near: number): { from: number; to: number } | null {
  const parts = words.trim().split(/\s+/).filter(Boolean).map(escaped);
  if (parts.length === 0) return null;
  let best: { from: number; to: number } | null = null;
  for (const one of text.matchAll(new RegExp(parts.join('\\s+'), 'g'))) {
    if (best && Math.abs(one.index - near) >= Math.abs(best.from - near)) break;
    best = { from: one.index, to: one.index + one[0].length };
  }
  return best;
}
