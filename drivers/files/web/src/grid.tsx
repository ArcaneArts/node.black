// A table as rows and columns: a CSV, or the sheets of Excel and OpenDocument.
// The server gives a hundred rows at a time, and only what is in view is drawn,
// so a million rows open as fast as ten.

import { type Entry, useAsk, useAskAll } from '@node-black/client';
import { Canvas, count, Loading, Tabs } from '@node-black/ui';
import { type KeyboardEvent, type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import './grid.css';
import './whole.css';
import { whyNot } from './reading.tsx';
import { type Column, columnsIn, columnsOf, HIGH, PAGE, rowsIn, scrollFor, type Sheet, sheetOf } from './sheet.ts';

export function Grid({ node, not }: {
  node: Entry;
  /** What to show if it cannot be shown as a table. */
  not: (why: string) => ReactNode;
}) {
  const [at, setAt] = useState(0);
  const { data, error } = useAsk('read', { ref: `${node.ref}/table/${at}/0` });
  const sheet = useMemo(() => sheetOf(data?.text), [data?.text]);
  // The names stay while the next sheet is on its way.
  const names = useRef<string[]>([]);
  if (sheet) names.current = sheet.sheets;
  if (error) return not(whyNot(error));
  if (data && !sheet) return not('It cannot be shown here.');
  if (!sheet && names.current.length < 2) return <Loading />;
  return (
    <Canvas reason="A table, drawn only where it is in view" label={node.name} tall>
      <div className="grd fil-whole">
        {!sheet ? <div className="grd-scroll"><Loading /></div> : <Cells key={at} node={node} at={at} sheet={sheet} />}
        {names.current.length > 1 && (
          <div className="grd-tabs">
            <Tabs label="Sheets" tabs={names.current.map((name, i) => ({ id: String(i), name }))} at={String(at)} onGo={(to) => setAt(Number(to))} />
          </div>
        )}
      </div>
    </Canvas>
  );
}

interface Spot {
  row: number;
  column: number;
}

// inside a canvas: the cells of one sheet
function Cells({ node, at, sheet }: { node: Entry; at: number; sheet: Sheet }) {
  const box = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, left: 0, high: 600, wide: 900 });
  const [chosen, setChosen] = useState<Spot | null>(null);
  const columns = useMemo(() => columnsOf(sheet), [sheet]);
  /** Rows of the file that stand above the first one here. */
  const above = sheet.head ? 1 : 0;
  const total = sheet.total - above;

  const look = () => {
    const it = box.current;
    if (it) setView({ top: it.scrollTop, left: it.scrollLeft, high: it.clientHeight, wide: it.clientWidth });
  };
  useLayoutEffect(() => {
    look();
    const watch = new ResizeObserver(look);
    if (box.current) watch.observe(box.current);
    return () => watch.disconnect();
  }, []);

  const gutter = String(sheet.total).length * 8 + 24;
  const { first, end, top, height } = rowsIn(total, view.top, Math.max(HIGH, view.high - HIGH));
  const [from, to] = columnsIn(columns, view.left, view.wide);
  const rowOf = useRowsOf(node, at, sheet, first + above, end + above);
  const width = gutter + (columns.at(-1)?.left ?? 0) + (columns.at(-1)?.width ?? 0);

  const go = ({ row, column }: Spot) => {
    const next = { row: Math.max(0, Math.min(row, total - 1)), column: Math.max(0, Math.min(column, columns.length - 1)) };
    setChosen(next);
    const it = box.current;
    const one = columns[next.column];
    if (!it || !one) return;
    it.scrollTop = scrollFor(total, next.row, it.scrollTop, it.clientHeight - HIGH);
    if (one.left < it.scrollLeft) it.scrollLeft = one.left;
    else if (one.left + one.width + gutter > it.scrollLeft + it.clientWidth) it.scrollLeft = one.left + one.width + gutter - it.clientWidth;
  };
  const keys = (e: KeyboardEvent) => {
    if (e.key === 'Escape' && chosen) {
      setChosen(null);
      e.stopPropagation();
      return;
    }
    const page = Math.max(1, Math.floor(view.high / HIGH) - 2);
    const whole = e.metaKey || e.ctrlKey;
    if (whole && e.key === 'c' && chosen && !getSelection()?.toString()) {
      navigator.clipboard?.writeText(rowOf(chosen.row + above)?.[chosen.column] ?? '').catch(() => {});
      return;
    }
    const { row, column } = chosen ?? { row: first, column: from };
    const next = {
      ArrowDown: { row: whole ? total - 1 : row + 1, column }, ArrowUp: { row: whole ? 0 : row - 1, column },
      ArrowRight: { row, column: whole ? columns.length - 1 : column + 1 }, ArrowLeft: { row, column: whole ? 0 : column - 1 },
      PageDown: { row: row + page, column }, PageUp: { row: row - page, column },
      Home: { row: whole ? 0 : row, column: 0 }, End: { row: whole ? total - 1 : row, column: columns.length - 1 },
    }[e.key];
    if (!next || e.altKey) return;
    e.preventDefault();
    go(chosen ? next : { row, column });
  };

  const seen = columns.slice(from, to);
  const line = (cells: readonly string[] | undefined, row: number) => seen.map((one, i) => (
    <Cell key={one.letters} id={row === chosen?.row && from + i === chosen.column ? 'grd-chosen' : undefined} column={one} at={from + i} text={cells?.[from + i] ?? ''} onPick={() => setChosen({ row, column: from + i })} />
  ));
  const gap = <span aria-hidden style={{ flex: 'none', width: seen[0]?.left ?? 0 }} />;
  const here = chosen && columns[chosen.column];
  return (
    <>
      <div
        ref={box} className="grd-scroll" role="grid" tabIndex={0} aria-label={node.name} aria-rowcount={sheet.total} aria-colcount={sheet.columns}
        aria-activedescendant={chosen ? 'grd-chosen' : undefined} onScroll={look} onKeyDown={keys}
      >
        <div className="grd-all" style={{ width }}>
          <div className="grd-line grd-head" role="row" aria-rowindex={1}>
            <span className="grd-no" style={{ width: gutter }} />{gap}
            {seen.map((one, i) => <span key={one.letters} className="grd-cell" role="columnheader" aria-colindex={from + i + 1} data-numbers={one.numbers || undefined} style={{ width: one.width }} title={one.name || undefined}>{one.name || one.letters}</span>)}
          </div>
          <div className="grd-body" role="rowgroup" style={{ height }}>
            {Array.from({ length: Math.max(0, end - first) }, (_, i) => first + i).map((row) => (
              <div key={row} className="grd-line" role="row" aria-rowindex={row + above + 1} data-even={row % 2 === 1 || undefined} style={{ top: HIGH + top + (row - first) * HIGH, width }}>
                <span className="grd-no" style={{ width: gutter }}>{(row + above + 1).toLocaleString('en')}</span>{gap}
                {line(rowOf(row + above), row)}
              </div>
            ))}
          </div>
        </div>
      </div>
      <div className="grd-foot">
        {chosen && here ? (
          <>
            <b title={here.name || undefined}>{here.letters}{chosen.row + above + 1}{here.name && ` ${here.name}`}</b>
            <p>{rowOf(chosen.row + above)?.[chosen.column] ?? ''}</p>
          </>
        ) : <small>{count(total, 'row')}, {count(sheet.columns, 'column')}{sheet.cut && '. The rest is too much to show here'}</small>}
      </div>
    </>
  );
}

