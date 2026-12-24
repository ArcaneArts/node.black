// Colors for code that is only shown. Loaded when there is some.

import { LanguageDescription } from '@codemirror/language';
import { languages } from '@codemirror/language-data';
import { classHighlighter, highlightCode } from '@lezer/highlight';

export async function colored(text: string, name: string): Promise<{ text: string; look: string }[] | null> {
  const found = LanguageDescription.matchLanguageName(languages, name, false);
  if (!found) return null;
  const { language } = await found.load();
  const out: { text: string; look: string }[] = [];
  highlightCode(text, language.parser.parse(text), classHighlighter, (part, look) => out.push({ text: part, look }), () => out.push({ text: '\n', look: '' }));
  return out;
}
