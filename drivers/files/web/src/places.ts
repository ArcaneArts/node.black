// Where in a file a comment is: a spot in a picture, or some words.

import type { Thread } from '@node-black/client';

export type Place = { x: number; y: number } | { quote: string; line?: string };

/** The core keeps a place without knowing what it means, so it may be anything. */
export function placeOf({ place }: Pick<Thread, 'place'>): Place | null {
  if (typeof place !== 'object' || place === null) return null;
  const { x, y, quote, line } = place as Record<string, unknown>;
  if (typeof x === 'number' && typeof y === 'number' && x >= 0 && x <= 1 && y >= 0 && y <= 1) return { x, y };
  return typeof quote === 'string' ? { quote, ...(typeof line === 'string' && { line }) } : null;
}
