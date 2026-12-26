// Words on a page. Screens have no other way to write, so these stay few.

import { ArrowRight, Check, Copy as CopyIcon } from 'lucide-react';
import { Fragment, type ReactNode, useEffect, useState } from 'react';
import './text.css';
import { copyText } from './copy.ts';
import { useHost, useLink, useWrittenLink } from './host.tsx';
import { say } from './tell.tsx';

/** A paragraph. */
export function Text({ children, quiet = false, small = false }: {
  children: ReactNode;
  /** Gray, for what explains and is not the point. */
  quiet?: boolean;
  small?: boolean;
}) {
  return <p className="nb-text" data-quiet={quiet || undefined} data-small={small || undefined}>{children}</p>;
}

/** The sentence a screen is about, large, with what matters marked:
 * `<Headline><b>Claude</b> can open <Mark>everything you can</Mark>.</Headline>` */
export function Headline({ children }: { children: ReactNode }) {
  return <p className="nb-headline">{children}</p>;
}
/** A few words with a fill behind them. `full` is stronger. */
export function Mark({ children, full = false }: { children: ReactNode; full?: boolean }) {
  const words = [children].flat().map((one) => (typeof one === 'string' || typeof one === 'number' ? String(one) : '')).join('');
  return <mark className="nb-mark" data-full={full || undefined} data-short={(words.length > 0 && words.length < 27) || undefined}>{children}</mark>;
}
/** A name or a word that matters. */
export function Strong({ children }: { children: ReactNode }) {
  return <b className="nb-strong">{children}</b>;
}
/** Something a machine reads: a path, a command, a hash. */
export function Code({ children }: { children: string }) {
  return <code className="nb-code">{children}</code>;
}

const INLINE = /(`[^`]+`)|(\*\*[^*]+\*\*)|(\*[^*\s][^*]*\*)|(~~[^~]+~~)|(\[[^\]]+\]\([^)\s]+\))|(https?:\/\/[^\s<>()]+[^\s<>().,:;!?'"])/g;

/** Marks inside one line. Anything it does not know stays as it was written. */
function inline(text: string, link: ReturnType<typeof useWrittenLink>, special: ((word: string) => ReactNode) | undefined): ReactNode[] {
  const out: ReactNode[] = [];
  const plain = (part: string) => {
    if (!special) return out.push(part);
    // Mentions and refs mean something only to whoever knows the names.
    for (const word of part.split(/(\bnode:[\w/#%.~@+=,-]*\w|@[\w-]+)/)) out.push(/^(node:|@)/.test(word) ? <Fragment key={out.length}>{special(word)}</Fragment> : word);
  };
  let from = 0;
  for (const found of text.matchAll(INLINE)) {
    if (found.index > from) plain(text.slice(from, found.index));
    from = found.index + found[0].length;
    const [all, code, bold, slanted, struck, named, address] = found;
    const key = found.index;
    if (code) out.push(<code key={key} className="nb-code">{code.slice(1, -1)}</code>);
    else if (bold) out.push(<b key={key}>{bold.slice(2, -2)}</b>);
    else if (slanted) out.push(<em key={key}>{slanted.slice(1, -1)}</em>);
    else if (struck) out.push(<s key={key}>{struck.slice(2, -2)}</s>);
    else {
      const [, label = all, to = all] = named ? (/^\[([^\]]+)\]\(([^)\s]+)\)$/.exec(named) ?? []) : [all, address, address];
      // Only addresses a browser may open. `javascript:` is not one of them.
      if (/^(https?:|mailto:)/i.test(to)) out.push(<a key={key} className="nb-go" href={to} target="_blank" rel="noreferrer noopener">{label}</a>);
      else if (to.startsWith('/')) out.push(<a key={key} className="nb-go" {...link(to)}>{label}</a>);
      else out.push(all);
    }
  }
  if (from < text.length) plain(text.slice(from));
  return out;
}

/** Text with Markdown in it, for reading: a message, a comment, the beginning
 * of a file. It never runs or shows HTML. To edit, use the editor. */
export function Prose({ text, special }: {
  text: string;
  /** Draws `@sam` and `node:k29x` where they appear. */
  special?: (word: string) => ReactNode;
}) {
  const link = useWrittenLink();
  const blocks: ReactNode[] = [];
  const lines = text.split('\n');
  const line = (part: string) => inline(part, link, special);
  for (let i = 0; i < lines.length; i++) {
    const now = lines[i] ?? '';
    if (now.trim() === '') continue;
    if (now.startsWith('```')) {
      const end = lines.findIndex((one, at) => at > i && one.startsWith('```'));
      const stop = end < 0 ? lines.length : end;
      blocks.push(<pre key={i}>{lines.slice(i + 1, stop).join('\n')}</pre>);
      i = stop;
      continue;
    }
    const heading = /^(#{1,6}) (.*)$/.exec(now);
    if (heading) {
      const Tag = (['h1', 'h2', 'h3', 'h4', 'h5', 'h6'] as const)[(heading[1]?.length ?? 1) - 1] ?? 'h6';
      blocks.push(<Tag key={i}>{line(heading[2] ?? '')}</Tag>);
      continue;
    }
    const kind = /^(?:[-*] |\d+[.)] |> )/.exec(now)?.[0];
    if (kind) {
      const same = kind.startsWith('>') ? /^> ?/ : /^\d/.test(kind) ? /^\d+[.)] / : /^[-*] /;
      const items: string[] = [];
      for (; i < lines.length && same.test(lines[i] ?? ''); i++) items.push((lines[i] ?? '').replace(same, ''));
      i -= 1;
      blocks.push(kind.startsWith('>') ? <blockquote key={i}>{line(items.join('\n'))}</blockquote>
        : /^\d/.test(kind) ? <ol key={i} start={Number.parseInt(kind, 10)}>{items.map((one, n) => <li key={n}>{line(one)}</li>)}</ol>
        : <ul key={i}>{items.map((one, n) => <li key={n}>{line(one)}</li>)}</ul>);
      continue;
    }
    const start = i;
    while (i + 1 < lines.length && (lines[i + 1] ?? '').trim() !== '' && !/^(#{1,6} |[-*] |\d+[.)] |> |```)/.test(lines[i + 1] ?? '')) i += 1;
    blocks.push(<p key={start}>{line(lines.slice(start, i + 1).join('\n'))}</p>);
  }
  return <div className="nb-prose">{blocks}</div>;
}

