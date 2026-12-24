// What somebody wrote, drawn without an editor. It is on nearly every screen, so
// it stays small: colors for code are loaded when there is code.

import { type ComponentType, Fragment, type ReactNode, useEffect, useMemo, useState } from 'react';
import './words.css';
import './said.css';
import { type Block, outline, type Piece } from './markdown/outline.ts';

export interface SaidHosts {
  /** Somebody followed a link to a node, or one by name. Addresses on the web open by themselves. */
  open?: (to: { address: string } | { name: string }) => void;
  /** Where to load a picture from. Null, or no answer at all, shows a link. */
  picture?: (address: string) => string | null | Promise<string | null>;
  /** Draws a node inside the text. */
  Card?: ComponentType<{ address: string; words: string }>;
}

const LOOKS = { strong: 'strong', em: 'em', strike: 's', code: 'code' } as const;
/** Without any of these a text is only words, and most messages are. */
const PLAIN = /^[^*_`~[\]<>#|\\&:@/\n]*$/;

export function Said({ text, as = 'message', hosts }: { text: string; as?: 'message' | 'file'; hosts: SaidHosts }) {
  const blocks = useMemo(() => (PLAIN.test(text) && !/^\s*(?:[-+]|\d+[.)])\s|^\s*-{3}/.test(text) ? null : outline(text, as)), [text, as]);
  return <div className="ed-said">{blocks ? <Blocks all={blocks} hosts={hosts} tight={false} /> : <p>{text}</p>}</div>;
}

function Blocks({ all, hosts, tight }: { all: readonly Block[]; hosts: SaidHosts; tight: boolean }): ReactNode {
  const words = (pieces: readonly Piece[]) => <Pieces all={pieces} hosts={hosts} />;
  return all.map((one, i) => {
    switch (one.kind) {
      case 'heading': return <p key={i} className="ed-said-heading" role="heading" aria-level={one.level} data-level={one.level}>{words(one.words)}</p>;
      case 'words': return tight ? <Fragment key={i}>{words(one.words)}</Fragment> : <p key={i}>{words(one.words)}</p>;
      case 'list': {
        const items = one.items.map((item, at) => (
          <li key={at} data-box={item.done ?? undefined}>
            {item.done !== null && <i role="img" aria-label={item.done ? 'Done' : 'Not done'} />}
            <Blocks all={item.blocks} hosts={hosts} tight={!one.loose} />
          </li>
        ));
        return one.start === null ? <ul key={i}>{items}</ul> : <ol key={i} start={one.start}>{items}</ol>;
      }
      case 'quote': return <blockquote key={i}><Blocks all={one.blocks} hosts={hosts} tight={false} /></blockquote>;
      case 'code': return <CodeShown key={i} language={one.language} text={one.text.replace(/\n$/, '')} />;
      case 'rule': return <hr key={i} />;
      case 'table': {
        const [head = [], ...body] = one.rows;
        const align = (at: number) => (one.align[at] ? { textAlign: one.align[at] } : undefined);
        return (
          <div key={i} className="ed-said-table">
            <table>
              <thead><tr>{head.map((cell, at) => <th key={at} style={align(at)}>{words(cell)}</th>)}</tr></thead>
              <tbody>{body.map((row, y) => <tr key={y}>{row.map((cell, at) => <td key={at} style={align(at)}>{words(cell)}</td>)}</tr>)}</tbody>
            </table>
          </div>
        );
      }
      case 'note': return <div key={i} className="ed-said-note"><sup>{one.label}</sup> <Blocks all={one.blocks} hosts={hosts} tight /></div>;
      case 'raw': return <pre key={i} className="ed-said-raw">{one.text}</pre>;
    }
  });
}

function Pieces({ all, hosts }: { all: readonly Piece[]; hosts: SaidHosts }): ReactNode {
  return all.map((one, i) => {
    if (typeof one === 'string') return one;
    switch (one.kind) {
      case 'look': {
        const Tag = LOOKS[one.format];
        return <Tag key={i}><Pieces all={one.inside} hosts={hosts} /></Tag>;
      }
      case 'tag': {
        const Tag = one.tag as 'kbd' | 'sub' | 'sup' | 'mark' | 'small' | 'u' | 'ins' | 'span';
        return <Tag key={i}><Pieces all={one.inside} hosts={hosts} /></Tag>;
      }
      case 'link': return <LinkTo key={i} address={one.address} hosts={hosts} person={typeof one.inside[0] === 'string' && one.inside[0].startsWith('@')}><Pieces all={one.inside} hosts={hosts} /></LinkTo>;
      case 'picture': return <Picture key={i} address={one.address} words={one.words} hosts={hosts} />;
      case 'named': return <a key={i} role="link" tabIndex={0} onClick={() => hosts.open?.({ name: one.name })} onKeyDown={(e) => e.key === 'Enter' && hosts.open?.({ name: one.name })}>{one.words}</a>;
      case 'note': return <sup key={i}>{one.label}</sup>;
      case 'break': return <br key={i} />;
      case 'raw': return <Fragment key={i}>{one.text}</Fragment>;
    }
  });
}

const WEB = /^(?:https?|mailto|tel):/i;

function LinkTo({ address, hosts, person = false, children }: { address: string; hosts: SaidHosts; person?: boolean; children: ReactNode }) {
  if (!address) return children;
  // The page it leads to is not told where somebody came from.
  if (WEB.test(address)) return <a href={address} target="_blank" rel="noreferrer noopener">{children}</a>;
  const go = () => hosts.open?.({ address });
  return <a role="link" tabIndex={0} data-person={person || undefined} onClick={go} onKeyDown={(e) => e.key === 'Enter' && go()}>{children}</a>;
}

function Picture({ address, words, hosts }: { address: string; words: string; hosts: SaidHosts }) {
  const { Card, picture } = hosts;
  const isNode = address.startsWith('node:');
  const [source, setSource] = useState<string | null>(null);
  useEffect(() => {
    if ((isNode && Card) || !picture) return;
    let here = true;
    void Promise.resolve(picture(address)).then((found) => here && setSource(found));
    return () => {
      here = false;
    };
  }, [address, isNode, Card, picture]);
  if (isNode && Card) return <Card address={address} words={words} />;
  if (source) return <img src={source} alt={words} onError={() => setSource(null)} />;
  // A picture from elsewhere would tell its server who reads this.
  return <LinkTo address={address} hosts={hosts}>{words || address || 'Picture'}</LinkTo>;
}

function CodeShown({ language, text }: { language: string; text: string }) {
  const [parts, setParts] = useState<readonly { text: string; look: string }[] | null>(null);
  useEffect(() => {
    if (!language) return;
    let here = true;
    void import('./colors.ts').then(({ colored }) => colored(text, language)).then((found) => here && setParts(found));
    return () => {
      here = false;
    };
  }, [language, text]);
  return <pre><code>{parts ? parts.map((one, i) => (one.look ? <span key={i} className={one.look}>{one.text}</span> : one.text)) : text}</code></pre>;
}
