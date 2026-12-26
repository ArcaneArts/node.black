// One thread: beside the channel where there is room, and a page of its own
// where there is not.

import { pathLinks, useAdmins, useLinks } from '@node-black/app';
import { type Entry, useClient } from '@node-black/client';
import { Act, type Acts, Compose, type ComposeHandle, Loading, Nothing, say, Text, Thread, type ThreadHandle } from '@node-black/ui';
import { Bell, BellOff, ChartNoAxesColumn } from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import * as doing from './doing.ts';
import { lineActs, type Line, numberAt, useLines, usePeople, useWhen } from './lines.tsx';
import type { Said } from './model.ts';
import { outboxOf } from './outbox.ts';
import { askPoll } from './polls.tsx';
import { useFolder, useLaters, useMark, useThread } from './talk.ts';

/** Why somebody cannot write, and the way to ask. */
export function Closed({ node }: { node: Entry }) {
  const client = useClient();
  const { admins } = useAdmins(node);
  return (
    <>
      <Text quiet>You can read this. Writing needs Write.</Text>
      <Act plain do={{ label: admins.length === 1 ? 'Ask' : 'Ask them', does: () => { client.do('ask_access', { ref: node.ref, level: 'write' }); } }} />
    </>
  );
}

/** The talk in a thread, and the bar to write in it. Its frame puts them where
 * they belong. */
export function useThreadPage(node: Entry, root: string, at: string | undefined): { talk: ReactNode; bar: ReactNode } {
  const client = useClient();
  const links = useLinks();
  const { ref } = node;
  const thread = useThread(ref, root);
  const laters = useLaters(ref, root);
  const when = useWhen();
  const lines = useLines(node, thread, laters, true);
  const { suggest } = usePeople(node);
  const into = useFolder(node);
  const { typing, tell, wrote } = doing.useTyping(ref, root);
  const reading = doing.useReading(ref, root);
  const draft = doing.useDraft(ref, root);
  const handle = useRef<ThreadHandle>(null);
  const bar = useRef<ComposeHandle>(null);
  const [editing, setEditing] = useState<Said | null>(null);
  doing.useBackInBar(bar, editing);
  const paths = useMemo(() => pathLinks(client, (words, by) => bar.current?.swap(words, by)), [client]);
  const [follows, setFollows] = useState<boolean | null>(null);

  // What is new since somebody was here last. It stays put while they read.
  const [mark, all] = [useMark(ref, root), useMark(ref, 'threads')];
  const [newFrom, setNewFrom] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    if (newFrom !== undefined || mark === undefined || all === undefined || thread.loading) return;
    const since = Math.max(mark ?? 0, all ?? 0);
    setNewFrom(mark === null ? null : (thread.said.find((one) => one.id !== root && one.n > since && one.from !== client.me)?.id ?? null));
  }, [newFrom, mark, all, thread.loading, thread.said, root, client.me]);

  const last = thread.said.at(-1);
  useEffect(() => { if (last) wrote(last.from); }, [last?.id, wrote]);
  const inIt = thread.root?.people.includes(client.me) ?? false;
  const on = follows ?? inIt;
  const acts = useMemo((): Acts<Line> => [
    ...lineActs(client, node, { onEdit: setEditing, links, ...when }), '-',
    {
      id: 'thread.follow', label: on ? 'Stop following' : 'Follow this thread', icon: on ? BellOff : Bell, fits: ({ id }) => id === root,
      does: ({ said }) => { setFollows(!on); if (said) doing.follow(client, ref, said, !on); },
    },
  ], [client, node, on, ref, root, links, when]);

  return {
    talk: thread.error ? <Nothing title="This thread is not here">It may have been deleted, or it is in a channel you cannot open.</Nothing>
      : thread.loading || newFrom === undefined ? <Loading />
      : (
        <Thread
          ref={handle} label="Thread" messages={lines} acts={acts} newFrom={newFrom ?? undefined} at={at} typing={typing} onOlder={thread.older}
          onRead={(id) => { const n = numberAt(lines, id, (one) => one.n); if (n) reading(n); }}
          {...(node.level !== null && { onReact: (line: Line, sign: string) => { if (line.said && !line.said.gone) doing.react(client, ref, line.said, sign, !line.reactions?.some((one) => one.sign === sign && one.who.includes(client.me))); } })}
        />
      ),
    bar: node.level === 'read' ? <Compose label="Reply" not={<Closed node={node} />} onSend={() => false} />
      : draft.start === null ? null
      : (
        <Compose
          ref={bar} key={editing ? `edit-${editing.id}` : 'reply'} label={editing ? 'Edit' : 'Reply'} suggest={{ '@': suggest }}
          {...(editing ? { start: editing.text, about: 'Editing', onNotAbout: () => setEditing(null) } : { start: draft.start, onText: (text) => { draft.keep(text); paths.look(text); }, onTyping: tell })}
          onUp={() => { const own = thread.said.findLast((one) => one.from === client.me && !one.gone && !one.brought && one.options.length === 0); if (own && !editing) setEditing(own); }}
          files={!editing} {...(!editing && { onLater: (text, files, sent) => when.when('Send later', (at) => { sent(); void outboxOf(client).later(ref, text, at, { thread: root }, files, into).then((it) => say(`Goes out ${when.moment(at)}`, it.undo), () => {}); }) })}
          tools={!editing && <Act quiet do={{ label: 'Ask everybody', icon: ChartNoAxesColumn, does: () => askPoll({ client, node, thread: root }) }} />}
          onSend={(text, files) => {
            if (editing) {
              if (text === '') return false;
              if (text !== editing.text) doing.edit(client, ref, editing, text);
              setEditing(null);
              return undefined;
            }
            outboxOf(client).send(ref, paths.finish(text), { thread: root }, files, into);
            handle.current?.goToEnd();
            return undefined;
          }}
        />
      ),
  };
}
