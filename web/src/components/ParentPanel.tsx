import React, { useCallback, useEffect, useState } from 'react';
import { nodeApi, Lang } from '../api';
import { notifyError } from '../lib/notify';
import { parseRole, reloadDeviceRole } from '../lib/deviceRole';
import { PasswordInput } from './PasswordInput';

/** Родительский режим: пароль в отдельном хранилище, вход/выход, роль устройства. */
export const ParentPanel: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const [st, setSt] = useState<any>(null);
  const [role, setRole] = useState('adult');
  /** Действующая роль узла: выбор в списке меняет её только после «Применить роль». */
  const [savedRole, setSavedRole] = useState('adult');
  const [pw, setPw] = useState('');
  const [oldPw, setOldPw] = useState('');
  /** Ограничения детского профиля: запрещённые папки (по одной в строке) и два разрешения. */
  const [folders, setFolders] = useState('');
  const [allowDevices, setAllowDevices] = useState(false);
  const [allowDelete, setAllowDelete] = useState(false);

  const load = useCallback(() => {
    nodeApi('/api/parent').then(setSt).catch(() => {});
    nodeApi('/api/roles/policy')
      .then((r) => {
        setRole(r.policy?.role || 'adult');
        setSavedRole(r.policy?.role || 'adult');
        const parsed = parseRole(r);
        setFolders(parsed.restrictions.blockedPaths.join('\n'));
        setAllowDevices(parsed.child && parsed.restrictions.allowNewDevices);
        setAllowDelete(parsed.child && parsed.restrictions.allowFileDelete);
      })
      .catch(() => {});
    void reloadDeviceRole();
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
        <b>{savedRole === 'child' ? (ru ? 'ребёнок' : 'child') : ru ? 'взрослый' : 'adult'}</b>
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
          <PasswordInput wrap="relative inline-block" className="ms-input" placeholder={ru ? 'Новый пароль родителя (от 6 знаков)' : 'New parent password'} value={pw} onChange={(e) => setPw(e.target.value)} />
          <button type="button" className="ms-btn-primary text-xs" onClick={() => run(nodeApi('/api/parent/password', 'POST', { password: pw }), ru ? 'Пароль родителя задан' : 'Password set')}>
            {ru ? 'Задать пароль' : 'Set password'}
          </button>
        </div>
      )}

      {st.has_password && !st.unlocked && !st.vault_missing && (
        <div className="flex flex-wrap gap-2 items-center">
          <PasswordInput wrap="relative inline-block" className="ms-input" placeholder={ru ? 'Пароль родителя' : 'Parent password'} value={pw} onChange={(e) => setPw(e.target.value)} />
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
            <button
              type="button"
              className="ms-btn-primary text-xs"
              onClick={() =>
                run(
                  nodeApi('/api/roles/policy', 'PUT', {
                    role,
                    // Список папок сохраняется и у взрослого (там он не действует): родитель переключает роль,
                    // чтобы что-то поменять, и не должен набирать папки заново.
                    restrictions: {
                      blocked_paths: folders
                        .split('\n')
                        .map((f) => f.trim())
                        .filter(Boolean),
                      ...(role === 'child' ? { allow_new_devices: allowDevices, allow_file_delete: allowDelete } : {}),
                    },
                  }),
                  ru ? 'Роль сохранена' : 'Role saved',
                )
              }
            >
              {ru ? 'Применить роль' : 'Apply role'}
            </button>
            <button type="button" className="ms-btn-secondary text-xs" onClick={() => run(nodeApi('/api/parent/lock', 'POST', {}), ru ? 'Вы вышли из режима родителя' : 'Signed out')}>
              {ru ? 'Выйти из режима родителя' : 'Sign out'}
            </button>
          </div>
          {role === 'child' && (
            <div className="space-y-2 rounded-lg bg-[var(--bg-subtle)] p-3" data-testid="child-restrictions">
              <p className="text-xs text-[var(--text-secondary)]">
                {ru
                  ? 'В детском профиле закрыты настройки программы (кроме оформления и звука), вход и защита, резервные копии, обновление программы, создание семьи и вход в другую, выбор папок для поиска, перемещение файлов в корзину. Взрослые действия в чатах (закрепление, очистка и удаление чата у всех) семья от этого устройства не применяет. Вход родителя не снимает ограничения: чтобы что-то изменить, переключите роль на «Взрослый».'
                  : 'A child profile cannot change app settings (except look and sound), sign-in and protection, backups or app updates, create or join a family, choose folders to scan, or move files to the trash. Family devices ignore adult chat actions (pin, clear or delete a chat for everyone) from this device. Signing in as a parent does not lift the limits: switch the role to "Adult" to change something.'}
              </p>
              <label className="text-xs text-[var(--text-secondary)] block">
                {ru ? 'Закрытые папки — по одной в строке:' : 'Closed folders, one per line:'}
                <textarea
                  className="ms-input mt-1 w-full min-h-[64px] font-mono text-xs"
                  aria-label={ru ? 'Закрытые папки' : 'Closed folders'}
                  placeholder={ru ? 'Например, D:\\Работа' : 'For example, D:\\Work'}
                  value={folders}
                  onChange={(e) => setFolders(e.target.value)}
                />
              </label>
              <label className="flex items-center gap-2 text-xs text-[var(--text-secondary)]">
                <input type="checkbox" checked={allowDevices} onChange={(e) => setAllowDevices(e.target.checked)} />
                {ru ? 'Можно подключать новые устройства' : 'May connect new devices'}
              </label>
              <label className="flex items-center gap-2 text-xs text-[var(--text-secondary)]">
                <input type="checkbox" checked={allowDelete} onChange={(e) => setAllowDelete(e.target.checked)} />
                {ru ? 'Можно удалять файлы' : 'May delete files'}
              </label>
              <p className="text-[11px] text-[var(--text-muted)]">
                {ru ? 'Изменения действуют после «Применить роль».' : 'Changes take effect after "Apply role".'}
              </p>
            </div>
          )}
          <div className="flex flex-wrap gap-2 items-center">
            <PasswordInput wrap="relative inline-block" className="ms-input" placeholder={ru ? 'Новый пароль' : 'New password'} value={pw} onChange={(e) => setPw(e.target.value)} />
            <button type="button" className="ms-btn-secondary text-xs" onClick={() => run(nodeApi('/api/parent/password', 'POST', { password: pw, old_password: oldPw || undefined }), ru ? 'Пароль изменён' : 'Password changed')}>
              {ru ? 'Сменить пароль' : 'Change password'}
            </button>
          </div>
        </div>
      )}
    </section>
  );
};