// inside a canvas: one cell
function Cell({ id, column, at, text, onPick }: { id: string | undefined; column: Column; at: number; text: string; onPick: () => void }) {
  return (
    <span id={id} className="grd-cell" role="gridcell" aria-selected={id !== undefined} aria-colindex={at + 1} data-numbers={column.numbers || undefined} style={{ width: column.width }} onClick={onPick}>
      {text.includes('\n') ? `${text.split('\n', 1)[0]} …` : text}
    </span>
  );
}

/** The rows from one to another, page by page as they arrive. */
function useRowsOf(node: Entry, at: number, sheet: Sheet, first: number, end: number): (row: number) => readonly string[] | undefined {
  const want = `${Math.floor(first / PAGE)}-${Math.floor(Math.max(first, end - 1) / PAGE)}`;
  const [pages, setPages] = useState(want);
  // Somebody who drags past a thousand pages wants the last one.
  useEffect(() => {
    const timer = setTimeout(() => setPages(want), 90);
    return () => clearTimeout(timer);
  }, [want]);
  const [low = 0, high = 0] = pages.split('-').map(Number);
  const asked = Array.from({ length: high - low + 1 }, (_, i) => low + i).filter((page) => page > 0);
  const got = useAskAll('read', asked.map((page) => ({ ref: `${node.ref}/table/${at}/${page * PAGE}` })));
  /** Each page is taken apart once. */
  const known = useRef(new Map<number, { text: string; rows: string[][] }>());
  got.forEach(({ data }, i) => {
    const page = asked[i];
    if (page === undefined || !data?.text || known.current.get(page)?.text === data.text) return;
    known.current.set(page, { text: data.text, rows: sheetOf(data.text)?.rows ?? [] });
  });
  return (row) => (row < PAGE ? sheet.rows[row] : known.current.get(Math.floor(row / PAGE))?.rows[row % PAGE]);
}