const ONLY_SIGNS = /^(?:\p{Extended_Pictographic}(?:\p{EMod}|\uFE0F|\u200D\p{Extended_Pictographic})*\s*){1,3}$/u;

/** What somebody wrote, wherever it is shown: Markdown, by the editor if there
 * is one. One to three emoji by themselves are larger. */
export function SaidText({ text }: { text: string }) {
  const { Said } = useHost();
  if (ONLY_SIGNS.test(text)) return <span className="nb-only-signs">{text}</span>;
  return Said ? <Said text={text} /> : <Prose text={text} />;
}

/** Goes to another page in the app. For doing something, use `Act`. */
export function Go({ to, children, quiet = false }: {
  to: string;
  children: ReactNode;
  /** At the end of a section, with an arrow. */
  quiet?: boolean;
}) {
  const link = useLink();
  return <a className="nb-go" data-quiet={quiet || undefined} {...link(to)}>{children}{quiet && <ArrowRight size={14} aria-hidden />}</a>;
}

/** An address or a key, ready to be taken somewhere else. */
export function Copy({ text, onCopy }: { text: string; onCopy?: () => void }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2400);
    return () => clearTimeout(timer);
  }, [copied]);
  return (
    <div className="nb-copy">
      <code>{text.split(/(?<=\w[/.])/).map((part, i) => <Fragment key={i}>{part}<wbr /></Fragment>)}</code>
      <button
        type="button"
        className="nb-act"
        data-kind="button"
        onClick={() => {
          void copyText(text).then((worked) => {
            if (!worked) return say('This browser does not let us copy it. Select it, and copy it yourself.');
            setCopied(true);
            onCopy?.();
          });
        }}
      >
        {copied ? <Check size={15} aria-hidden /> : <CopyIcon size={15} aria-hidden />}<span>{copied ? 'Copied' : 'Copy'}</span>
      </button>
    </div>
  );
}

/** Room for something that cannot be made from parts, such as an editor, a
 * calendar grid or a map. Inside it any markup is allowed, with the colors and
 * sizes from the theme. Every use is listed with its reason, so say why. */
export function Canvas({ reason, label, tall = false, children }: {
  /** Why no component does this. */
  reason: string;
  /** What it is, for someone who cannot see it. */
  label: string;
  /** Fills the height that is left. */
  tall?: boolean;
  children: ReactNode;
}) {
  return <div className="nb-canvas" role="group" aria-label={label} data-reason={reason} data-tall={tall || undefined}>{children}</div>;
}
