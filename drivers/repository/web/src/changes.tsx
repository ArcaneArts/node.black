// What a pull request changes, file after file, with comments on lines.

import { type Entry, type Thread, useClient, useRecords } from '@node-black/client';
import type { Side } from '@node-black/editor';
import { Act, count, List, Loading, type Row, Section, Text } from '@node-black/ui';
import { Check, CircleX, Eye, Info } from 'lucide-react';
import { useMemo, useState } from 'react';
import { type Beside, Difference } from './difference.tsx';
import { type FileChange, type Pull, type PullState, type Spot, spotOf, useLook } from './data.ts';
import { usePlaces } from './places.ts';
import { jobOf, type Marked } from './runs-model.ts';

/** How many files are drawn at once. Each has an editor of its own. */
const SOME = 10;
const MOST = 500;

type Follows = Pick<Spot, 'path' | 'line'> | null;

/** What the runs of its newest commit say about each file. */
function useMarks(node: Entry, commit: string): ReadonlyMap<string, readonly (Marked & { job: string })[]> {
  const { records: runs } = useRecords(node.ref, { kind: 'run', only: [{ field: 'commit', is: 'equal', value: commit }], limit: 50 });
  const { records: jobs } = useRecords(runs.length > 0 ? node.ref : null, { kind: 'run_job', only: [{ field: 'run', is: 'one_of', value: runs.map((one) => one.id) }], limit: 1000 });
  return useMemo(() => {
    const out = new Map<string, (Marked & { job: string })[]>();
    for (const job of jobs.map(jobOf)) {
      for (const one of job.marks) {
        // A push and the pull request often run the same, and say the same.
        const known = one.path === null ? undefined : (out.get(one.path) ?? []);
        if (known?.some((other) => other.line === one.line && other.text === one.text)) continue;
        if (one.path !== null) out.set(one.path, [...(known ?? []), { ...one, job: job.name }]);
      }
    }
    return out;
  }, [jobs]);
}

export function Changes({ node, pull, state, threads, onTalk, onNew }: {
  node: Entry;
  pull: Pull;
  state: PullState;
  threads: readonly Thread[];
  onTalk: (id: string) => void;
  onNew?: (spot: Spot) => void;
}) {
  const client = useClient();
  const places = usePlaces(node);
  const marks = useMarks(node, pull.head);
  const [shown, setShown] = useState(SOME);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const { data } = useLook<{ files: FileChange[]; total: number }>(node.ref, 'changes', { ...(state.base && { from: state.base }), to: state.head, limit: MOST });
  const { records } = useRecords(node.ref, { kind: 'viewed', only: [{ field: 'pull', is: 'equal', value: pull.id }], limit: 1000 });
  /** What somebody has looked at, with the contents it had then. */
  const seen = useMemo(() => new Map(records.map(({ fields }) => [String(fields.path), String(fields.contents ?? '')])), [records]);

  // A comment stays with its line, also when the file was changed or renamed
  // since.
  const spots = useMemo(() => threads.flatMap((one) => {
    const spot = spotOf(one.place);
    return spot && !one.resolved ? [{ id: one.id, who: one.remarks[0]?.who.user?.name ?? '', spot }] : [];
  }), [threads]);
  const { data: follows } = useLook<{ places: Follows[] }>(node.ref, 'follow_lines', spots.length > 0 ? { places: spots.map((one) => one.spot) } : null, pull.id);
  const talks = useMemo(() => {
    const out = new Map<string, Beside[]>();
    spots.forEach(({ id, who, spot }, i) => {
      const now = follows?.places[i];
      if (!now) return;
      const side: Side = spot.side === 'old' ? 'before' : 'after';
      const key = `${side} ${now.path}`;
      out.set(key, [...(out.get(key) ?? []), { id, who, side, line: now.line }]);
    });
    return out;
  }, [spots, follows]);

  if (!data) return <Loading />;
  if (data.total === 0) return <Text quiet>It changes no files.</Text>;
  const left = data.files.length - shown;
  const lost = follows ? spots.filter((_, i) => !follows.places[i]).length : 0;
  return (
    <>
      <Text quiet small>
        {`${count(data.total, 'file')} changed`}{seen.size > 0 && `, ${data.files.filter((one) => seen.get(one.path) === (one.new?.[1] ?? '')).length} seen`}
        {lost > 0 && `. ${count(lost, 'comment')} on lines that are gone ${lost === 1 ? 'is' : 'are'} only in the list`}
      </Text>
      {data.files.slice(0, shown).map((change) => {
        const contents = change.new?.[1] ?? '';
        const isSeen = seen.get(change.path) === contents;
        const folded = isSeen && !open.has(change.path);
        const mark = () => {
          client.do('call', { ref: node.ref, action: 'view_file', on: pull.id, input: { path: change.path, contents, on: !isSeen } });
          setOpen((all) => new Set([...all].filter((one) => one !== change.path)));
        };
        return (
          <Section
            key={change.path} title={change.was && change.was !== change.path ? `${change.was} is now ${change.path}` : change.path}
            act={<Act plain do={{ label: isSeen ? 'Seen' : 'Mark as seen', icon: isSeen ? Check : Eye, does: mark }} />}
          >
            {marks.has(change.path) && (
              <List
                label={`What runs say about ${change.path}`} few={5}
                rows={(marks.get(change.path) ?? []).map((one, i): Row => ({
                  id: String(i), name: one.title || one.text.split('\n')[0] || 'Look here', icon: one.level === 'error' ? CircleX : Info, note: `${one.line === null ? '' : `Line ${one.line}, `}${one.job}`,
                  to: places.to({ name: pull.head, path: change.path }, 'files', one.line ?? undefined),
                }))}
              />
            )}
            {folded ? <Act plain do={{ label: 'Show it again', does: () => setOpen((all) => new Set([...all, change.path])) }} />
              : (
                <Difference
                  node={node} change={change} before={state.base} after={state.head}
                  talks={[...(talks.get(`after ${change.path}`) ?? []), ...(talks.get(`before ${change.was ?? change.path}`) ?? [])]} onTalk={onTalk}
                  {...(onNew && { onNew: (side: Side, line: number) => onNew(side === 'before' ? { path: change.was ?? change.path, commit: state.base ?? '', line, count: 1, side: 'old' } : { path: change.path, commit: state.head, line, count: 1 }) })}
                />
              )}
          </Section>
        );
      })}
      {left > 0 && <Act do={{ label: `Show ${count(Math.min(left, SOME), 'more file')}`, does: () => setShown(shown + SOME) }} />}
      {data.files.length < data.total && <Text quiet>{`${data.total - data.files.length} more are not shown.`}</Text>}
    </>
  );
}
