import { MessageSquarePlus } from 'lucide-react';
import { type ReactNode, type RefObject, useEffect, useRef, useState } from 'react';
import { user } from '../../data/people.ts';
import { Face } from '../../shared/marks.tsx';
import { useMedia } from '../../shared/media.ts';
import type { Place, Thread } from './data.ts';
import { changes, type Line, plain } from './diff.ts';

/** What Claude is adding to the brief while you look. */
const TYPING = '3. Who has the key when the office is closed?';

/** A page of Markdown or code, with the comments on it. */
export function Page({ text, before, code = false, threads = [], chosen = null, draft, live, onChoose, onQuote }: {
  text: string;
  /** What it said one version earlier. Given only while looking back. */
  before?: string | undefined;
  code?: boolean;
  threads?: Thread[];
  chosen?: string | null;
  /** The words a comment being written is about. */
  draft?: Place | null;
  /** Who is typing at the end of it. */
  live?: string | undefined;
  onChoose?: (id: string) => void;
  /** Missing when this person cannot comment. */
  onQuote?: ((quote: string, line: string) => void) | undefined;
}) {
  const page = useRef<HTMLDivElement>(null);
  const lines = before === undefined ? plain(text) : changes(before, text);
  const typed = useTyping(live !== undefined);
  if (text.trim() === '') return <div className="file-page"><p className="muted">Nothing is written here yet.</p></div>;
  if (code) return <div className="file-page file-code"><pre>{text}</pre></div>;

  // Each comment marks one line, even if its words are on several.
  const quoted: Quoted[] = [...threads.map(({ id, place, remarks }) => ({ id, place, who: remarks[0]?.who })), { id: 'draft', place: draft, who: undefined }]
    .flatMap(({ id, place, who }) => {
      if (!place || !('quote' in place)) return [];
      const { quote } = place;
      const same = lines.findIndex((one) => one.text === place.line);
      const at = same >= 0 ? same : lines.findIndex((one) => one.text.includes(quote));
      return at < 0 ? [] : [{ id, quote, who, at }];
    });
  const blocks: ReactNode[] = [];
  let fence: string[] | null = null;
  lines.forEach((line, i) => {
    if (line.text.startsWith('```')) {
      if (fence) blocks.push(<pre key={i}>{fence.join('\n')}</pre>);
      fence = fence ? null : [];
    } else if (fence) fence.push(line.text);
    else blocks.push(<Block key={i} line={line} quoted={quoted.filter((one) => one.at === i)} chosen={draft ? 'draft' : chosen} onChoose={onChoose} />);
  });
  return (
    <div className="file-page" ref={page}>
      {blocks}
      {live !== undefined && (
        <p className="number">
          <span className="point">3.</span>
          {typed.slice(3)}
          <span className="file-caret" data-caret>
            <i>{user(live).name}</i>
          </span>
        </p>
      )}
      {onQuote && <Quoting page={page} onQuote={onQuote} />}
    </div>
  );
}

