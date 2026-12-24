// A page as HTML, for copying into mail and other programs, and for export.
// HTML that is written in the file is not passed on.

import type { SyntaxNode } from '@lezer/common';
import { type EditorState } from '@codemirror/state';
import type { Atom, Wrap } from './inline.ts';
import { describe, flatAt, treeTo } from './lines.ts';
import { pictureOf } from './marks.ts';
import { atomsOf } from './reading.ts';

const safe = (text: string) => text.replace(/[&<>"]/g, (char) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[char] ?? char);

/** Addresses that run something are not addresses. */
const follow = (address: string) => (/^\s*(?:javascript|vbscript|data):/i.test(address) ? '' : address);

function tagsOf(state: EditorState, wrap: Wrap, words: string): [string, string] {
  if (wrap.format === 'strong') return ['<strong>', '</strong>'];
  if (wrap.format === 'em') return ['<em>', '</em>'];
  if (wrap.format === 'strike') return ['<s>', '</s>'];
  if (wrap.format === 'code') return ['<code>', '</code>'];
  if (wrap.format === 'html') {
    const tag = /^<(kbd|sub|sup|mark|small|u|ins)\b/i.exec(wrap.open)?.[1]?.toLowerCase();
    return tag ? [`<${tag}>`, `</${tag}>`] : ['', ''];
  }
  const inside = /^\]\(\s*(?:<([^>]*)>|(\S*?))(?:\s[^]*)?\)$/.exec(wrap.close);
  const address = inside ? (inside[1] ?? inside[2] ?? '') : wrap.open === '<' || wrap.open === '' ? words : pictureOf(state, `![${words}]${wrap.close.startsWith('][') ? wrap.close.slice(1) : ''}`).address;
  return [`<a href="${safe(follow(address.includes('@') && !address.includes(':') ? `mailto:${address}` : address))}">`, '</a>'];
}

export function inlineHtml(state: EditorState, atoms: readonly Atom[]): string {
  let out = '';
  let open: { wrap: Wrap; end: string }[] = [];
  atoms.forEach((atom, i) => {
    const keep = open.findIndex(({ wrap }) => !atom.wraps.includes(wrap));
    if (keep >= 0) {
      for (const { end } of open.slice(keep).reverse()) out += end;
      open = open.slice(0, keep);
    }
    for (const wrap of atom.wraps) {
      if (open.some((one) => one.wrap === wrap)) continue;
      let last = i;
      while (atoms[last + 1]?.wraps.includes(wrap)) last++;
      const [start, end] = tagsOf(state, wrap, atoms.slice(i, last + 1).map((one) => one.show).join(''));
      out += start;
      open.push({ wrap, end });
    }
    if (atom.kind === 'hard') out += '<br>\n';
    else if (atom.kind === 'soft') out += '\n';
    else if (atom.kind === 'char') out += safe(atom.show);
    else if (atom.src.startsWith('![')) {
      const { address, words } = pictureOf(state, atom.src);
      out += `<img src="${safe(follow(address))}" alt="${safe(words)}">`;
    } else if (atom.src.startsWith('[^')) out += `<sup>${safe(atom.src.slice(2, -1))}</sup>`;
    else if (atom.src.startsWith('[[')) out += safe(atom.src.slice(2, -2).split('|').at(-1) ?? '');
  });
  for (const { end } of open.reverse()) out += end;
  return out;
}

export function toHtml(state: EditorState): string {
  const { doc } = state;
  const text = (from: number, to: number) => doc.sliceString(from, to);
  const words = (node: SyntaxNode) => {
    const flat = flatAt(state, describe(state, doc.lineAt(node.from)));
    return flat ? inlineHtml(state, atomsOf(state, flat)) : safe(text(node.from, node.to));
  };
  const inside = (node: SyntaxNode, tight = false) => {
    let out = '';
    for (let child = node.firstChild; child; child = child.nextSibling) out += block(child, tight);
    return out;
  };
  const code = (node: SyntaxNode) => {
    const lines: string[] = [];
    for (let line = doc.lineAt(node.from); line.from <= node.to; line = doc.line(line.number + 1)) {
      const info = describe(state, line);
      if (info.kind === 'code') lines.push(text(info.start, line.to));
      if (line.number === doc.lines) break;
    }
    return safe(lines.map((line) => `${line}\n`).join(''));
  };
  const block = (node: SyntaxNode, tight: boolean): string => {
    const { name } = node;
    const heading = /^(?:ATX|Setext)Heading(\d)$/.exec(name)?.[1];
    if (heading) return `<h${heading}>${words(node)}</h${heading}>\n`;
    if (name === 'Paragraph') return tight ? words(node) : `<p>${words(node)}</p>\n`;
    if (name === 'Task') return `<input type="checkbox" disabled${/^\[x\]/i.test(text(node.from, node.from + 3)) ? ' checked' : ''}> ${words(node)}`;
    if (name === 'BulletList' || name === 'OrderedList') {
      const items = node.getChildren('ListItem');
      const loose = items.some((item, i) => {
        const next = items[i + 1];
        const parts: SyntaxNode[] = [];
        for (let child = item.firstChild; child; child = child.nextSibling) if (!child.name.endsWith('Mark')) parts.push(child);
        const apart = (a: SyntaxNode, b: SyntaxNode) => doc.lineAt(b.from).number - doc.lineAt(a.to).number > 1;
        return (next && apart(item, next)) || parts.some((part, at) => at > 0 && apart(parts[at - 1] ?? part, part));
      });
      const mark = items[0]?.getChild('ListMark');
      const start = name === 'OrderedList' && mark ? Number.parseInt(text(mark.from, mark.to), 10) : 1;
      const tag = name === 'BulletList' ? 'ul' : 'ol';
      return `<${tag}${start === 1 ? '' : ` start="${start}"`}>\n${items.map((item) => `<li>${inside(item, !loose)}</li>\n`).join('')}</${tag}>\n`;
    }
    if (name === 'Blockquote') return `<blockquote>\n${inside(node)}</blockquote>\n`;
    if (name === 'FencedCode') {
      const info = node.getChild('CodeInfo');
      const language = info ? /^\S+/.exec(text(info.from, info.to))?.[0] : undefined;
      return `<pre><code${language ? ` class="language-${safe(language)}"` : ''}>${code(node)}</code></pre>\n`;
    }
    if (name === 'CodeBlock') return `<pre><code>${code(node)}</code></pre>\n`;
    if (name === 'HorizontalRule') return '<hr>\n';
    if (name === 'Table') {
      const rule = node.getChildren('TableDelimiter').find((one) => text(one.from, one.to).includes('-'));
      const align = rule ? text(rule.from, rule.to).replace(/^\s*\||\|\s*$/g, '').split('|').map((cell) => (/:\s*$/.test(cell) ? (/^\s*:/.test(cell) ? 'center' : 'right') : '')) : [];
      const row = (line: SyntaxNode, tag: string) => `<tr>${line.getChildren('TableCell').map((cell, i) => {
        const flat = { text: text(cell.from, cell.to), parts: [{ at: 0, from: cell.from, to: cell.to }], info: describe(state, doc.lineAt(cell.from)) };
        return `<${tag}${align[i] ? ` align="${align[i]}"` : ''}>${inlineHtml(state, atomsOf(state, flat))}</${tag}>`;
      }).join('')}</tr>\n`;
      const head = node.getChild('TableHeader');
      const rows = node.getChildren('TableRow');
      return `<table>\n<thead>\n${head ? row(head, 'th') : ''}</thead>\n${rows.length > 0 ? `<tbody>\n${rows.map((one) => row(one, 'td')).join('')}</tbody>\n` : ''}</table>\n`;
    }
    if (name === 'Footnote') {
      const mark = node.getChild('FootnoteMark');
      return `<div><sup>${mark ? safe(text(mark.from + 2, mark.to - 2)) : ''}</sup> ${inside(node, true)}</div>\n`;
    }
    return '';
  };
  return inside(treeTo(state, doc.length).topNode);
}
