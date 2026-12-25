// Everything, from the keyboard: names, people, what can be done here, and what
// is found inside of things.

import { Search } from 'lucide-react';
import { Dialog as Base } from 'radix-ui';
import { useEffect, useId, useMemo, useRef, useState } from 'react';
import './command.css';
import { type Action, keySigns, offered, type Once, pressed, type Ready } from './acts.tsx';
import { useHost } from './host.tsx';
import { type Lead, LeadMark, Marked, type Marks } from './marks.tsx';
import { held } from './store.ts';

/** Something the command bar found. */
export interface Hit extends Lead {
  id: string;
  name: string;
  /** Where the words are in the name. */
  marks?: Marks | undefined;
  /** Where it is, or whose. */
  note?: string | undefined;
  /** What it says around the words that were found, on a line of its own. */
  text?: string | undefined;
  textMarks?: Marks | undefined;
  to: string;
}

/** What was found inside of things. */
export interface Inside {
  hits: readonly Hit[];
  /** Said quietly below, such as that not everything was read yet. */
  says?: string | undefined;
}

const bar = held(false);
export const openCommandBar = (): void => bar.set(() => true);

interface Finds {
  /** Names that fit, asked for with every letter. With nothing typed, what this
   * person used last. */
  names: (text: string) => readonly Hit[] | Promise<readonly Hit[]>;
  /** What is found inside of things. Asked for once somebody rests. */
  inside?: (text: string) => Promise<Inside>;
  /** Where all of it is, on a page of its own. The first also opens with
   * Command+Enter. */
  all?: (text: string) => readonly Hit[];
  /** Actions that are there on every screen. */
  always?: readonly (Action<void> | Once)[];
}

/** Opens with Command+K. One per app. */
export function CommandBar(finds: Finds) {
  const open = bar.use();
  useEffect(() => {
    const listen = (e: KeyboardEvent) => {
      if (!pressed(e, 'Mod+K')) return;
      e.preventDefault();
      bar.set((now) => !now);
    };
    const leave = () => bar.set(() => false);
    addEventListener('keydown', listen);
    addEventListener('popstate', leave);
    return () => {
      leave();
      removeEventListener('keydown', listen);
      removeEventListener('popstate', leave);
    };
  }, []);
  return open ? <Bar {...finds} onClose={() => bar.set(() => false)} /> : null;
}

type Line = { key: string; hit: Hit; keys?: string | undefined } | { key: string; act: Ready };

const fits = (label: string, like: string) => like === '' || label.toLowerCase().split(/\s+/).some((_, i, all) => all.slice(i).join(' ').startsWith(like));
const short = (about: string) => (about.length > 40 ? 'this' : about);
/** How long somebody rests before the texts are searched as well. */
const REST = 120;
const NO_HITS: readonly Hit[] = [];