const SHAPES = [
  { starts: /^# /, tag: 'h2', name: 'title' },
  { starts: /^## /, tag: 'h3', name: 'part' },
  { starts: /^- /, tag: 'p', name: 'bullet' },
  { starts: /^\d+\. /, tag: 'p', name: 'number' },
] as const;

interface Quoted {
  id: string;
  quote: string;
  who: string | undefined;
  /** Which line. */
  at: number;
}

function Block({ line, quoted, chosen, onChoose }: { line: Line; quoted: Quoted[]; chosen: string | null; onChoose: ((id: string) => void) | undefined }) {
  const shape = SHAPES.find((one) => one.starts.test(line.text));
  const skip = shape ? (shape.starts.exec(line.text)?.[0].length ?? 0) : 0;
  const Tag = shape?.tag ?? 'p';
  const quotes = quoted.flatMap(({ id, who, quote }) => {
    const from = line.text.indexOf(quote);
    return from < 0 ? [] : [{ id, who, from, to: from + quote.length }];
  });
  const cuts = new Set([skip, line.text.length]);
  for (const [from, to] of line.fresh) cuts.add(Math.max(skip, from)).add(Math.max(skip, to));
  for (const { from, to } of quotes) cuts.add(from).add(to);
  for (const { at } of line.cut) cuts.add(Math.max(skip, at));
  const edges = [...cuts].sort((a, b) => a - b);

  const parts: ReactNode[] = [];
  edges.forEach((from, i) => {
    for (const one of line.cut) if (Math.max(skip, one.at) === from) parts.push(from > skip ? ' ' : '', <del key={`cut${from}`}>{one.text.trim()}</del>, from > skip ? '' : ' ');
    const to = edges[i + 1];
    if (to === undefined) return;
    const text = line.text.slice(from, to);
    const quote = quotes.find((one) => one.from <= from && one.to >= to);
    if (quote) {
      const { id } = quote;
      if (id === 'draft') parts.push(<mark key={from} className="file-quote" data-on>{text}</mark>);
      else parts.push(
        <mark
          key={from}
          className="file-quote"
          data-thread={id}
          data-on={chosen === id || undefined}
          role="button"
          tabIndex={0}
          aria-label={`${text}. Read the comment`}
          onClick={() => getSelection()?.isCollapsed !== false && onChoose?.(id)}
          onKeyDown={(e) => {
            if (e.key !== 'Enter' && e.key !== ' ') return;
            e.preventDefault();
            onChoose?.(id);
          }}
        >
          {text}
        </mark>,
      );
    } else if (line.fresh.some(([a, b]) => a <= from && b >= to)) parts.push(<ins key={from}>{text}</ins>);
    else parts.push(text);
  });
  return (
    <Tag className={`${shape?.name ?? 'words'}${line.gone ? ' gone' : ''}`} data-line={line.text}>
      {shape?.name === 'number' && <span className="point">{line.text.slice(0, skip).trim()}</span>}
      {parts}
      {quotes.map(({ id, who }) => who && (
        <button key={id} type="button" className="file-beside" data-on={chosen === id || undefined} tabIndex={-1} aria-hidden onClick={() => onChoose?.(id)}>
          <Face id={who} size={22} />
        </button>
      ))}
    </Tag>
  );
}

/** Types it out slowly, or shows it half done when things should not move. */
function useTyping(on: boolean): string {
  const calm = useMedia('(prefers-reduced-motion: reduce)');
  const [length, setLength] = useState(Math.round(TYPING.length * 0.6));
  useEffect(() => {
    if (!on || calm || length >= TYPING.length) return;
    const timer = setTimeout(() => setLength(length + 1), TYPING[length] === ' ' ? 240 : 120);
    return () => clearTimeout(timer);
  }, [on, calm, length]);
  return TYPING.slice(0, length);
}

/** Offers to comment on whatever is selected. */
function Quoting({ page, onQuote }: { page: RefObject<HTMLDivElement | null>; onQuote: (quote: string, line: string) => void }) {
  const [found, setFound] = useState<{ quote: string; line: string; x: number; y: number } | null>(null);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = () => {
      const chosen = getSelection();
      const range = chosen && chosen.rangeCount > 0 && !chosen.isCollapsed ? chosen.getRangeAt(0) : null;
      const quote = chosen?.toString().split('\n').find((line) => line.trim())?.trim() ?? '';
      if (!range || !quote || !page.current?.contains(range.commonAncestorContainer)) return setFound(null);
      const box = [...range.getClientRects()].at(-1);
      const start = range.startContainer instanceof Element ? range.startContainer : range.startContainer.parentElement;
      const line = start?.closest('[data-line]')?.getAttribute('data-line') ?? '';
      if (box) setFound({ quote, line, x: Math.min(innerWidth - 130, box.right), y: box.bottom + 8 });
    };
    const later = () => {
      clearTimeout(timer);
      timer = setTimeout(look, 160);
    };
    const gone = () => setFound(null);
    document.addEventListener('selectionchange', later);
    addEventListener('scroll', gone, true);
    return () => {
      clearTimeout(timer);
      document.removeEventListener('selectionchange', later);
      removeEventListener('scroll', gone, true);
    };
  }, [page]);
  if (!found) return null;
  return (
    <button
      type="button"
      className="file-quoting glass"
      style={{ left: found.x, top: found.y }}
      onPointerDown={(e) => e.preventDefault()}
      onClick={() => {
        onQuote(found.quote, found.line);
        getSelection()?.removeAllRanges();
        setFound(null);
      }}
    >
      <MessageSquarePlus size={16} />Comment
    </button>
  );
}
