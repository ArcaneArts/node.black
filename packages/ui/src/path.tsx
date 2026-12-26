import { type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';
import './path.css';
import { isTyping } from './acts.tsx';
import { useHost, useLink } from './host.tsx';
import { type Lead, LeadMark } from './marks.tsx';
import { Naming, useNaming } from './naming.tsx';

/** One part of a path, from the organization down to the thing itself. */
export interface PathPart {
  id: string;
  name: string;
  /** Its address in the app. */
  to: string;
  /** In front of its name, if it is the thing itself. For what somebody customized. */
  lead?: Lead | undefined;
}

/** What could come next while a path is being typed. */
export interface Suggested {
  /** The whole path, ending in `/` if there is more inside. */
  path: string;
  name: string;
  to: string;
}
export type Suggest = (typed: string) => readonly Suggested[] | Promise<readonly Suggested[]>;

/** The path is the title. Every part can be pressed, and pressing beside it, or
 * the `/` key, lets you type one. `Screen` draws it. */
export function PathBar({ path, suggest }: { path: readonly PathPart[]; suggest?: Suggest }) {
  const [typing, setTyping] = useState(false);
  const link = useLink();
  const here = path.at(-1);
  const naming = useNaming(here?.id, 'title');
  const can = suggest !== undefined;

  useEffect(() => {
    if (!can) return;
    const listen = (e: globalThis.KeyboardEvent) => {
      if (e.key !== '/' || e.metaKey || e.ctrlKey || e.defaultPrevented || isTyping(e.target)) return;
      e.preventDefault();
      setTyping(true);
    };
    addEventListener('keydown', listen);
    return () => removeEventListener('keydown', listen);
  }, [can]);

  if (!here) return null;
  if (naming) return <div className="nb-path nb-path-naming"><Naming name={here.name} {...naming} /></div>;
  const written = `/${path.slice(1).map((one) => one.name).join('/')}`;
  if (typing && suggest) return <Typing from={written} suggest={suggest} onDone={() => setTyping(false)} />;

  const parents = path.slice(0, -1);
  const type = () => can && setTyping(true);
  return (
    <div className="nb-path" onClick={(e) => e.target === e.currentTarget && type()}>
      {parents.map((one, i) => (parents.length > 4 && i > 0 && i < parents.length - 2 ? i === 1 && (
        <span key="more" className="nb-path-part">
          <button type="button" aria-label="Show the whole path" title={written} onClick={type}>…</button>
          <i aria-hidden>/</i>
        </span>
      ) : (
        <span key={one.id} className="nb-path-part" data-last={i === parents.length - 1 || undefined}>
          <a {...link(one.to)}>{one.name}</a>
          <i aria-hidden>/</i>
        </span>
      )))}
      {here.lead && <LeadMark lead={here.lead} size={20} />}
      <h1 title={here.name.length > 30 ? here.name : undefined}>{here.name}</h1>
      {can && <button type="button" className="nb-path-type" onClick={type} aria-label="Type a path" title="Type a path  /" />}
    </div>
  );
}

function Typing({ from, suggest, onDone }: { from: string; suggest: Suggest; onDone: () => void }) {
  const { go } = useHost();
  const [text, setText] = useState(from === '/' ? '/' : `${from}/`);
  const [found, setFound] = useState<readonly Suggested[]>([]);
  const [at, setAt] = useState(-1);
  const [wrong, setWrong] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const list = useId();
  useEffect(() => input.current?.focus(), []);
  useEffect(() => {
    let old = false;
    Promise.resolve(suggest(text)).then((all) => { if (!old) setFound(all.slice(0, 7)); }, () => {});
    return () => { old = true; };
  }, [text, suggest]);

  const take = (one: Suggested) => {
    setText(one.path);
    setAt(-1);
    setWrong(false);
  };
  const keys = async (e: KeyboardEvent) => {
    const picked = found[at];
    if (e.key === 'Escape') onDone();
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      setAt((now) => Math.max(-1, Math.min(found.length - 1, now + (e.key === 'ArrowDown' ? 1 : -1))));
    } else if (e.key === 'Tab' && !e.shiftKey && (picked ?? found[0]) && !text.endsWith('/')) {
      e.preventDefault();
      const first = picked ?? found[0];
      if (first) take(first);
    } else if (e.key === 'Enter') {
      const bare = (path: string) => path.replace(/\/+$/, '') || '/';
      const target = picked ?? (await suggest(bare(text))).find((one) => bare(one.path) === bare(text));
      if (!target) return setWrong(true);
      onDone();
      go(target.to);
    }
  };

  const shown = found.filter((one) => one.path !== text);
  return (
    <div className="nb-path" data-typing>
      <input
        ref={input}
        value={text}
        spellCheck={false}
        autoComplete="off"
        autoCapitalize="off"
        aria-label="Path"
        role="combobox"
        aria-expanded={shown.length > 0}
        aria-controls={list}
        aria-activedescendant={at >= 0 ? `${list}-${at}` : undefined}
        onChange={(e) => { setText(e.target.value); setAt(-1); setWrong(false); }}
        onKeyDown={keys}
        onBlur={onDone}
      />
      <div className="nb-menu nb-glass nb-path-found" id={list} role="listbox" aria-label="Matching names" hidden={!wrong && shown.length === 0}>
        {wrong && <p>There is nothing at {text}</p>}
        {!wrong && shown.map((one, i) => (
          <div
            key={one.path}
            id={`${list}-${i}`}
            role="option"
            aria-selected={i === at}
            data-highlighted={i === at ? '' : undefined}
            onPointerDown={(e) => { e.preventDefault(); take(one); input.current?.focus(); }}
          >
            {one.name}{one.path.endsWith('/') ? '/' : ''}
          </div>
        ))}
      </div>
    </div>
  );
}
