// One file of a repository, in one version of it. Code with its colors, Markdown
// as a page, pictures as pictures.

import { download, go, KeepHere, NodeComments, NodeScreen, toRef, useLinks, useTalks, WhoHas } from '@node-black/app';
import { type Entry, type Part, refInto, useAsk, useClient } from '@node-black/client';
import { type Editor, TextEditor } from '@node-black/editor';
import { Act, type Acts, Ago, Canvas, Go, List, Loading, Nothing, Picture, Section, size, Text } from '@node-black/ui';
import { BookOpenText, Code, Download, FileQuestion, History, Link2, MessageSquare } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { type Commit, linesOf, type Place, pathOf, useLook, whoIs } from './data.ts';
import { Page } from './page.tsx';
import { usePlaces } from './places.ts';
import { isPage, isPicture } from './what.ts';

export function File({ node, at, place, file, acts }: { node: Entry; at: Part; place: Place; file: Entry; acts: Acts<Entry> }) {
  const client = useClient();
  const places = usePlaces(node);
  const links = useLinks();
  const [written, setWritten] = useState(places.line !== null);
  const [editor, setEditor] = useState<Editor | null>(null);
  const picture = isPicture(file.name);
  const { data, error } = useAsk('read', picture ? null : { ref: file.ref });
  const text = data?.text;
  const page = isPage(file.name) && !written;
  const lines = linesOf(places.line);
  useEffect(() => {
    if (!editor || !lines) return;
    // Both ends are marked, so it is clear which lines somebody meant.
    const { doc } = editor.view.state;
    const line = (n: number) => doc.line(Math.min(doc.lines, n));
    editor.goTo(lines[0]);
    editor.view.dispatch({ selection: { anchor: line(lines[0]).from, head: line(lines[1]).to } });
  }, [editor, places.line]);

  const talks = useTalks(file.ref);
  const more = useMemo((): Acts<Entry> => [
    ...(editor ? [{
      id: 'repository.lines', label: 'Copy link to these lines', icon: Link2,
      does: () => {
        const { doc, selection: { main } } = editor.view.state;
        const [from, to] = [doc.lineAt(main.from).number, doc.lineAt(main.to).number];
        links.copy(`${toRef(refInto(node.ref, pathOf(place)))}?line=${from === to ? from : `${from}-${to}`}`);
      },
    }] : []),
    { id: 'repository.download', label: 'Download this file', icon: Download, does: () => download(client.wire.address({ ref: file.ref }, { download: true }), file.name) },
    '-',
    ...acts,
  ], [acts, editor, file.ref, place.name, place.path, links]);

  const nothing = (title: string) => <Nothing icon={FileQuestion} title={title} act={{ label: 'Download', icon: Download, does: () => download(client.wire.address({ ref: file.ref }, { download: true }), file.name) }}>It opens in whatever your computer uses for it.</Nothing>;
  return (
    <NodeScreen
      node={node} at={at} acts={more} room={page ? 'reading' : 'full'}
      tools={(
        <>
          {isPage(file.name) && <Act quiet do={written ? { label: 'Show it to read', icon: BookOpenText, does: () => setWritten(false) } : { label: 'Show how it is written', icon: Code, does: () => setWritten(true) }} />}
          <Act quiet do={{ label: 'History of this file', icon: History, does: () => go(places.to(place, 'history')) }} />
        </>
      )}
      panel={{
        name: 'Comments', icon: MessageSquare, count: talks.length,
        children: (
          <>
            <NodeComments node={node} about={file.ref} />
            <Past node={node} place={place} />
            <KeepHere node={node} />
            <WhoHas node={node} />
            {file.bytes !== null && <Text quiet small>{size(file.bytes)}</Text>}
          </>
        ),
      }}
    >
      {file.kind === 'submodule' ? <Nothing title="Another repository">This folder is kept in a repository of its own. Only a link to it is stored here.</Nothing>
        : picture ? <Picture key={file.ref} src={client.wire.address({ ref: file.ref })} name={file.name} />
        : error ? nothing('It cannot be shown here')
        : !data ? <Loading />
        : typeof text !== 'string' ? nothing('No preview for this kind of file')
        : page ? <Page node={node} place={place} text={text} />
        : (
          <Canvas reason="Code, with its colors and the numbers of its lines" label={file.name} tall>
            <TextEditor id={file.ref} file={text} show={{ kind: 'code', name: file.name }} locked onReady={setEditor} />
          </Canvas>
        )}
    </NodeScreen>
  );
}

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
