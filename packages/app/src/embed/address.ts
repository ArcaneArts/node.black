// What an embed in a text points at. The file is ordinary Markdown, so it is a
// picture there, and after the `#` comes which part of it:
//   ![Tasks](node:k29x#view/board)
//   ![Costs](node:k29x#heading/Costs)
//   ![holds.rs](node:c0de/main/src/holds.rs#lines/10-24)

import { nodeOf, partOf, refOf } from '@node-black/client';

export interface Pointed {
  /** The node itself. */
  ref: string;
  /** Something its driver lists. */
  path: string | undefined;
  part: { type: string; id: string } | undefined;
}

const plain = (text: string): string => {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
};

export function readEmbed(address: string): Pointed {
  const at = address.indexOf('#');
  const [front, after] = at < 0 ? [address, ''] : [address.slice(0, at), address.slice(at + 1)];
  const inside = partOf(front);
  const slash = after.indexOf('/');
  // Only a word after the `#` is a heading, as everywhere in Markdown.
  const part = after === '' || after === '/' ? undefined : slash <= 0 ? { type: 'heading', id: plain(after.replace(/^\//, '')) } : { type: after.slice(0, slash), id: plain(after.slice(slash + 1)) };
  return { ref: refOf(nodeOf(front)), path: inside.kind === 'path' && inside.path !== '' ? inside.path : undefined, part: part?.id ? part : undefined };
}

/** `10-24`, `10`, and `L10-L24` as other programs write it. From 1, with both
 * ends. */
export function readLines(id: string): { from: number; to: number } | null {
  const found = /^L?(\d{1,7})(?:-L?(\d{1,7}))?$/i.exec(id.trim());
  if (!found) return null;
  const [one, two] = [Number(found[1]), Number(found[2] ?? found[1])];
  return one < 1 || two < 1 ? null : { from: Math.min(one, two), to: Math.max(one, two) };
}

const said = (words: string) => words.replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/[*_`~#]/g, '').replace(/\s+/g, ' ').trim().toLowerCase();
/** The way other programs point at a heading: `what-it-is`. */
const dashed = (words: string) => said(words).replace(/[^\p{L}\p{N} -]/gu, '').replace(/ /g, '-');

/** What is under one heading, up to the next one that is as large. Null if there
 * is no such heading any more. */
export function underHeading(text: string, wanted: string): { name: string; text: string } | null {
  const lines = text.split('\n');
  let fence: string | null = null;
  let start = -1;
  let level = 0;
  let name = '';
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i] ?? '';
    const mark = /^ {0,3}(`{3,}|~{3,})/.exec(line)?.[1];
    if (mark) {
      if (fence === null) fence = mark;
      else if (mark[0] === fence[0] && mark.length >= fence.length) fence = null;
      continue;
    }
    const found = fence === null ? /^ {0,3}(#{1,6})\s+(.*?)\s*#*\s*$/.exec(line) : null;
    if (!found) continue;
    const [, signs = '', words = ''] = found;
    if (start >= 0) {
      if (signs.length <= level) return { name, text: lines.slice(start, i).join('\n').trim() };
    } else if (said(words) === said(wanted) || dashed(words) === wanted.toLowerCase()) {
      [start, level, name] = [i + 1, signs.length, words];
    }
  }
  return start < 0 ? null : { name, text: lines.slice(start).join('\n').trim() };
}

/** What is at the very top of some files for other programs, between two lines
 * of dashes. */
export const withoutTop = (text: string): string => text.replace(/^---\r?\n[^]*?\r?\n---\r?\n/, '');
