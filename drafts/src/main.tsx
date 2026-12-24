import { createRoot } from 'react-dom/client';
import { App } from './app.tsx';
import './shared/theme.css';
import './screens/tree/tree.css';
import './screens/file/file.css';
import './screens/sharing/sharing.css';
import './screens/user/user.css';

document.documentElement.dataset.theme = localStorage.getItem('theme') ?? 'system';
const root = document.getElementById('root');
if (root) createRoot(root).render(<App />);
