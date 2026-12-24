import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import './styles.css';
import './workspace.css';
import './glass.css';
import AuxiliaryWindow from './features/productivity/AuxiliaryWindow';
const route = location.hash.slice(1);

ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
  <React.StrictMode>
    {route === 'dock' ? <AuxiliaryWindow dock /> : route.startsWith('sticker-') ? <AuxiliaryWindow /> : <App />}
  </React.StrictMode>,
);
