// What was written without a connection can find its place gone when it arrives:
// the folder was thrown away, the name is taken, or somebody else wrote there
// first. Whoever wrote it may have closed the app hours ago, so it must not end
// with a message. It goes where it can.

import type { Known } from './guess.ts';
import type { Input, Wrong } from './generated.ts';
import { nodeOf } from './refs.ts';

export interface Refused {
  op: string;
  input: Readonly<Record<string, unknown>>;
  bytes?: Blob | undefined;
  /** From an earlier time the app was open, so no screen is waiting for it. */
  woken: boolean;
}

/** The place is not there, in the trash, or not for them. */
const GONE: ReadonlySet<Wrong['error']> = new Set<Wrong['error']>(['not_found', 'no_access', 'refused', 'unsupported']);
/** That says nothing about the change. It may work another time. */
export const LATER: ReadonlySet<Wrong['error']> = new Set<Wrong['error']>(['full', 'unavailable', 'broken']);

/** Whether somebody's words or files are in it, and only in it. */
export const holdsWork = ({ op, input, bytes }: Pick<Refused, 'op' | 'input' | 'bytes'>): boolean =>
  (op === 'create' || op === 'write') && (bytes !== undefined || typeof input.text === 'string' || typeof input.blob === 'string');

/** `plan.md` as `plan (from sam).md`, beside what somebody else wrote. */
export function beside(name: string, who: string): string {
  const from = ` (from ${who.replace(/[/\\:()]/g, '').slice(0, 40).trim()})`;
  if (name.includes(from)) return name;
  const dot = name.lastIndexOf('.');
  const at = dot > 0 ? dot : name.length;
  return `${name.slice(0, Math.min(at, 160))}${from}${name.slice(at)}`;
}

/** What to make instead, or nothing if it has no other place. */
export function elsewhere(refused: Refused, { error }: Wrong, known: Known, newId: () => string): Input<'create'> | undefined {
  const mine = `node:${known.me}` as Input<'create'>['in'];
  if (refused.op === 'create') {
    const input = refused.input as unknown as Input<'create'>;
    if (error === 'taken') return input.rename ? undefined : { ...input, rename: true };
    return GONE.has(error) && nodeOf(known.ref(input.in)) !== known.me ? { ...input, in: mine, rename: true } : undefined;
  }
  if (refused.op !== 'write' || !holdsWork(refused)) return undefined;
  const { ref, text, blob } = refused.input as unknown as Input<'write'>;
  const was = known.entry(ref);
  const name = was?.name ?? 'Written without a connection.md';
  const made = { id: newId(), kind: was?.kind, text, blob, rename: true };
  if (GONE.has(error)) return { ...made, in: mine, name };
  // An open page puts both versions together by itself.
  if (error === 'conflict' && refused.woken) return { ...made, in: (was?.above.at(-1)?.ref as Input<'create'>['in'] | undefined) ?? mine, name: beside(name, known.entry(known.me)?.name || 'another device') };
  return undefined;
}