function Bar({ names, inside, all, always = [], onClose }: Finds & { onClose: () => void }) {
  const { go } = useHost();
  const [text, setText] = useState('');
  const [found, setFound] = useState<{ hits: readonly Hit[]; of: string | null }>({ hits: NO_HITS, of: null });
  const [deep, setDeep] = useState<Inside & { of: string | null }>({ hits: NO_HITS, of: null });
  /** Enter came before the answer did. */
  const early = useRef(false);
  /** The line somebody went to. Until then it is the first, whatever comes. */
  const [at, setAt] = useState<string | null>(null);
  const list = useId();
  const box = useRef<HTMLDivElement>(null);
  const before = useRef(document.activeElement);
  const asked = text.trim();
  const like = asked.toLowerCase();
  useEffect(() => {
    let old = false;
    const keep = (hits: readonly Hit[]) => { if (!old) setFound({ hits, of: asked }); };
    Promise.resolve(names(asked)).then(keep, () => keep(NO_HITS));
    return () => { old = true; };
  }, [asked, names]);
  useEffect(() => {
    if (!inside || !asked) return;
    let old = false;
    const keep = (it: Inside) => { if (!old) setDeep({ ...it, of: asked }); };
    const timer = setTimeout(() => inside(asked).then(keep, () => keep({ hits: NO_HITS })), REST);
    return () => {
      old = true;
      clearTimeout(timer);
    };
  }, [asked, inside]);

  // Usually one. A list with a whole screen beside it is two.
  const fronts = useMemo(() => offered.get().slice(-2).reverse().map((one) => ({ about: one.about, all: one.all.filter((each): each is Ready => each !== '-') })), []);
  const everywhere = always.map((one): Ready => ({ id: one.id ?? 'once', label: typeof one.label === 'function' ? one.label() : one.label, icon: one.icon, keys: one.keys, command: typeof one.command === 'function' ? one.command() : one.command, not: one.not?.(), on: one.on?.(), does: () => one.does() }));
  const actsIn = (from: readonly Ready[], most: number) => from.filter((one) => fits(one.label, like)).slice(0, most).map((act): Line => ({ key: `act ${act.id}`, act }));
  const hitsIn = (from: readonly Hit[], most: number) => from.slice(0, most).map((hit): Line => ({ key: hit.id, hit }));
  const named = new Set(found.hits.slice(0, 6).map((one) => one.id));
  const groups: { name: string; lines: Line[] }[] = [
    { name: like ? '' : 'Lately', lines: hitsIn(found.hits, 6) },
    ...fronts.map(({ about, all: offers }, i) => ({ name: about ? `Here, in ${short(about)}` : 'Here', lines: actsIn(offers, like ? 5 : i === 0 ? 8 : 4) })),
    { name: 'Everywhere', lines: actsIn(everywhere, 8) },
    { name: 'Inside', lines: like ? hitsIn(deep.hits.filter((one) => !named.has(one.id)), 6) : [] },
  ].filter((one) => one.lines.length > 0);
  /** Below everything else, and always in sight. */
  const whole = like && all ? all(asked).map((hit, i): Line => ({ key: hit.id, hit, keys: i === 0 ? 'Mod+Enter' : undefined })) : [];
  const lines = [...groups.flatMap((one) => one.lines), ...whole];
  const now = lines.find((one) => one.key === at) ?? lines[0];
  const nothing = like !== '' && found.hits.length === 0 && deep.hits.length === 0 && found.of === asked && (!inside || deep.of === asked);
  const says = like ? deep.says : undefined;
  const foot = now && ('act' in now ? (now.act.not ?? now.act.command) : now.hit.note);

  const take = (line: Line | undefined) => {
    if (!line || ('act' in line && line.act.not !== undefined)) return;
    onClose();
    // Whatever opens next should find the page as it was.
    requestAnimationFrame(() => ('act' in line ? line.act.does() : go(line.hit.to)));
  };
  useEffect(() => {
    if (!early.current || found.of !== asked) return;
    early.current = false;
    take(lines[0]);
  }, [found]);
  const step = (by: 1 | -1) => {
    const i = now ? lines.indexOf(now) : -1;
    setAt(lines[(i + by + lines.length) % Math.max(1, lines.length)]?.key ?? null);
    requestAnimationFrame(() => box.current?.querySelector('[data-at]')?.scrollIntoView({ block: 'nearest' }));
  };
  const idOf = (line: Line) => `${list}-${lines.indexOf(line)}`;
  const drawn = (line: Line) => <LineOf key={line.key} line={line} id={idOf(line)} at={line === now} onAt={() => line !== now && setAt(line.key)} onTake={() => take(line)} />;
  return (
    <Base.Root open onOpenChange={(to) => !to && onClose()}>
      <Base.Portal>
        <Base.Overlay className="nb-wash" data-light onClick={onClose} />
        <Base.Content className="nb-command" aria-describedby={undefined} onInteractOutside={(e) => e.preventDefault()} onCloseAutoFocus={(e) => { e.preventDefault(); if (before.current instanceof HTMLElement) before.current.focus({ preventScroll: true }); }}>
          <Base.Title className="nb-hidden">Search or do something</Base.Title>
          <label>
            <Search size={18} aria-hidden />
            <input
              autoFocus value={text} placeholder="Search, or do something" aria-label="Search, or do something" role="combobox" aria-expanded aria-controls={list} aria-activedescendant={now && idOf(now)} spellCheck={false} autoComplete="off"
              onChange={(e) => { setText(e.target.value); setAt(null); early.current = false; }}
              onKeyDown={(e) => {
                if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
                  e.preventDefault();
                  step(e.key === 'ArrowDown' ? 1 : -1);
                } else if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  if (pressed(e.nativeEvent, 'Mod+Enter')) take(whole[0]);
                  // What is shown may still be the answer to one letter less.
                  else if (at === null && like && found.of !== asked) early.current = true;
                  else take(now);
                }
              }}
            />
          </label>
          <div className="nb-command-lines" id={list} role="listbox" aria-label="Found" ref={box}>
            <div className="nb-command-list" role="presentation">
              {nothing && <p>{says ?? `Nothing found for "${asked}"`}</p>}
              {groups.map((group, i) => (
                <div key={`${i} ${group.name}`} role="group" aria-label={group.name || 'Names'}>
                  {group.name && <h3>{group.name}</h3>}
                  {group.lines.map(drawn)}
                </div>
              ))}
              {!nothing && says && <p>{says}</p>}
            </div>
            {whole.length > 0 && <div className="nb-command-list" data-whole role="group" aria-label="All results">{whole.map(drawn)}</div>}
          </div>
          <p className="nb-command-foot" aria-hidden>{foot}</p>
        </Base.Content>
      </Base.Portal>
    </Base.Root>
  );
}

function LineOf({ line, id, at, onAt, onTake }: { line: Line; id: string; at: boolean; onAt: () => void; onTake: () => void }) {
  const hit = 'hit' in line ? line.hit : undefined;
  const act = 'act' in line ? line.act : undefined;
  const keys = act?.keys ?? ('hit' in line ? line.keys : undefined);
  const note = hit?.note && <small>{hit.note}</small>;
  const name = hit ? <Marked text={hit.name} marks={hit.marks} /> : act?.label;
  return (
    <button id={id} type="button" role="option" tabIndex={-1} aria-selected={at} data-at={at || undefined} data-text={hit?.text ? '' : undefined} disabled={act?.not !== undefined} onPointerMove={onAt} onClick={onTake}>
      <LeadMark lead={hit ?? { icon: act?.icon }} size={17} />
      {hit?.text ? (
        <span className="nb-command-words">
          <span><b>{name}</b>{note}</span>
          <i><Marked text={hit.text} marks={hit.textMarks} /></i>
        </span>
      ) : <><span>{name}</span>{note}{keys && <kbd>{keySigns(keys)}</kbd>}</>}
    </button>
  );
}
