import React, { useCallback, useEffect, useState } from 'react';
import * as api from '../api';
import { askProof } from './ProofDialog';
import { FilePick } from './FilePick';

/** «Паспорт семьи»: зашифрованный файл с контактами, заметками, задачами и календарём. */
export const FamilyPassportCard: React.FC<{ lang: string; onNotify: (msg: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const [state, setState] = useState<api.FamilyPassport | null>(null);
  const [file, setFile] = useState<File | null>(null);
  const [code, setCode] = useState('');
  const [result, setResult] = useState('');

  const load = useCallback(() => {
    api
      .fetchPassport()
      .then(setState)
      .catch(() => {});
  }, []);
  useEffect(() => {
    load();
    const timer = window.setInterval(load, 4000);
    return () => window.clearInterval(timer);
  }, [load]);

  if (!state) return null;
  const date = (at: number | null) =>
    at ? new Date(at * 1000).toLocaleDateString(ru ? 'ru-RU' : 'en-GB') : ru ? 'ещё не было' : 'never';
  const fail = (e: any) => onNotify(String(e?.message || e));

  const save = async () => {
    try {
      const passport = await api.exportPassport();
      const bytes = Uint8Array.from(atob(passport.data), (c) => c.charCodeAt(0));
      const url = URL.createObjectURL(new Blob([bytes], { type: 'application/octet-stream' }));
      const a = document.createElement('a');
      a.href = url;
      a.download = passport.file_name;
      document.body.appendChild(a);
      a.click();
      a.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
      onNotify(ru ? 'Файл сохранён в «Загрузки»: перенесите его на флешку' : 'Saved to Downloads: move it to a flash drive');
      load();
    } catch (e) {
      fail(e);
    }
  };

  const restore = async () => {
    if (!file) return;
    const proof = await askProof();
    if (!proof) return;
    try {
      const data = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result).split(',')[1] || '');
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(file);
      });
      const r = await api.restorePassport(data, code.trim(), proof as Record<string, string>);
      const counts = ru
        ? `Добавлено: контактов ${r.contacts}, заметок ${r.notes}, задач ${r.tasks}, событий календаря ${r.calendar}.`
        : `Added: contacts ${r.contacts}, notes ${r.notes}, tasks ${r.tasks}, calendar events ${r.calendar}.`;
      const skipped = r.contacts_skipped
        ? ru
          ? ' Контакты не перенесены: в этой семье они уже есть.'
          : ' Contacts were skipped: this family already has some.'
        : '';
      const devices = (ru ? ' Устройства из паспорта (пригласите заново те, которых нет): ' : ' Devices in the passport: ') + r.devices.join(', ');
      setResult(counts + skipped + devices);
      setCode('');
    } catch (e) {
      fail(e);
    }
  };

  return (
    <div className="ms-card p-4 space-y-3 text-xs" data-testid="family-passport">
      <div className="font-semibold text-[var(--text-primary)]">{ru ? 'Паспорт семьи' : 'Family passport'}</div>
      <p className="text-[var(--text-secondary)]">
        {ru
          ? 'Маленький зашифрованный файл: контакты других семей, заметки, задачи, календарь. Без фото, видео и местоположений. Открывается только кодом восстановления.'
          : 'A small encrypted file: contacts, notes, tasks, calendar. No media or locations. Only the recovery code opens it.'}
      </p>
      {state.has_recovery_code ? (
        <>
          <p data-testid="passport-dates">
            {ru ? 'Копия на этом устройстве: ' : 'Copy on this device: '}
            {date(state.made_at)}
            {' · '}
            {ru ? 'сохранён в файл: ' : 'saved to a file: '}
            {date(state.exported_at)}
          </p>
          <button type="button" className="ms-btn-secondary text-xs min-h-9" data-testid="passport-save" onClick={save}>
            {ru ? 'Сохранить файл' : 'Save the file'}
          </button>
        </>
      ) : (
        <p className="text-[var(--status-warn)]" data-testid="passport-no-code">
          {ru ? 'Сначала создайте код восстановления семьи на главном устройстве.' : 'Create a family recovery code on the main device first.'}
        </p>
      )}
      <div className="pt-2 border-t border-[var(--border-soft)] space-y-2">
        <p className="text-[var(--text-secondary)]">{ru ? 'Восстановить из файла' : 'Restore from a file'}</p>
        <p className="text-[var(--status-warn)]">
          {ru
            ? 'Загружайте только свой файл со своим кодом. Присланный кем-то файл или код может подменить контакты семьи и добавить чужие записи. Восстановление делается на главном устройстве.'
            : 'Load only your own file with your own code. A file or code sent by someone else can replace family contacts and add foreign records. Restore on the main device.'}
        </p>
        <FilePick
          lang={ru ? 'ru' : 'en'}
          chosen={file?.name}
          data-testid="passport-file"
          aria-label={ru ? 'Файл паспорта семьи' : 'Family passport file'}
          onPick={(files) => setFile(files?.[0] || null)}
        />
        <input
          className="ms-input text-xs w-full"
          autoComplete="off"
          data-testid="passport-code"
          value={code}
          onChange={(e) => setCode(e.target.value)}
          placeholder={ru ? 'Код восстановления, с которым сделан файл' : 'Recovery code of this file'}
        />
        <button
          type="button"
          className="ms-btn-secondary text-xs min-h-9"
          data-testid="passport-restore"
          disabled={!file || !code.trim()}
          onClick={restore}
        >
          {ru ? 'Восстановить' : 'Restore'}
        </button>
        {result && <p data-testid="passport-result">{result}</p>}
      </div>
    </div>
  );
};
