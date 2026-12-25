import assert from 'node:assert/strict';
import { test } from 'node:test';
import { lint } from '../tools/lint.ts';

const says = (text: string) => lint('screen.tsx', text).wrong.map((one) => `${one.line}: ${one.says}`);

test('a screen may not decide how things look', () => {
  assert.deepEqual(says(`import './mine.css';
export const One = () => <div className="card"><button style={{ color: 'red' }}>Save</button></div>;
export const Two = () => <Text tone={'#ff0000'} wide={\`calc(100% - 20px)\`}>rgb(1 2 3)</Text>;`), [
    '2: <div> is not for screens. Use Section, Beside or Split.',
    '2: `className` is not for screens. Components decide how things look. If one looks wrong, fix it in packages/ui.',
    '2: <button> is not for screens. Use Act.',
    '2: `style` is not for screens. Components decide how things look. If one looks wrong, fix it in packages/ui.',
    '3: A color is not for screens: "#ff0000". Use a `tone`, or a `tint` for content.',
    '3: A size is not for screens: "calc(100% - 20px)". Components decide about space.',
    '1: A style sheet is not for screens. Only a file with a Canvas may bring one.',
  ]);
});

test('ordinary words, refs and components are left alone', () => {
  assert.deepEqual(says(`export const One = () => <Section title="Issue #4 in 3 days"><Act do={{ label: 'Undo', to: 'node:k29x#event/ev1' }} /><Text>12 px wide, #general and 4 rem</Text></Section>;
const id = 'node:abc#fff/1';`), []);
});

test('the address of the page is not the address of the server', () => {
  assert.match(says('const link = `${location.origin}/node/k29x`;').join(), /useLinks/);
  assert.deepEqual(says('const at = location.pathname;'), []);
});

test('inside a canvas anything goes, and each one is listed', () => {
  const { wrong, canvases } = lint('map.tsx', `import './map.css';
export const Map = () => <Canvas reason="A map" label="Map"><div className="map" style={{ width: '20px' }}><Cell /></div></Canvas>;
// inside a canvas: one cell of the map
const Cell = () => <i className="cell" />;
const Beside = () => <i />;`);
  assert.deepEqual(wrong.map((one) => one.line), [5]);
  assert.deepEqual(canvases.map((one) => [one.line, one.reason]).toSorted(), [[2, 'A map'], [3, 'one cell of the map']]);
});
