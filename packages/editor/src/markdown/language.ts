// The grammar as a language for the editor, with the languages of code inside it.

import { defineLanguageFacet, Language, LanguageDescription, ParseContext } from '@codemirror/language';
import type { Parser } from '@lezer/common';
import { type MarkdownConfig, type MarkdownParser, parseCode } from '@lezer/markdown';
import { fileParser, FRONT_LIMIT, frontMatterEnd } from './grammar.ts';

/** The language of a whole file. Code blocks are highlighted in theirs. */
export function markdownLanguage(languages: readonly LanguageDescription[], base: MarkdownParser = fileParser): Language {
  const codeParser = (info: string): Parser | null => {
    const name = /^[^\s{,]+/.exec(info)?.[0];
    const found = name ? LanguageDescription.matchLanguageName(languages, name, false) : null;
    if (!found) return null;
    return found.support ? found.support.language.parser : ParseContext.getSkippingParser(found.load());
  };
  const withCode = base.configure(parseCode({ codeParser }));
  // Closing the front matter changes what the lines above it mean, and the
  // parser would keep what it had for those.
  const fresh: MarkdownConfig = {
    wrap(inner, input, fragments, ranges) {
      const first = fragments[0];
      if (base !== fileParser || !first || first.from > 0) return inner;
      const was = first.tree.topNode.firstChild?.name === 'FrontMatter';
      const is = frontMatterEnd(input.read(0, Math.min(input.length, FRONT_LIMIT))) !== null;
      return was === is ? inner : withCode.startParse(input, [], ranges);
    },
  };
  return new Language(defineLanguageFacet({ commentTokens: { block: { open: '<!--', close: '-->' } } }), withCode.configure(fresh), [], 'markdown');
}
