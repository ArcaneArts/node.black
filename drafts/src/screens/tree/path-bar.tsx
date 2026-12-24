import { type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';
import type { Item } from '../../data/types.ts';
import { above, atPath, inside, opensAsFolder, pathOf } from '../../shared/store.ts';
import { go, grows, href } from '../../shared/router.ts';

/** The path is the title. Every part can be clicked, and clicking beside it,
 * or pressing "/", lets you type one. */
export function PathBar({ item }: { item: Item }) {
  const [typing, setTyping] = useState(false);

  useEffect(() => {
    const listen = (e: globalThis.KeyboardEvent) => {
      if (e.key !== '/' || e.metaKey || e.ctrlKey || (e.target instanceof HTMLElement && e.target.closest('input, [role=menu], [role=dialog]'))) return;
      e.preventDefault();
      setTyping(true);
    };
    addEventListener('keydown', listen);
    return () => removeEventListener('keydown', listen);
  }, []);

  if (typing) return <Typing from={pathOf(item.id)} onDone={() => setTyping(false)} />;

  const path = above(item.id);
  const parents = path.slice(0, -1);
  return (
    <div className="path" onClick={(e) => e.target === e.currentTarget && setTyping(true)} title="Type a path">
      {parents.map((one, i) => parents.length > 4 && i > 0 && i < parents.length - 2 ? i === 1 && (
        <span key="more" className="path-part">
          <button type="button" aria-label="Show the whole path" onClick={() => setTyping(true)}>…</button>
          <i aria-hidden>/</i>
        </span>
      ) : (
        <span key={one.id} className="path-part">
          <a
            href={href(pathOf(one.id))}
            onClick={(e) => {
              if (e.metaKey || e.ctrlKey) return;
              e.preventDefault();
              go(href(pathOf(one.id)), path[i + 1]?.id ?? null);
            }}
          >
            {one.name}
          </a>
          <i aria-hidden>/</i>
        </span>
      ))}
      <h1 style={grows(item.id)} title={item.name}>{item.name}</h1>
      <button type="button" className="path-type" onClick={() => setTyping(true)} aria-label="Type a path" />
    </div>
  );
}

function Typing({ from, onDone }: { from: string; onDone: () => void }) {
  const [text, setText] = useState(from === '/' ? '/' : `${from}/`);
  const [at, setAt] = useState(-1);
  const [wrong, setWrong] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const list = useId();
  useEffect(() => input.current?.focus(), []);

  const cut = text.lastIndexOf('/') + 1;
  const parent = atPath(text.slice(0, cut));
  const start = text.slice(cut).toLowerCase();
  const found = parent && !parent.closed
    ? inside(parent.id).filter((one) => one.name.toLowerCase().startsWith(start) && one.name.toLowerCase() !== start).slice(0, 7)
    : [];

  const take = (item: Item) => {
    setText(pathOf(item.id) + (opensAsFolder(item) ? '/' : ''));
    setAt(-1);
    setWrong(false);
  };
  const keys = (e: KeyboardEvent) => {
    const picked = found[at];
    if (e.key === 'Escape') onDone();
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const step = e.key === 'ArrowDown' ? 1 : -1;
      setAt((now) => Math.max(-1, Math.min(found.length - 1, now + step)));
    } else if (e.key === 'Tab' && !e.shiftKey && (picked ?? found[0]) && start) {
      e.preventDefault();
      const first = picked ?? found[0];
      if (first) take(first);
    } else if (e.key === 'Enter') {
      const target = picked ?? atPath(text);
      if (!target) return setWrong(true);
      onDone();
      go(href(pathOf(target.id)));
    }
  };

  return (
    <div className="path typing">
      <input
        ref={input}
        value={text}
        spellCheck={false}
        autoComplete="off"
        aria-label="Path"
        role="combobox"
        aria-expanded={found.length > 0}
        aria-controls={list}
        aria-activedescendant={at >= 0 ? `${list}-${at}` : undefined}
        onChange={(e) => { setText(e.target.value); setAt(-1); setWrong(false); }}
        onKeyDown={keys}
        onBlur={onDone}
      />
      <div className="menu glass path-found" id={list} role="listbox" aria-label="Matching names" hidden={!wrong && found.length === 0}>
        {wrong && <p>There is nothing at {text}</p>}
        {!wrong && found.map((one, i) => (
          <div
            key={one.id}
            id={`${list}-${i}`}
            role="option"
            aria-selected={i === at}
            data-highlighted={i === at ? '' : undefined}
            onPointerDown={(e) => { e.preventDefault(); take(one); input.current?.focus(); }}
          >
            {one.name}{opensAsFolder(one) ? '/' : ''}
          </div>
        ))}
      </div>
    </div>
  );
}
