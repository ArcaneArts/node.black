// The page of a text: people read it, type in it right where they read it, and
// comment on words. Its history is at the bottom. A file, a note and anything
// else that is one text use it.

import { type Entry, type Thread, useGoing } from '@node-black/client';
import { type Editor, EditorBar, type Quote } from '@node-black/editor';
import { wordsIn } from '@node-black/editor/small';
import { type Acts, Canvas, type ComposeHandle, History, size, Status, type Talk, Text } from '@node-black/ui';
import { MessageSquare } from 'lucide-react';
import { type ComponentType, type ReactNode, useMemo, useRef, useState } from 'react';
import { Within } from '../embed/embed.tsx';
import { useFoundAt } from '../find/place.ts';
import { KeepHere, Lately, NodeComments, NodeScreen, remarkOf, useThreads, WhoHas } from '../node-screen.tsx';
import { useRoute } from '../route.ts';
import { useVersions } from './use-versions.ts';
import { type Drawing, type Saving, type TextKind, Words } from './words.tsx';

export interface TextPageProps {
  node: Entry;
  what: TextKind;
  /** What it is called at the end of the panel, such as `Document`. */
  called?: string;
  title?: string;
  back?: { to: string; name: string };
  main?: ReactNode;
  tools?: ReactNode;
  acts?: Acts<Entry>;
  strip?: ReactNode;
  /** More for the panel, below the comments. */
  beside?: ReactNode;
  /** Puts the cursor in the text. */
  focus?: boolean;
  /** Once the text is there, and after every change. `typed` is whether somebody
   * made it here. */
  onText?: (text: string, typed: boolean) => void;
  /** The editor, once it has the text, and null when it is gone. */
  onReady?: (editor: Editor | null) => void;
  /** What to draw in place of the letters. The editor stays behind it. */
  drawn?: ComponentType<Drawing> | undefined;
}

/** The mark on the words that a search found. Nobody said anything about them. */
const FOUND = 'found';

/** What a comment on words is about, as the core found it. */
interface About {
  quote: string;
  words: string;
  at: { from: number; to: number } | null;
  from: number | undefined;
}
function aboutOf({ passage, place }: Thread): About | null {
  const { quote, words, from } = (typeof place === 'object' && place !== null ? place : {}) as { quote?: unknown; words?: unknown; from?: unknown };
  const said = passage?.quote ?? (typeof quote === 'string' ? quote : null);
  if (!said) return null;
  return { quote: said, words: typeof words === 'string' ? words : wordsIn(said), at: passage?.at ?? null, from: typeof from === 'number' ? from : undefined };
}

export function TextPage({ node, what, called, title, back, main, tools, acts, strip, beside, focus, onText, onReady, drawn }: TextPageProps) {
  const { online } = useGoing();
  const { query } = useRoute();
  const can = node.rev !== null && !node.trashed && (node.level === 'write' || node.level === 'admin');
  const { versions, index, past, before, loading, show, bringBack } = useVersions(node);

  const items = useThreads(node.ref);
  const threads = useMemo(() => items.map((one) => ({ one, about: aboutOf(one) })), [items]);
  const [chosen, setChosen] = useState<string | null>(query.get('comment'));
  const [quote, setQuote] = useState<Quote | null>(null);
  const [open, setOpen] = useState<boolean | undefined>(query.has('comment') || undefined);
  const composer = useRef<ComposeHandle>(null);
  const talks = useMemo(() => threads.flatMap(({ one, about }): Talk[] => {
    const [first, ...rest] = one.remarks.map(remarkOf);
    return first ? [{ id: one.id, remarks: [first, ...rest], quote: about?.words }] : [];
  }), [threads]);
  /** The words to mark. Without a passage it is not known where they are, and the
   * page looks for them. */
  const found = useFoundAt();
  const marks = useMemo(() => [...(found ? [{ id: FOUND, who: '', quote: found.words, at: 'look' as const, from: found.near }] : []), ...threads.flatMap(({ one, about }) => (about ? [{ id: one.id, who: one.remarks[0]?.who.user?.name ?? '', quote: about.quote, at: one.passage ? about.at : 'look' as const, from: about.from ?? 0 }] : []))], [threads, found?.words, found?.near]);
  const choose = (id: string | null) => {
    setChosen(id);
    if (id) setOpen(true);
  };
  const ask = (it: Quote) => {
    setQuote(it);
    setChosen(null);
    setOpen(true);
    setTimeout(() => composer.current?.focus(), 60);
  };

  const [saving, setSaving] = useState<Saving>('saved');
  const [editor, setEditor] = useState<Editor | null>(null);
  return (
    <NodeScreen
      node={node} room={what === 'page' || what === 'rich' ? 'reading' : 'full'}
      {...(title !== undefined && { title })} {...(back && { back })} {...(main !== undefined && { main })} {...(tools !== undefined && { tools })} {...(acts && { acts })} {...(strip !== undefined && { strip })}
      foot={(versions.length > 0 || (editor && !drawn)) && (
        <>
          {editor && !past && !drawn && <Canvas reason="The buttons of the editor" label="Looks"><EditorBar editor={editor} /></Canvas>}
          {versions.length > 0 && (
            <History
              versions={versions} at={index} onAt={show} onBring={bringBack} not={can ? undefined : 'Needs Write'} offline={!online}
              {...(saving !== 'saved' && !past && { end: <Status live={saving === 'stuck' ? { tone: 'trouble', text: 'Not saved' } : !online ? { tone: 'attention', text: 'Waiting to send' } : { tone: 'quiet', text: 'Saving' }} /> })}
            />
          )}
        </>
      )}
      panel={node.facts.no_comments === true ? null : {
        name: 'Comments', icon: MessageSquare, narrow: 'foot', count: talks.length, onOpen: setOpen, ...(open !== undefined && { open }),
        children: (
          <>
            <NodeComments
              node={node} talks={talks} chosen={chosen} onChoose={choose} ref={composer}
              place={quote && { value: { quote: quote.quote, from: quote.from, words: quote.words }, shown: quote.words, onNot: () => setQuote(null) }}
              onWritten={() => { setQuote(null); setChosen(null); }}
            />
            {beside}
            <Lately node={node} most={4} />
            <KeepHere node={node} />
            <WhoHas node={node} />
            {called && <Text quiet small>{called}{node.bytes !== null && `, ${size(node.bytes)}`}</Text>}
          </>
        ),
      }}
    >
      <Within of={node.ref}>
        <Words
          key={node.ref} node={node} what={what} can={can} past={past} before={before} onSaving={setSaving} onEditor={setEditor}
          // The page goes to these words. The history at the bottom takes some of its
          // height, so not before that is there.
          marks={marks} chosen={loading ? null : chosen ?? (found && FOUND)} onTalk={(id) => (id === FOUND ? found?.done() : choose(chosen === id ? null : id))} {...(can && { onQuote: ask })}
          {...(focus !== undefined && { focus })} {...(onText && { onText })} {...(onReady && { onReady })} Drawn={drawn}
        />
      </Within>
    </NodeScreen>
  );
}
