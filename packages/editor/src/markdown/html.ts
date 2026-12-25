// A page as HTML, for copying into mail and other programs, and for export.
// HTML that is written in the file is not passed on.

import { type Block, outline, type Piece } from './outline.ts';

const safe = (text: string) => text.replace(/[&<>"]/g, (char) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[char] ?? char);
const LOOKS = { strong: 'strong', em: 'em', strike: 's', code: 'code' } as const;

const pieces = (all: readonly Piece[]): string => all.map((one): string => {
  if (typeof one === 'string') return safe(one);
  switch (one.kind) {
    case 'look': return `<${LOOKS[one.format]}>${pieces(one.inside)}</${LOOKS[one.format]}>`;
    case 'tag': return one.tag === 'span' ? pieces(one.inside) : `<${one.tag}>${pieces(one.inside)}</${one.tag}>`;
    case 'link': return `<a href="${safe(one.address)}">${pieces(one.inside)}</a>`;
    case 'picture': return `<img src="${safe(one.address)}" alt="${safe(one.words)}">`;
    case 'named': return safe(one.words);
    case 'note': return `<sup>${safe(one.label)}</sup>`;
    case 'break': return '<br>\n';
    case 'raw': return '';
  }
}).join('');

const blocks = (all: readonly Block[], tight = false): string => all.map((one): string => {
  switch (one.kind) {
    case 'heading': return `<h${one.level}>${pieces(one.words)}</h${one.level}>\n`;
    case 'words': return tight ? pieces(one.words) : `<p>${pieces(one.words)}</p>\n`;
    case 'list': {
      const tag = one.start === null ? 'ul' : 'ol';
      const box = (done: boolean | null) => (done === null ? '' : `<input type="checkbox" disabled${done ? ' checked' : ''}> `);
      return `<${tag}${one.start === null || one.start === 1 ? '' : ` start="${one.start}"`}>\n${one.items.map((item) => `<li>${box(item.done)}${blocks(item.blocks, !one.loose)}</li>\n`).join('')}</${tag}>\n`;
    }
    case 'quote': return `<blockquote>\n${blocks(one.blocks)}</blockquote>\n`;
    case 'code': return `<pre><code${one.language ? ` class="language-${safe(one.language)}"` : ''}>${safe(one.text)}${one.text && !one.text.endsWith('\n') ? '\n' : ''}</code></pre>\n`;
    case 'rule': return '<hr>\n';
    case 'table': {
      const row = (cells: readonly Piece[][], tag: string) => `<tr>${cells.map((cell, i) => `<${tag}${one.align[i] ? ` align="${one.align[i]}"` : ''}>${pieces(cell)}</${tag}>`).join('')}</tr>\n`;
      const [head = [], ...body] = one.rows;
      return `<table>\n<thead>\n${row(head, 'th')}</thead>\n${body.length > 0 ? `<tbody>\n${body.map((cells) => row(cells, 'td')).join('')}</tbody>\n` : ''}</table>\n`;
    }
    case 'note': return `<div><sup>${safe(one.label)}</sup> ${blocks(one.blocks, true)}</div>\n`;
    case 'raw': return '';
  }
}).join('');

export const toHtml = (text: string): string => blocks(outline(text));
