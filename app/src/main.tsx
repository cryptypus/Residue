import { createRoot } from 'react-dom/client';
import { App } from './App';
import { connect } from './api';
import { look, show } from './look';
import './styles.css';

// The stand-in exists only while developing. The built page does not contain it.
if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) connect((await import('../dev/demo')).demo);
show(look.get());
createRoot(document.getElementById('root')!).render(<App />);
