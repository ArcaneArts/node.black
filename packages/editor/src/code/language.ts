// Which language a file is in. Each one is loaded only when a file needs it.

import { LanguageDescription } from '@codemirror/language';
import { languages } from '@codemirror/language-data';

const NAMES: Record<string, string> = {
  '.bashrc': 'Shell', '.zshrc': 'Shell', '.profile': 'Shell', '.gitignore': 'Properties files', '.env': 'Properties files', '.editorconfig': 'Properties files',
  'cargo.lock': 'TOML', 'go.mod': 'Go', makefile: 'CMake', '.prettierrc': 'JSON', '.babelrc': 'JSON', 'tsconfig.json': 'JSON',
};
const ENDINGS: Record<string, string> = { mts: 'TypeScript', cts: 'TypeScript', jsonc: 'JSON', json5: 'JSON', webmanifest: 'JSON', svg: 'XML', plist: 'XML', zsh: 'Shell', fish: 'Shell', lock: 'YAML', ics: 'Properties files' };
const PROGRAMS: [RegExp, string][] = [[/\b(?:ba|z|da|fi)?sh\b/, 'Shell'], [/\bpython/, 'Python'], [/\b(?:node|deno|bun)\b/, 'JavaScript'], [/\bruby\b/, 'Ruby'], [/\bperl\b/, 'Perl'], [/\bphp\b/, 'PHP']];

const named = (name: string) => languages.find((one) => one.name === name) ?? null;

export function languageOf(name: string, firstLine: string): LanguageDescription | null {
  const base = name.toLowerCase().split('/').at(-1) ?? '';
  const known = NAMES[base] ?? ENDINGS[base.split('.').at(-1) ?? ''];
  if (known) return named(known);
  const found = LanguageDescription.matchFilename(languages, name.split('/').at(-1) ?? '');
  if (found) return found;
  if (firstLine.startsWith('#!')) for (const [program, language] of PROGRAMS) if (program.test(firstLine)) return named(language);
  if (/^<\?xml\b/.test(firstLine)) return named('XML');
  if (/^<!doctype html/i.test(firstLine)) return named('HTML');
  return null;
}
