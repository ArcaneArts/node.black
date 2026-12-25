import { lazy, StrictMode, Suspense } from 'react';
import { createRoot } from 'react-dom/client';

// `--mode made-up` has an organization in memory instead of a server.
const Main = lazy(() => (import.meta.env.MODE === 'made-up' ? import('./made-up-start.tsx') : import('./start.tsx')));

const root = document.getElementById('root');
if (root) createRoot(root).render(<StrictMode><Suspense><Main /></Suspense></StrictMode>);

if (import.meta.env.PROD && 'serviceWorker' in navigator) navigator.serviceWorker.register('/sw.js').catch(() => {});
