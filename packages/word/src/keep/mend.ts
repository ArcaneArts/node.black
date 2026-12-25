// Puts a changed XML file together from what it was before. Whatever still means
// the same is taken from there letter for letter: a paragraph, a row, a run. Only
// what somebody touched is in the words of the editor.

import { type Element, read, textOf } from './xml.ts';

/** Past this, two lists are gone through once instead of compared in full. */
const MOST = 1_500_000;

export function mendXml(before: Uint8Array, after: Uint8Array, ids: boolean): Uint8Array {
  try {
    const old = textOf(before);
    const a = read(old, ids);
    const now = ids ? textOf(after) : withoutIds(textOf(after), a);
    const b = read(now, ids);
    // Its first lines, unless they promise another encoding than what we write.
    const same = !/^\ufeff?\s*<\?xml[^>]*encoding=["'](?!utf-8)/i.test(old);
    const out = (same ? old.slice(0, a.start) : now.slice(0, b.start)) + new Mender(old, now).one(a, b, new Map()) + old.slice(a.end);
    // Nothing that was saved may be missing, and nothing may come back.
    if (read(out, ids).hash === b.hash) return new TextEncoder().encode(out);
  } catch {
    // Then it stays the way the editor wrote it.
  }
  return after;
}

/** The editor gives every paragraph an ID, and says at the top that a program may
 * not know what that is. Neither was asked for. */
function withoutIds(text: string, before: Element): string {
  const plain = text.replace(/<[\w.-]+:p(?=\s)[^>]*>/g, (tag) => tag.replace(/\s[\w.-]+:(?:paraId|textId)="[0-9A-Fa-f]{8}"/g, ''));
  const top = plain.replace(/^\ufeff?\s*<\?[^]*?\?>\s*/, '');
  const root = top.slice(0, top.indexOf('>') + 1);
  const had = before.head.match(/markup-compatibility\/2006 Ignorable=([^\u0000]*)/)?.[1]?.split(' ') ?? [];
  const rest = plain.slice(plain.indexOf(root) + root.length);
  const fixed = root.replace(/\s([\w.-]+:Ignorable)="([^"]*)"/, (_, name: string, all: string) => {
    const left = all.split(/\s+/).filter((prefix) => {
      const space = new RegExp(`xmlns:${prefix}="([^"]*)"`).exec(root)?.[1] ?? '';
      return had.includes(space) || rest.includes(`${prefix}:`);
    });
    return left.length > 0 ? ` ${name}="${left.join(' ')}"` : '';
  });
  return plain.replace(root, () => fixed);
}

const escaped = (text: string) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('"', '&quot;');

type Names = ReadonlyMap<string, string>;

class Mender {
  private readonly old: string;
  private readonly now: string;
  constructor(old: string, now: string) {
    this.old = old;
    this.now = now;
  }

  /** `scope` is what the prefixes mean where this goes. */
  one(a: Element, b: Element, scope: Names): string {
    // Words between elements are not taken apart.
    if (a.texts.some(Boolean) || b.texts.some(Boolean) || a.inner === a.end || b.inner === b.end) return this.piece(this.now, b, b.end, scope).text;
    const ours = a.head === b.head;
    const { text, names } = ours ? this.piece(this.old, a, a.inner, scope) : this.piece(this.now, b, b.inner, scope);
    let out = text;
    // What stands before the first child, such as a comment of a program.
    if (ours) out += this.old.slice(a.inner, a.children[0]?.start ?? a.outer);
    for (const [i, j] of pairs(a.children, b.children)) {
      const [was, is] = [a.children[i ?? -1], b.children[j]];
      if (!is) continue;
      const after = was ? this.old.slice(was.end, a.children[(i ?? 0) + 1]?.start ?? a.outer) : '';
      if (was && was.hash === is.hash) out += this.piece(this.old, was, was.end, names).text + after;
      else if (was && nameOf(was) === nameOf(is)) out += this.one(was, is, names) + after;
      else out += this.piece(this.now, is, is.end, names).text;
    }
    return out + (ours ? this.old.slice(a.outer, a.end) : this.now.slice(b.outer, b.end));
  }

