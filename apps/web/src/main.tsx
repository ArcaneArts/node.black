import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
// Until the client can talk to a server, every build is the made-up one.
import Main from './made-up-start.tsx';

const root = document.getElementById('root');
if (root) createRoot(root).render(<StrictMode><Main /></StrictMode>);

if (import.meta.env.PROD && 'serviceWorker' in navigator) navigator.serviceWorker.register('/sw.js').catch(() => {});
