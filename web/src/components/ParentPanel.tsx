import React, { useCallback, useEffect, useState } from 'react';
import { nodeApi, Lang } from '../api';
import { notifyError } from '../lib/notify';

/** Родительский режим: пароль в отдельном хранилище, вход/выход, роль устройства. */
export const ParentPanel: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const [st, setSt] = useState<any>(null);
  const [role, setRole] = useState('adult');
  const [pw, setPw] = useState('');
  const [oldPw, setOldPw] = useState('');

  const load = useCallback(() => {
    nodeApi('/api/parent').then(setSt).catch(() => {});
    nodeApi('/api/roles/policy').then((r) => setRole(r.policy?.role || 'adult')).catch(() => {});
  }, []);
  useEffect(load, [load]);

  const run = (p: Promise<any>, ok: string) =>
    p
      .then(() => {
        setPw('');
        setOldPw('');
        onNotify(ok);
        load();
      })
      .catch((e) => notifyError(e, 'save'));

  if (!st) return null;
  return (
    <section className="ms-card p-6 space-y-3" data-testid="parent-panel">
      <h2 className="text-sm font-semibold text-[var(--text-primary)]">
        {ru ? 'Родительский режим' : 'Parent mode'}
      </h2>
      <p className="text-xs text-[var(--text-secondary)]">
        {ru ? 'Роль этого устройства: ' : 'Role of this device: '}
        <b>{role === 'child' ? (ru ? 'ребёнок' : 'child') : ru ? 'взрослый' : 'adult'}</b>
        {' · '}
        {st.unlocked ? (ru ? 'вы вошли как родитель' : 'parent signed in') : ru ? 'родитель не вошёл' : 'parent signed out'}
      </p>
      {st.vault_missing && (
        <p className="text-xs text-[var(--status-warn)]">
          {ru
            ? 'Хранилище пароля пропало. Восстановите его с другого устройства семьи; без него роль не меняется.'
            : 'The password vault is missing. Restore it from another family device.'}
        </p>
      )}

      {!st.has_password && (
        <div className="flex flex-wrap gap-2 items-center">
          <input type="password" className="ms-input" placeholder={ru ? 'Новый пароль родителя (от 6 знаков)' : 'New parent password'} value={pw} onChange={(e) => setPw(e.target.value)} />
          <button type="button" className="ms-btn-primary text-xs" onClick={() => run(nodeApi('/api/parent/password', 'POST', { password: pw }), ru ? 'Пароль родителя задан' : 'Password set')}>
            {ru ? 'Задать пароль' : 'Set password'}
          </button>
        </div>
      )}

      {st.has_password && !st.unlocked && !st.vault_missing && (
        <div className="flex flex-wrap gap-2 items-center">
          <input type="password" className="ms-input" placeholder={ru ? 'Пароль родителя' : 'Parent password'} value={pw} onChange={(e) => setPw(e.target.value)} />
          <button type="button" className="ms-btn-primary text-xs" onClick={() => run(nodeApi('/api/parent/unlock', 'POST', { password: pw }), ru ? 'Вы вошли как родитель' : 'Signed in')}>
            {ru ? 'Войти как родитель' : 'Sign in as parent'}
          </button>
        </div>
      )}

      {st.has_password && st.unlocked && (
        <div className="space-y-3">
          <div className="flex flex-wrap gap-2 items-center">
            <select className="ms-input" aria-label={ru ? 'Роль устройства' : 'Device role'} value={role} onChange={(e) => setRole(e.target.value)}>
              <option value="adult">{ru ? 'Взрослый' : 'Adult'}</option>
              <option value="child">{ru ? 'Ребёнок' : 'Child'}</option>
            </select>
            <button type="button" className="ms-btn-primary text-xs" onClick={() => run(nodeApi('/api/roles/policy', 'PUT', { role }), ru ? 'Роль сохранена' : 'Role saved')}>
              {ru ? 'Применить роль' : 'Apply role'}
            </button>
            <button type="button" className="ms-btn-secondary text-xs" onClick={() => run(nodeApi('/api/parent/lock', 'POST', {}), ru ? 'Вы вышли из режима родителя' : 'Signed out')}>
              {ru ? 'Выйти из режима родителя' : 'Sign out'}
            </button>
          </div>
          <div className="flex flex-wrap gap-2 items-center">
            <input type="password" className="ms-input" placeholder={ru ? 'Новый пароль' : 'New password'} value={pw} onChange={(e) => setPw(e.target.value)} />
            <button type="button" className="ms-btn-secondary text-xs" onClick={() => run(nodeApi('/api/parent/password', 'POST', { password: pw, old_password: oldPw || undefined }), ru ? 'Пароль изменён' : 'Password changed')}>
              {ru ? 'Сменить пароль' : 'Change password'}
            </button>
          </div>
        </div>
      )}
    </section>
  );
};
