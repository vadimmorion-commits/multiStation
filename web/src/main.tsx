import {createRoot} from 'react-dom/client';
import App from './App.tsx';
import { ApiError } from './api';
import { LockGate } from './components/LockGate';
import { humanizeError } from './lib/humanError';
import './index.css';

// Страховка: необработанный сбой запроса к узлу (узел недоступен, 4xx на фоновой проверке) не должен попадать
// в консоль как ошибка и пугать пользователя. Подробности остаются в console.debug и в журнале сбоев.
window.addEventListener('unhandledrejection', (ev) => {
  const r = ev.reason;
  const network = r instanceof TypeError && /failed to fetch|networkerror|load failed/i.test(String(r.message));
  if (r instanceof ApiError || network) {
    ev.preventDefault();
    humanizeError(r);
  }
});

createRoot(document.getElementById('root')!).render(
  <LockGate>
    <App />
  </LockGate>,
);
