import assert from 'node:assert/strict';
import { test } from 'node:test';
import { insertNewlineAndIndent } from '@codemirror/commands';
import { ensureSyntaxTree, getIndentation, indentUnit } from '@codemirror/language';
import { EditorState, type Extension, type StateCommand } from '@codemirror/state';
import { byBrackets } from '../src/code/indent.ts';
import { languageOf } from '../src/code/language.ts';

/** Presses Enter at the "|". */
function enter(text: string, unit = '  ', language: Extension = []): string {
  const at = text.indexOf('|');
  let state = EditorState.create({ doc: text.replace('|', ''), selection: { anchor: at }, extensions: [language, byBrackets, indentUnit.of(unit)] });
  // The language needs a moment, as in the editor.
  if (ensureSyntaxTree(state, state.doc.length, 5000)) state = state.update({}).state;
  const press: StateCommand = insertNewlineAndIndent;
  press({ state, dispatch: (tr) => (state = tr.state) });
  const { head } = state.selection.main;
  return `${state.sliceDoc(0, head)}|${state.sliceDoc(head)}`;
}

test('Enter before the language is there goes by the brackets', () => {
  assert.equal(enter('  price() {|\n    return 1;\n  }'), '  price() {\n    |\n    return 1;\n  }');
  assert.equal(enter('  go({|})'), '  go({\n    |\n  })');
  assert.equal(enter('one(\n\ttwo,|', '\t'), 'one(\n\ttwo,\n\t|');
  assert.equal(enter('  plain words|'), '  plain words\n  |');
  assert.equal(enter('|'), '\n|');
  // A closing bracket that was just typed on a line of its own.
  const closing = EditorState.create({ doc: '  go({\n    a,\n    }', extensions: [byBrackets, indentUnit.of('  ')] });
  assert.equal(getIndentation(closing, closing.doc.line(3).from), 2);
  const empty = EditorState.create({ doc: '  go({\n    }', extensions: [byBrackets, indentUnit.of('  ')] });
  assert.equal(getIndentation(empty, empty.doc.line(2).from), 2);
});

test('with a language it is the language that says so', async () => {
  const known = await languageOf('boat.ts', '')?.load();
  const text = 'switch (a) {\n  case 1:|\n}';
  assert.equal(enter(text), 'switch (a) {\n  case 1:\n  |\n}');
  assert.equal(enter(text, '  ', known), 'switch (a) {\n  case 1:\n    |\n}');
});
