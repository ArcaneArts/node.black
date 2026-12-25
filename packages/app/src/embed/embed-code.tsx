// Code inside a text: all of it, or some lines.

import { Said } from '@node-black/editor/small';
import { Canvas, Text } from '@node-black/ui';
import { endingOf } from '../setup.tsx';

/** So many lines are drawn. To read on, people open it. */
const MOST = 400;
const NONE = {};
/** What the colors are looked up by, where that is not the ending. */
const LANGUAGES: Readonly<Record<string, string>> = {
  rs: 'rust', ts: 'typescript', mts: 'typescript', js: 'javascript', mjs: 'javascript', cjs: 'javascript', py: 'python', rb: 'ruby', kt: 'kotlin', h: 'c', hpp: 'c++', cpp: 'c++', cc: 'c++', cs: 'c#', sh: 'shell', bash: 'shell', zsh: 'shell', yml: 'yaml', htm: 'html', md: 'markdown', m: 'objective-c', ps1: 'powershell', pl: 'perl', hs: 'haskell', clj: 'clojure', ex: 'elixir',
};

export function EmbedCode({ name, text, lines }: {
  /** Its file name, for the colors. */
  name: string;
  text: string;
  /** From 1, with both ends. */
  lines?: { from: number; to: number } | null | undefined;
}) {
  const all = text.replace(/\r\n/g, '\n').replace(/\n$/, '').split('\n');
  if (lines && lines.from > all.length) return <Text quiet>It has only {all.length.toLocaleString('en')} lines now.</Text>;
  const shown = lines ? all.slice(lines.from - 1, Math.min(lines.to, lines.from - 1 + MOST)) : all.slice(0, MOST);
  // Lines from the middle of something begin at the edge.
  const deep = Math.min(...shown.filter((one) => one.trim() !== '').map((one) => /^[ \t]*/.exec(one)?.[0].length ?? 0));
  const code = shown.map((one) => one.slice(Number.isFinite(deep) ? deep : 0)).join('\n');
  const fence = '`'.repeat(Math.max(3, ...[...code.matchAll(/`+/g)].map((one) => one[0].length + 1)));
  const ending = endingOf(name);
  return <Canvas reason="Code is drawn by the editor package" label={name}><Said text={`${fence}${LANGUAGES[ending] ?? ending}\n${code}\n${fence}`} as="file" hosts={NONE} /></Canvas>;
}

/** `lines 10 to 24`, for beside its name. */
export const sayLines = (lines: { from: number; to: number } | null | undefined): string | undefined => (!lines ? undefined : lines.from === lines.to ? `line ${lines.from}` : `lines ${lines.from} to ${lines.to}`);
