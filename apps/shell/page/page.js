const { invoke } = window.__TAURI__.core;
const about = document.getElementById('about');
try {
  const app = await invoke('about');
  document.title = app.name;
  document.getElementById('name').textContent = app.name;
  about.textContent = `The app runs. Rust and SQLite ${app.sqlite} are inside it.`;
} catch (error) {
  about.textContent = `Rust did not answer: ${error}`;
}
