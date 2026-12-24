const about = document.getElementById('about');
try {
  const app = await window.__TAURI__.core.invoke('about');
  document.title = app.name;
  document.getElementById('name').textContent = app.name;
  about.textContent = `The app runs. Rust and SQLite ${app.sqlite} are inside it.`;
} catch (error) {
  about.textContent = `Rust did not answer: ${error}`;
}
