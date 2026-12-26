// What a person does with a page: read it, press something by its name, type into a field.
// Without a timer: the web view makes those of a page that nobody sees slower and slower, up to
// minutes. An answer from Rust comes at once.
const wait = async (ms) => { const end = Date.now() + ms; do await window.__TAURI__.core.invoke('place'); while (Date.now() < end); };
const until = async (what, ms = 120000) => { const end = Date.now() + ms; for (;;) { const it = what(); if (it) return it; if (Date.now() > end) throw new Error(`never: ${what}`); await wait(50); } };
const seen = () => document.body.innerText.replace(/\n+/g, ' | ');
const shows = (text) => until(() => seen().includes(text)).then(seen);
const named = (it) => (it.getAttribute('aria-label') ?? it.innerText ?? '').trim();
const find = (name) => [...document.querySelectorAll('button, a, [role=menuitem], [role=menuitemcheckbox], [role=option]')].find((it) => named(it) === name || named(it).split('\n')[0] === name);
const press = async (name) => {
  const it = await until(() => find(name));
  for (const kind of ['pointerdown', 'pointerup']) it.dispatchEvent(new PointerEvent(kind, { bubbles: true, button: 0, pointerType: 'mouse' }));
  it.click();
  await wait(150);
};
const fill = async (label, text) => {
  const it = await until(() => [...document.querySelectorAll('input, textarea')].find((one) => (one.labels?.[0]?.innerText ?? '').startsWith(label)));
  Object.getOwnPropertyDescriptor(Object.getPrototypeOf(it), 'value').set.call(it, text);
  it.dispatchEvent(new Event('input', { bubbles: true }));
  await wait(50);
};