  /** `one` as it stands in `from`, up to `to`. Where it goes a prefix may mean
   * something else or nothing, and then it says itself what it means. */
  private piece(from: string, one: Element, to: number, scope: Names): { text: string; names: Names } {
    const [tag, rest] = [from.slice(one.start, one.inner), from.slice(one.inner, to)];
    const names = new Map(scope);
    let more = '';
    const say = (prefix: string, space: string) => {
      if (!tag.includes(prefix ? `xmlns:${prefix}=` : 'xmlns=')) more += ` xmlns${prefix && ':'}${prefix}="${escaped(space)}"`;
      names.set(prefix, space);
    };
    for (const [prefix, space] of one.names) if (prefix && prefix !== 'xml' && scope.get(prefix) !== space && uses(tag, rest, prefix)) say(prefix, space);
    if ((scope.get('') ?? '') !== (one.names.get('') ?? '')) say('', one.names.get('') ?? '');
    if (!more) return { text: tag + rest, names };
    const end = tag.endsWith('/>') ? -2 : -1;
    return { text: tag.slice(0, end) + more + tag.slice(end) + rest, names };
  }
}

/** Whether a prefix is in there, also in a list of prefixes. */
const uses = (tag: string, rest: string, prefix: string) => tag.includes(prefix) || rest.includes(`${prefix}:`) || rest.includes(`"${prefix}`) || rest.includes(` ${prefix}`);

const nameOf = ({ head }: Element) => head.split('\u0000', 1)[0];

/** Which old child each new one is, in order. */
function pairs(a: readonly Element[], b: readonly Element[]): [number | undefined, number][] {
  const out: [number | undefined, number][] = [];
  let start = 0;
  while (start < a.length && start < b.length && a[start]?.hash === b[start]?.hash) { out.push([start, start]); start += 1; }
  let [endA, endB] = [a.length, b.length];
  while (endA > start && endB > start && a[endA - 1]?.hash === b[endB - 1]?.hash) { endA -= 1; endB -= 1; }
  const anchors = [...common(a.slice(start, endA), b.slice(start, endB)).map(([i, j]) => [i + start, j + start] as const), [endA, endB] as const];
  let [i, j] = [start, start];
  for (const [nextA, nextB] of anchors) {
    // In between two that stayed, the first belongs to the first.
    for (; j < nextB; j += 1) {
      const fits = i < nextA && nameOf(a[i] as Element) === nameOf(b[j] as Element);
      out.push([fits ? i : undefined, j]);
      if (fits) i += 1;
    }
    if (nextB < endB) out.push([nextA, nextB]);
    [i, j] = [nextA + 1, nextB + 1];
  }
  for (let k = 0; endB + k < b.length; k += 1) out.push([endA + k, endB + k]);
  return out;
}

/** What is in both, in the same order. */
function common(a: readonly Element[], b: readonly Element[]): [number, number][] {
  const out: [number, number][] = [];
  if (a.length === 0 || b.length === 0) return out;
  if (a.length * b.length > MOST) {
    let from = 0;
    b.forEach(({ hash }, j) => {
      const i = a.findIndex((one, at) => at >= from && at < from + 200 && one.hash === hash);
      if (i >= 0) { out.push([i, j]); from = i + 1; }
    });
    return out;
  }
  const wide = b.length + 1;
  const long = new Uint32Array((a.length + 1) * wide);
  for (let i = a.length - 1; i >= 0; i -= 1) for (let j = b.length - 1; j >= 0; j -= 1) long[i * wide + j] = a[i]?.hash === b[j]?.hash ? (long[(i + 1) * wide + j + 1] ?? 0) + 1 : Math.max(long[(i + 1) * wide + j] ?? 0, long[i * wide + j + 1] ?? 0);
  for (let [i, j] = [0, 0]; i < a.length && j < b.length;) {
    if (a[i]?.hash === b[j]?.hash) { out.push([i, j]); i += 1; j += 1; } else if ((long[(i + 1) * wide + j] ?? 0) >= (long[i * wide + j + 1] ?? 0)) i += 1;
    else j += 1;
  }
  return out;
}
