// One file of a repository, in one version of it. Code with its colors, Markdown
// as a page, pictures as pictures.

import { download, go, KeepHere, NodeComments, type NodeScreen, toRef, useLinks, useTalks, WhoHas } from '@node-black/app';
import { type Entry, refInto, useAsk, useClient } from '@node-black/client';
import { type Editor, TextEditor } from '@node-black/editor';
import { Act, type Acts, Ago, Canvas, Go, List, Loading, Nothing, Picture, Section, size, Text } from '@node-black/ui';
import { BookOpenText, Check, Code, Download, FileQuestion, FolderInput, History, Link2, MessageSquare, Pencil, Trash2 } from 'lucide-react';
import { type ComponentProps, type ReactNode, useEffect, useMemo, useState } from 'react';
import { type Branch, type Commit, linesOf, type Place, pathOf, useLook, whoIs } from './data.ts';
import { askMove, askRemove, askSave, type Changing, keepDraft, setDraft, useDraft } from './edit.tsx';
import { WhoWrote } from './lines.tsx';
import { Page } from './page.tsx';
import { usePlaces } from './places.ts';
import { isPage, isPicture } from './what.ts';

type Frame = Pick<ComponentProps<typeof NodeScreen>, 'acts' | 'room' | 'tools' | 'panel' | 'main'> & { body: ReactNode };

/** What the screen of a repository shows for a file, and null for a folder. It
 * is no screen of its own, so going from one to the other keeps what is around
 * them. */
