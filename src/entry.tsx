import React from 'react';
import {createRoot} from 'react-dom/client';
import {App} from './main';

try {
 const mode=window.localStorage.getItem('fileflow.themeMode');
 const resolved=mode==='dark'?'dark':mode==='system'?(window.matchMedia?.('(prefers-color-scheme: dark)').matches?'dark':'light'):'light';
 document.documentElement.dataset.theme=resolved;
} catch { /* ignore */ }

createRoot(document.getElementById('root')!).render(
 <React.StrictMode>
  <App/>
 </React.StrictMode>,
);
