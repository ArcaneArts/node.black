// The page of a log. It opens at the end and follows it, and only what is in
// sight is here, however long the file is.

import { type Entry, useClient } from '@node-black/client';
import { Act, Canvas, count, Dialog, Find, Form, Loading, Nothing, show, size as sizeOf, Strip, useClock, useWidth } from '@node-black/ui';
import { ArrowDown, ArrowDownToLine, ArrowUp, CaseSensitive, ChevronDown, ChevronUp, Clock, WrapText } from 'lucide-react';
import { type KeyboardEvent, type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import '../whole.css';
import './log.css';
import { whyNot } from '../reading.tsx';
import type { Viewing } from '../viewers.tsx';
import type { Row } from './lines.ts';
import { Log } from './log.ts';
import { took } from './said.ts';
import { sourceOf } from './source.ts';

/** Whether long lines wrap, on this device. A phone has no room for the rest. */
const WRAPS = 'nbk.log.wraps';
const kept = (): boolean | null => { try { const said = localStorage.getItem(WRAPS); return said === null ? null : said === 'yes'; } catch { return null; } };
const keep = (on: boolean) => { try { localStorage.setItem(WRAPS, on ? 'yes' : 'no'); } catch { /* a private window */ } };
/** What is left free at the end of a line. The stylesheet has it too. */
const END = 16;
/** A pause worth pointing out. */
const PAUSE = 10_000;

/** What a clock on the wall here shows at a moment, as if that were UTC. Most
 * logs only know the clock of the computer they were written on. */
function wall(at: number, timeZone: string): number {
  const parts = new Intl.DateTimeFormat('en-GB', { timeZone, year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric', hourCycle: 'h23' }).formatToParts(at);
  const it = Object.fromEntries(parts.map(({ type, value }) => [type, Number(value)]));
  return Date.UTC(it.year ?? 0, (it.month ?? 1) - 1, it.day ?? 1, it.hour ?? 0, it.minute ?? 0, it.second ?? 0);
}

function useLog(node: Entry, past: { rev: number } | undefined): Log {
  const client = useClient();
  // One that is moved or renamed stays open. Another version from before is
  // another log.
  const log = useMemo(() => new Log(sourceOf(client, node, past?.rev), { follows: true }), [client, node.ref, past?.rev]);
  useEffect(() => {
    void log.open();
    return () => log.close();
  }, [log]);
  const first = useRef(log);
  useEffect(() => {
    if (first.current === log && past === undefined) void log.update(sourceOf(client, node));
    first.current = log;
  }, [log, node.rev, node.bytes]);
  useSyncExternalStore(log.subscribe, () => log.seen);
  return log;
}

export default function LogPage({ node, past, not }: Viewing) {
  const log = useLog(node, past);
  const { about, changed, looking, sight, wrong } = log;
  const width = useWidth();
  const [wraps, setWraps] = useState(() => kept() ?? width === 'phone');
  const [words, setWords] = useState('');
  const [exact, setExact] = useState(false);
  const { timeZone, now } = useClock();
  const box = useRef<HTMLDivElement>(null);

  // Every letter would look through all of it again.
  useEffect(() => {
    const timer = setTimeout(() => log.search(words, exact), words === '' ? 0 : 250);
    return () => clearTimeout(timer);
  }, [log, words, exact]);
  const wrap = () => setWraps((was) => { keep(!was); return !was; });
  const field = () => box.current?.querySelector<HTMLInputElement>('input[type=search]');
  const step = (by: 1 | -1) => (looking && looking.words === words && looking.exact === exact && !looking.failed ? log.step(by) : log.search(words, exact));
  useEffect(() => {
    const press = (e: globalThis.KeyboardEvent) => {
      const mod = (e.metaKey || e.ctrlKey) && !e.altKey;
      const it = field();
      if (!it || document.querySelector('[role=dialog], [role=menu]')) return;
      // What a browser finds is only what is drawn. A second time asks the
      // browser.
      if (mod && e.key === 'f' && document.activeElement !== it) {
        it.focus();
        it.select();
      } else if (mod && e.key === 'g' && words) step(e.shiftKey ? 1 : -1);
      else return;
      e.preventDefault();
    };
    addEventListener('keydown', press);
    return () => removeEventListener('keydown', press);
  });

  const goToTime = () => show((close) => (
    <Dialog title="Go to a time" onClose={close}>
      <Form
        fields={[{ id: 'at', name: 'Time', holds: 'time', required: true }]} start={{ at: log.time ?? now() }} does="Go there" onCancel={close}
        onSave={async ({ at }) => {
          const wanted = Number(at);
          const here = wall(wanted, timeZone);
          const found = await log.goToTime((lacks, zoned) => (lacks === 'start' ? undefined : lacks === 'day' ? here % 86_400_000 : zoned ? wanted : here));
          if (!found) return { at: 'No line here says when it was written' };
          close();
        }}
      />
    </Dialog>
  ));

  if (wrong !== null && !log.opened && !(wrong instanceof Error && wrong.name === 'Unreachable')) return not(whyNot(wrong));
  if (log.opened && sight.size === 0 && about?.done) return <Nothing title="Nothing in it yet">What is written to it shows up here.</Nothing>;

  const chosen = log.chosen === null ? undefined : sight.rows.find((row) => row.line.at === log.chosen);
  const percent = about?.packed && !about.done ? Math.floor((about.packed.read / Math.max(1, about.packed.of)) * 100) : null;
  return (
    <Canvas reason="A log of any length, drawn only where it is in sight" label={node.name} tall>
      <div className="log fil-whole" ref={box}>
        {changed && (
          <Strip tone="attention" act={changed.waits ? { label: 'Show the new one', does: () => log.showNew() } : { label: 'OK', does: () => log.noted() }}>
            {changed.waits ? `The file was ${changed.what === 'cut' ? 'cut short' : 'replaced'}. This is the one before.` : changed.what === 'cut' ? 'The file was cut short, so this starts over.' : 'The file was replaced, and this is the new one.'}
          </Strip>
        )}
        {about?.wrong && <Strip tone="trouble">It is damaged after this. Everything before can be read.</Strip>}
        <div className="log-bar">
          <div className="log-find" onKeyDown={(e) => { if (e.key === 'Enter' && words) { step(e.shiftKey ? 1 : -1); e.preventDefault(); } }}>
            <Find label="Find in this log" value={words} onFind={setWords}>{looking && <Sum log={log} />}</Find>
          </div>
          {words !== '' && (
            <>
              <Act quiet do={{ label: 'The one before', icon: ChevronUp, does: () => step(-1) }} />
              <Act quiet do={{ label: 'The next one', icon: ChevronDown, does: () => step(1) }} />
              <Act quiet do={{ label: 'Match case', icon: CaseSensitive, on: () => exact, does: () => setExact(!exact) }} />
            </>
          )}
          <span className="log-gap" />
          {log.timed && <Act quiet do={{ label: 'Go to a time', icon: Clock, does: goToTime }} />}
          <Act quiet do={{ label: 'Wrap long lines', icon: WrapText, on: () => wraps, does: wrap }} />
          <Act quiet do={{ label: 'Go to the start', icon: ArrowUp, does: () => log.toStart() }} />
          {!past && <Act quiet do={{ label: 'Follow the end', icon: ArrowDownToLine, on: () => log.follows, does: () => log.follow(!log.follows) }} />}
        </div>
        <Rows log={log} name={node.name} wraps={wraps} />
        {!sight.atEnd && log.opened && <div className="log-end"><Act do={{ label: 'To the end', icon: ArrowDown, does: () => log.toEnd() }} /></div>}
        <div className="log-foot" role="status">
          {wrong !== null ? <small data-trouble>{wrong instanceof Error && wrong.name === 'Unreachable' ? 'The server cannot be reached. Trying again.' : 'A part of it could not be read.'}</small>
            : chosen ? <Chosen row={chosen} />
            : <small>{sizeOf(sight.size)}{percent !== null ? `, still unpacking, ${percent}%` : log.follows && !past ? ', following the end' : ''}</small>}
        </div>
      </div>
    </Canvas>
  );
}

// inside a canvas: how many lines were found
function Sum({ log: { looking } }: { log: Log }) {
  if (!looking) return null;
  const { hits, at, done, many, failed } = looking;
  const found = many ? `more than ${hits.length.toLocaleString('en')} lines` : count(hits.length, 'line');
  const where = at === null || hits.length === 0 ? found : `${(at + 1).toLocaleString('en')} of ${found}`;
  if (failed) return <span role="status">{hits.length > 0 ? `${found} so far. The rest could not be searched` : 'It could not be searched'}</span>;
  return <span role="status" data-looking={done < 1 || undefined}>{done < 1 ? `${hits.length > 0 ? `${where}, still ` : ''}looking, ${Math.floor(done * 100)}%` : hits.length === 0 ? 'Nothing found' : where}</span>;
}

// inside a canvas: what a chosen line says about its time
function Chosen({ row: { line, fold, after, level } }: { row: Row }) {
  const { timeZone } = useClock();
  const clock = useMemo(() => new Intl.DateTimeFormat(undefined, { timeZone, dateStyle: 'medium', timeStyle: 'medium' }), [timeZone]);
  const written = ({ text, when }: Row['line']) => when && text.slice(when.from, when.to);
  const said = [
    fold ? `${fold.times.toLocaleString('en')} times the same${fold.first.when && fold.last.when ? `, ${written(fold.first)} to ${written(fold.last)}` : ''}` : written(line),
    // Only a time that names its zone can be said on the clock of whoever reads.
    !fold && line.when?.zoned && `${clock.format(line.when.at)} here`,
    after !== undefined && `${took(after)} after the line before`,
    level === 'error' ? 'Error' : level === 'warn' ? 'Warning' : null,
  ].filter(Boolean);
  return <small>{said.length > 0 ? said.join(' · ') : 'This line does not say when it was written'}</small>;
}

// inside a canvas: the lines that are in sight
function Rows({ log, name, wraps }: { log: Log; name: string; wraps: boolean }) {
  const { sight, looking } = log;
  const scroller = useRef<HTMLDivElement>(null);
  const rows = useRef<HTMLDivElement>(null);
  const letter = useRef<HTMLSpanElement>(null);
  const side = useRef<HTMLSpanElement>(null);
  /** The width of a letter, and of what stands in front of a line. */
  const [[wide, before], setWide] = useState<readonly [number, number]>([8, 69]);

  useLayoutEffect(() => {
    const it = scroller.current;
    if (!it) return;
    const fit = () => {
      const each = (letter.current?.getBoundingClientRect().width ?? 800) / 100 || 8;
      const gutter = side.current ? side.current.offsetWidth + Number.parseFloat(getComputedStyle(side.current).marginRight) : 69;
      setWide([each, gutter]);
      log.fit(it.clientHeight, wraps ? Math.max(8, Math.floor((it.clientWidth - gutter - END) / each)) : 0);
    };
    fit();
    const watch = new ResizeObserver(fit);
    watch.observe(it);
    return () => watch.disconnect();
  }, [log, wraps]);

  const { first, end } = sight.drawn();
  log.drew = { first, end };
  // After the page is as high as it should be, and before anybody sees it.
  useLayoutEffect(() => {
    const it = scroller.current;
    if (!it) return;
    if (log.moved) {
      log.moved = false;
      if (Math.abs(it.scrollTop - sight.scrolled) >= 1) it.scrollTop = sight.scrolled;
    }
    if (sight.letters > 0 && rows.current) log.measure([...rows.current.children].map((row) => [Number((row as HTMLElement).dataset.at), (row as HTMLElement).offsetHeight]));
  });

  const find = useMemo(() => {
    if (!looking) return null;
    return new RegExp(looking.words.replace(/[.*+?^${}()|[\]\\/-]/g, (sign) => `\\u{${sign.charCodeAt(0).toString(16)}}`), looking.exact ? 'gu' : 'giu');
  }, [looking?.words, looking?.exact]);
  const hit = looking && looking.at !== null ? looking.hits[looking.at] : undefined;
  const shown = sight.rows.slice(first, end);
  const longest = wraps ? 0 : Math.max(0, ...shown.map((row) => row.line.text.length));
  const width = useRef(0);
  // It only gets wider, or it would jump to the side while somebody scrolls.
  width.current = wraps ? 0 : Math.max(width.current, longest);

  const keys = (e: KeyboardEvent) => {
    if (e.target !== e.currentTarget || e.altKey) return;
    if (e.key === 'End' || (e.metaKey && e.key === 'ArrowDown')) log.toEnd();
    else if (e.key === 'Home' || (e.metaKey && e.key === 'ArrowUp')) log.toStart();
    else return;
    e.preventDefault();
  };
  return (
    <div
      ref={scroller} className="log-scroll" role="log" aria-live="off" aria-label={name} tabIndex={0} data-wraps={wraps || undefined} onKeyDown={keys}
      onScroll={(e) => log.scroll(e.currentTarget.scrollTop)} onTouchStart={() => log.hold(true)} onTouchEnd={() => log.hold(false)} onTouchCancel={() => log.hold(false)}
    >
      <span ref={letter} className="log-letter" aria-hidden>{'0'.repeat(100)}</span>
      <span ref={side} className="log-side log-letter" aria-hidden />
      {!log.opened && <div className="log-wait"><Loading as="page" /></div>}
      <div className="log-all" style={{ height: sight.all, ...(width.current > 0 && { width: width.current * wide + before + END }) }}>
        <div className="log-rows" ref={rows} style={{ top: sight.topOf(first) }}>
          {shown.map((row, i) => (
            <Line
              key={row.line.at} row={row} chosen={log.chosen === row.line.at} find={find} hit={hit !== undefined && hit >= row.line.at && hit < row.line.end}
              onChoose={() => log.choose(row.line.at)} onFold={() => log.fold(first + i)} onWhole={() => void log.whole(row.line)}
            />
          ))}
        </div>
      </div>
    </div>
  );
}

// inside a canvas: one line
function Line({ row: { line, level, fold, after }, chosen, find, hit, onChoose, onFold, onWhole }: {
  row: Row;
  chosen: boolean;
  /** The words somebody looks for. */
  find: RegExp | null;
  /** The one they are at. */
  hit: boolean;
  onChoose: () => void;
  onFold: () => void;
  onWhole: () => void;
}) {
  return (
    <div className="log-row" data-at={line.at} data-level={level} data-chosen={chosen || undefined} data-hit={hit || undefined} onClick={() => { if (!getSelection()?.toString()) onChoose(); }}>
      <span className="log-side">
        {fold ? (
          <button
            type="button" aria-expanded={fold.open} title={fold.open ? 'Show them as one' : 'Show all of them'} aria-label={`${fold.times.toLocaleString('en')} times the same. ${fold.open ? 'Show them as one' : 'Show all of them'}`}
            onClick={(e) => { e.stopPropagation(); onFold(); }}
          >×{fold.times.toLocaleString('en')}</button>
        ) : after !== undefined && after >= PAUSE && !line.goes ? <small title={`${took(after)} after the line before`}>+{took(after)}</small> : null}
      </span>
      <span className="log-text">{partsOf(line, find)}{line.cut && <button type="button" onClick={(e) => { e.stopPropagation(); onWhole(); }}>more …</button>}</span>
    </div>
  );
}

// inside a canvas: a line with its time, its level and the words that were found
function partsOf({ text, when, said }: Row['line'], find: RegExp | null): ReactNode {
  const marks: { from: number; to: number; as: 'when' | 'said' | 'found' }[] = [];
  if (when) marks.push({ from: when.from, to: when.to, as: 'when' });
  if (said?.from !== undefined && said.to !== undefined) marks.push({ from: said.from, to: said.to, as: 'said' });
  if (find) for (const one of text.matchAll(find)) marks.push({ from: one.index, to: one.index + one[0].length, as: 'found' });
  if (marks.length === 0) return text || '\u200b';
  const cuts = [...new Set([0, text.length, ...marks.flatMap(({ from, to }) => [from, to])])].filter((at) => at <= text.length).sort((a, b) => a - b);
  return cuts.slice(0, -1).map((from, i) => {
    const part = text.slice(from, cuts[i + 1]);
    const on = marks.filter((one) => one.from <= from && from < one.to).map((one) => one.as);
    if (on.length === 0) return part;
    const kind = on.includes('said') ? 'said' : on.includes('when') ? 'when' : undefined;
    return on.includes('found') ? <mark key={from} data-kind={kind}>{part}</mark> : <span key={from} data-kind={kind}>{part}</span>;
  });
}
