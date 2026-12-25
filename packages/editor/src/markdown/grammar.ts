// The Markdown we read: CommonMark, what GitHub added to it, footnotes, front
// matter, and [[links by name]]. Nothing here needs an editor, because messages
// are read on every screen.

import type { Input } from '@lezer/common';
import { tags } from '@lezer/highlight';
import { GFM, type MarkdownConfig, type MarkdownParser, parser } from '@lezer/markdown';

/** The first lines of a file, if they are front matter: "---", anything, "---". */
export function frontMatterEnd(start: string): number | null {
  const open = /^---[ \t]*\n/.exec(start);
  if (!open) return null;
  const close = /^(?:---|\.\.\.)[ \t]*$/gm;
  close.lastIndex = open[0].length;
  const found = close.exec(start);
  if (!found) return null;
  // Two rules with a page between them are not front matter. A name and a colon is.
  const first = start.slice(open[0].length, found.index).split('\n').find((line) => line.trim() && !line.startsWith('#'));
  return first !== undefined && /^[^\s:][^:]*:(\s|$)/.test(first) ? found.index + found[0].length : null;
}

/** Longer than this and it is not front matter. */
export const FRONT_LIMIT = 64_000;

const inputOf = (cx: object): Input | null => ('input' in cx ? (cx.input as Input) : null);

const FrontMatter: MarkdownConfig = {
  defineNodes: [{ name: 'FrontMatter', block: true }, { name: 'FrontMatterMark', style: tags.processingInstruction }],
  parseBlock: [
    {
      name: 'FrontMatter',
      before: 'HorizontalRule',
      parse(cx, line) {
        if (cx.lineStart !== 0 || cx.depth !== 1 || !/^---[ \t]*$/.test(line.text)) return false;
        const input = inputOf(cx);
        if (!input) return false;
        const end = frontMatterEnd(input.read(0, Math.min(input.length, FRONT_LIMIT)));
        if (end === null) return false;
        const marks = [cx.elt('FrontMatterMark', 0, 3)];
        while (cx.lineStart + line.text.length < end && cx.nextLine());
        marks.push(cx.elt('FrontMatterMark', cx.lineStart, cx.lineStart + line.text.length));
        cx.addElement(cx.elt('FrontMatter', 0, end, marks));
        cx.nextLine();
        return true;
      },
    },
  ],
};

const FOOTNOTE = /^\[\^([^\s\]]+)\]:[ \t]*/;

const Footnotes: MarkdownConfig = {
  defineNodes: [
    { name: 'FootnoteRef', style: tags.link },
    {
      name: 'Footnote',
      block: true,
      composite: (_, line) => {
        if (line.next < 0) return true;
        if (line.indent < line.baseIndent + 2) return false;
        line.moveBaseColumn(Math.min(line.indent, line.baseIndent + 4));
        return true;
      },
    },
    { name: 'FootnoteMark', style: tags.processingInstruction },
  ],
  parseInline: [
    {
      name: 'FootnoteRef',
      before: 'Link',
      parse(cx, next, pos) {
        if (next !== 91 || cx.char(pos + 1) !== 94) return -1;
        const found = /^\[\^[^\s\]]+\]/.exec(cx.slice(pos, Math.min(cx.end, pos + 200)));
        return found ? cx.addElement(cx.elt('FootnoteRef', pos, pos + found[0].length)) : -1;
      },
    },
  ],
  parseBlock: [
    {
      name: 'Footnote',
      before: 'LinkReference',
      parse(cx, line) {
        const found = line.next === 91 ? FOOTNOTE.exec(line.text.slice(line.pos)) : null;
        if (!found) return false;
        const from = cx.lineStart + line.pos;
        const mark = found[0].trimEnd().length;
        cx.startComposite('Footnote', line.pos);
        cx.addElement(cx.elt('FootnoteMark', from, from + mark));
        line.moveBase(line.pos + found[0].length);
        return null;
      },
      endLeaf: (_, line) => line.next === 91 && FOOTNOTE.test(line.text.slice(line.pos)),
    },
  ],
};

const NamedLinks: MarkdownConfig = {
  defineNodes: [{ name: 'NamedLink', style: tags.link }],
  parseInline: [
    {
      name: 'NamedLink',
      before: 'Link',
      parse(cx, next, pos) {
        if (next !== 91 || cx.char(pos + 1) !== 91) return -1;
        const found = /^\[\[[^[\]\n]+\]\]/.exec(cx.slice(pos, Math.min(cx.end, pos + 400)));
        return found ? cx.addElement(cx.elt('NamedLink', pos, pos + found[0].length)) : -1;
      },
    },
  ],
};

const inlineOnly = [Footnotes, NamedLinks].map(({ defineNodes, parseInline }): MarkdownConfig => ({ defineNodes: defineNodes ?? [], parseInline: parseInline ?? [] }));

const BLOCKS = ['LinkReference', 'IndentedCode', 'FencedCode', 'Blockquote', 'HorizontalRule', 'BulletList', 'OrderedList', 'ATXHeading', 'HTMLBlock', 'SetextHeading', 'Table', 'TaskList'];

/** Reads one paragraph, heading or table cell. A "#" at the start is a "#". */
export const inlineParser: MarkdownParser = parser.configure([GFM, ...inlineOnly, { remove: BLOCKS }]);

/** Reads a whole file. */
export const fileParser: MarkdownParser = parser.configure([GFM, FrontMatter, Footnotes, NamedLinks]);

/** A chat message or a comment. Every new line is one, and four spaces, a line of
 * dashes under words or a "<div>" mean nothing special there. */
export const messageParser: MarkdownParser = parser.configure([GFM, NamedLinks, { remove: ['LinkReference', 'IndentedCode', 'HTMLBlock', 'SetextHeading'] }]);