export function useFile(node: Entry, place: Place, file: Entry | null, acts: Acts<Entry>, branches: readonly Branch[]): Frame | null {
  const client = useClient();
  const places = usePlaces(node);
  const links = useLinks();
  const [chose, setChose] = useState<{ ref: string; written: boolean } | null>(null);
  const [editor, setEditor] = useState<Editor | null>(null);
  const ref = file?.ref ?? node.ref;
  const name = file?.name ?? '';
  // A link to a line is about how the file is written.
  const written = chose?.ref === ref ? chose.written : places.line !== null;
  const draft = useDraft(ref);
  const edits = draft !== undefined && !place.fixed;
  // What is being changed is one version, whatever comes to the branch.
  const pinned = useAsk('read', edits ? { ref: refInto(node.ref, `${draft.seen}/${place.path}`) } : null).data;
  const asPage = isPage(name) && !written && !edits;
  const { data, error } = useAsk('read', file && !isPicture(name) && file.kind !== 'submodule' ? { ref } : null);
  const talks = useTalks(ref);
  useEffect(() => {
    const lines = linesOf(places.line);
    if (!editor || !lines) return;
    const { doc } = editor.view.state;
    const line = (n: number) => doc.line(Math.min(doc.lines, n));
    editor.goTo(lines[0]);
    editor.view.dispatch({ selection: { anchor: line(lines[0]).from, head: line(lines[1]).to } });
  }, [editor, places.line]);
  const tip = branches.find((one) => one.name === place.name)?.commit.id;
  const it: Changing = { client, node, places, place, branches, seen: draft?.seen ?? tip };
  const not = () => (place.fixed ? 'This version never changes' : node.level === 'read' ? 'Needs Write' : undefined);
  const more = useMemo((): Acts<Entry> => {
    if (!file) return acts;
    return [
      ...(editor ? [{
        id: 'repository.lines', label: 'Copy link to these lines', icon: Link2,
        does: () => {
          const { doc, selection: { main } } = editor.view.state;
          const [from, to] = [doc.lineAt(main.from).number, doc.lineAt(main.to).number];
          links.copy(`${toRef(refInto(node.ref, pathOf(place)))}?line=${from === to ? from : `${from}-${to}`}`);
        },
      }] : []),
      { id: 'repository.download', label: 'Download this file', icon: Download, does: () => save() },
      { id: 'repository.move', label: 'Rename or move this file', icon: FolderInput, not, does: () => askMove(it) },
      { id: 'repository.remove', label: 'Remove this file', icon: Trash2, not, does: () => askRemove(it) },
      '-',
      ...acts,
    ];
  }, [acts, editor, file, place.name, place.path, links, branches, places]);
  if (!file) return null;

  const save = () => download(client.wire.address({ ref }, { download: true }), name);
  const nothing = (title: string) => <Nothing icon={FileQuestion} title={title} act={{ label: 'Download', icon: Download, does: save }}>It opens in whatever your computer uses for it.</Nothing>;
  return {
    acts: more, room: asPage ? 'reading' : 'full',
    ...(edits ? {
      main: <Act main do={{ label: 'Save', icon: Check, does: () => { if (editor) askSave(it, textOf(editor), () => setDraft(ref, null)); } }} />,
    } : {}),
    tools: edits ? <Act do={{ label: 'Do not change it', does: () => setDraft(ref, null) }} /> : (
      <>
        {typeof data?.text === 'string' && <Act quiet do={{ label: 'Change this file', icon: Pencil, not, does: () => { if (tip) setDraft(ref, { seen: tip, text: null }); } }} />}
        {isPage(name) && <Act quiet do={written ? { label: 'Show it to read', icon: BookOpenText, does: () => setChose({ ref, written: false }) } : { label: 'Show how it is written', icon: Code, does: () => setChose({ ref, written: true }) }} />}
        <Act quiet do={{ label: 'History of this file', icon: History, does: () => go(places.to(place, 'history')) }} />
      </>
    ),
    panel: {
      name: 'Comments', icon: MessageSquare, count: talks.length,
      children: (
        <>
          <NodeComments node={node} about={ref} />
          {!edits && <WhoWrote node={node} place={place} editor={asPage ? null : editor} />}
          <Past node={node} place={place} />
          <KeepHere node={node} />
          <WhoHas node={node} />
          {file.bytes !== null && <Text quiet small>{size(file.bytes)}</Text>}
        </>
      ),
    },
    body: file.kind === 'submodule' ? <Nothing title="Another repository">This folder is kept in a repository of its own. Only a link to it is stored here.</Nothing>
      : isPicture(name) ? <Picture key={ref} src={client.wire.address({ ref })} name={name} />
      : error ? nothing('It cannot be shown here')
      : !data ? <Loading />
      : data.text === null ? nothing('No preview for this kind of file')
      : asPage ? <Page key={ref} node={node} place={place} text={data.text} />
      : (
        <Canvas reason="Code, with its colors and the numbers of its lines" label={name} tall>
          {edits ? pinned && <TextEditor key="changing" id={`${ref} ${draft.seen}`} file={draft.text ?? pinned.text ?? ''} show={{ kind: 'code', name }} focus onReady={setEditor} onChange={(one) => keepDraft(ref, textOf(one))} />
            : <TextEditor key="reading" id={ref} file={data.text} show={{ kind: 'code', name }} locked onReady={setEditor} />}
        </Canvas>
      ),
  };
}

/** Every byte that nobody touched stays as it was, such as how lines end. */
const textOf = (editor: Editor): string => new TextDecoder('utf-8', { ignoreBOM: true }).decode(editor.bytes);

/** The last few commits that changed a file. */
function Past({ node, place }: { node: Entry; place: Place }) {
  const places = usePlaces(node);
  const { data } = useLook<{ commits: { commit: Commit }[]; more: boolean }>(node.ref, 'history', { at: place.name, path: place.path, limit: 4 });
  if (!data || data.commits.length === 0) return null;
  return (
    <Section title="Changes" quiet {...(data.more && { act: <Go quiet to={places.to(place, 'history')}>See all</Go> })}>
      <List label="Changes" rows={data.commits.map(({ commit }) => ({ id: commit.id, name: commit.title || 'No message', face: whoIs(commit.author), note: <>{commit.author.name}, <Ago at={commit.committer.time} /></>, to: places.toCommit(commit.id) }))} />
    </Section>
  );
}
