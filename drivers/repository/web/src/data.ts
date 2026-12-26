// How to ask a repository.

import { type State, useAsk, useAskAll } from '@node-black/client';
import { useCallback, useMemo, useState } from 'react';
import type { Branch } from './model.ts';

export * from './model.ts';

type Input = Record<string, unknown>;
const askFor = (ref: string, action: string, input: Input, on?: string) => ({ ref, action, input, ...(on !== undefined && { on }) });

/** One question to the driver, kept up to date while it is on screen. `on` is
 * the pull request it is about. */
export function useLook<T>(ref: string, action: string, input: Input | null, on?: string): Omit<State<unknown>, 'data'> & { data: T | undefined } {
  const { data, ...rest } = useAsk('call', input && askFor(ref, action, input, on));
  return { ...rest, data: data?.reply as T | undefined };
}

/** A long answer in parts. `next` says what to ask for the part after one, or
 * null if that was the last. `on` is as for `useLook`. */
export function usePages<T>(ref: string, action: string, first: Input, next: (part: T, had: number) => Input | null, on?: string): { parts: readonly T[]; loading: boolean; error: Error | undefined; onEnd: () => void } {
  const about = JSON.stringify([ref, action, first, on]);
  const [asked, setAsked] = useState<{ about: string; inputs: readonly Input[] }>({ about, inputs: [first] });
  // Another file or branch begins at its beginning.
  const inputs = asked.about === about ? asked.inputs : [first];
  const answers = useAskAll('call', useMemo(() => inputs.map((input) => askFor(ref, action, input, on)), [about, inputs.length]));
  const parts = useMemo(() => answers.flatMap((one) => (one.data ? [one.data.reply as T] : [])), [answers]);
  const last = parts.length === inputs.length ? parts.at(-1) : undefined;
  const onEnd = useCallback(() => {
    const more = last && next(last, inputs.length);
    if (more) setAsked({ about, inputs: [...inputs, more] });
  }, [last, about, inputs.length]);
  return { parts, loading: parts.length === 0 && !answers[0]?.error, error: answers[0]?.error, onEnd };
}

const MOST = 500;
interface Branches { branches: Branch[]; more: boolean }

/** Every branch, the main one first. */
export function useBranches(ref: string): { branches: readonly Branch[] | undefined; main: string; error: Error | undefined } {
  const { data, error } = useLook<Branches>(ref, 'branches', { limit: MOST });
  const main = data?.branches.find((one) => one.default)?.name ?? data?.branches[0]?.name ?? '';
  const branches = useMemo(() => data?.branches.toSorted((a, b) => Number(b.default) - Number(a.default)), [data]);
  return { branches, main, error };
}
