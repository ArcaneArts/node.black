// Where things in a repository are. Everything has an address of its own, so
// Back works and a link leads to the same place:
//   …/code                        the files on the main branch
//   …/code?at=fix/login           the files on another one, or at a commit
//   …/code/fix/login/src/main.rs  a file on it
//   …/code/main/src?show=history  what happened to a folder
//   …/code?show=search&q=tide     what is in the files
//   …/code?commit=9fceb02…        a commit
//   …/code?on=pull/k3x&show=changes  a pull request, and what it changes
//   …/code?show=runs&part=setup   what runs there, and how that is set up
//   …/code?on=run/k3x&job=a1      a run of a workflow, and one of its jobs

import { go, useAddress, useRoute } from '@node-black/app';
import type { Entry } from '@node-black/client';
import { useMemo } from 'react';
import { type Place, pathOf } from './data.ts';

export type Side = 'files' | 'history' | 'branches' | 'pulls' | 'runs' | 'search';
/** The sides of one pull request. */
export type PullSide = 'talk' | 'changes' | 'commits' | 'conflicts';
type Spot = Pick<Place, 'name' | 'path'>;

export interface Places {
  /** What of it is on screen. */
  side: Side;
  pullSide: PullSide;
  /** The branch or commit that is asked for, where there is no path. */
  at: string | null;
  /** The commit that is open. */
  commit: string | null;
  /** The lines somebody came for: `12-20`. */
  line: string | null;
  /** What somebody looks for. */
  sought: string;
  /** The address of a file or a folder, and of a line in it. */
  to: (spot: Spot, side?: Side, line?: number) => string;
  toCommit: (id: string) => string;
  toPull: (id: string, side?: PullSide) => string;
  /** The page of a run, and one of its jobs. */
  toRun: (id: string, job?: string) => string;
  /** The job that is open there. */
  job: string | null;
  /** How workflows are set up, in place of the runs. */
  isSetup: boolean;
  toSetup: string;
  /** The top of the main branch. */
  home: (side?: Side) => string;
  open: (spot: Spot, side?: Side) => void;
}

export function usePlaces(node: Entry): Places {
  const address = useAddress();
  const { query } = useRoute();
  const said = query.toString();
  return useMemo(() => {
    const show = query.get('show');
    const commit = query.get('commit');
    // The top of a branch is no path that the server would know: `fix/login` is
    // one name, and a commit is not listed anywhere.
    const to: Places['to'] = ({ name, path }, side = 'files', line) => {
      const show = [...(side === 'files' ? [] : [`show=${side}`]), ...(line === undefined ? [] : [`line=${line}`])];
      return path ? address(node, { at: { kind: 'path', path: pathOf({ name, path }) }, query: show.join('&') })
        : address(node, { query: [`at=${encodeURIComponent(name)}`, ...show].join('&') });
    };
    return {
      side: show === 'history' || show === 'branches' || show === 'pulls' || show === 'runs' || show === 'search' ? show : 'files',
      pullSide: show === 'changes' || show === 'commits' || show === 'conflicts' ? show : 'talk',
      at: query.get('at'),
      commit: commit && /^[0-9a-f]{7,40}$/.test(commit) ? commit : null,
      line: query.get('line'),
      sought: query.get('q') ?? '',
      to,
      home: (side = 'files') => address(node, { query: side === 'files' ? '' : `show=${side}` }),
      toCommit: (id) => address(node, { query: `commit=${id}` }),
      toPull: (id, side = 'talk') => address(node, { at: { kind: 'record', type: 'pull', id }, query: side === 'talk' ? '' : `show=${side}` }),
      toRun: (id, job) => address(node, { at: { kind: 'record', type: 'run', id }, query: job ? `job=${job}` : '' }),
      job: query.get('job'),
      isSetup: query.get('part') === 'setup',
      toSetup: address(node, { query: 'show=runs&part=setup' }),
      // Typing can begin as soon as Search is pressed, before a crossfade starts.
      open: (spot, side) => go(to(spot, side), { still: side === 'search' }),
    };
  }, [address, node, said]);
}
