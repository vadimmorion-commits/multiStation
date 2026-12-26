import React, { useEffect, useRef, useState } from 'react';
import { ApiError, nodeApi } from '../api';
import { useDeviceRole } from '../lib/deviceRole';
import { errorText } from '../lib/humanError';
import { Lang } from '../types';
import { Icon } from './Icons';
import { SoftNotice } from './SoftNotice';

interface VideoSource {
  id: number;
  name: string;
  url: string;
}

interface SourcesState {
  sources: VideoSource[];
  active_id: number | null;
}

interface ImportResult {
  added: number;
  skipped: { n: number; reason: string }[];
}

// Пределы повторяют узел (src/video_sources.rs): он проверяет их сам, здесь только чтобы не читать лишнее.
const MAX_FILE_BYTES = 256 * 1024;

const ERRORS: Record<string, { ru: string; en: string }> = {
  video_bad_name: { ru: 'Укажите название источника (без служебных символов).', en: 'Enter a source name (no control characters).' },
  video_bad_url: {
    ru: 'Адрес должен начинаться с http:// или https:// и не содержать пробелов.',
    en: 'The address must start with http:// or https:// and contain no spaces.',
  },
  video_too_long: { ru: 'Название — до 100 знаков, адрес — до 2048.', en: 'Name: up to 100 characters, address: up to 2048.' },
  video_duplicate: { ru: 'Такой адрес уже есть в списке.', en: 'This address is already in the list.' },
  video_limit: { ru: 'Список заполнен: не больше 200 источников.', en: 'The list is full: 200 sources at most.' },
  video_file_too_large: { ru: 'Файл больше 256 КБ.', en: 'The file is larger than 256 KB.' },
  video_file_too_many: { ru: 'В файле больше 1000 записей.', en: 'The file has more than 1000 entries.' },
  video_file_bad_json: { ru: 'Не получилось прочитать файл: это не JSON-массив.', en: 'Could not read the file: it is not a JSON array.' },
  video_file_playlist: {
    ru: 'Это плейлист M3U (список каналов), а не список источников. Добавьте адрес самого плейлиста.',
    en: 'This is an M3U playlist (a channel list), not a list of sources. Add the address of the playlist itself.',
  },
};

const REASONS: Record<string, { ru: string; en: string }> = {
  duplicate: { ru: 'уже есть в списке', en: 'already in the list' },
  bad_url: { ru: 'не адрес http/https', en: 'not an http/https address' },
  bad_name: { ru: 'недопустимое название', en: 'invalid name' },
  bad_item: { ru: 'нет адреса или неверный вид записи', en: 'no address or wrong entry shape' },
  too_long: { ru: 'слишком длинное название или адрес', en: 'name or address is too long' },
  limit: { ru: 'список заполнен (200)', en: 'the list is full (200)' },
};

/** Свои источники видео этого устройства. Ребёнку узел их не отдаёт, здесь — только спокойная подсказка. */
export const VideoSourcesPanel: React.FC<{ lang: Lang }> = ({ lang }) => {
  const child = useDeviceRole().child;
  const ru = lang === 'ru';
  const t = (r: string, e: string) => (ru ? r : e);

  const [data, setData] = useState<SourcesState | null>(null);
  const [loadError, setLoadError] = useState('');
  const [refused, setRefused] = useState(false);
  /** null — форма закрыта; 0 — новый источник; иначе id изменяемого. */
  const [editing, setEditing] = useState<number | null>(null);
  const [name, setName] = useState('');
  const [url, setUrl] = useState('');
  const [formError, setFormError] = useState('');
  const [error, setError] = useState('');
  const [result, setResult] = useState<ImportResult | null>(null);
  const [confirmId, setConfirmId] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);

  const explain = (e: unknown, context: 'load' | 'save' | 'delete'): string => {
    const code = e instanceof ApiError ? e.code : '';
    if (code === 'child_forbidden') setRefused(true);
    const known = ERRORS[code];
    return known ? (ru ? known.ru : known.en) : errorText(e, context);
  };

  const load = () => {
    setLoadError('');
    nodeApi('/api/video-sources')
      .then((d: SourcesState) => setData(d))
      .catch((e) => setLoadError(explain(e, 'load')));
  };

  useEffect(() => {
    setRefused(false);
    setData(null);
    setEditing(null);
    setResult(null);
    setError('');
    if (!child) load();
  }, [child]);

  const closeForm = () => {
    setEditing(null);
    setName('');
    setUrl('');
    setFormError('');
  };

  const openForm = (s?: VideoSource) => {
    setEditing(s ? s.id : 0);
    setName(s ? s.name : '');
    setUrl(s ? s.url : '');
    setFormError('');
    setResult(null);
  };

  /** Изменение списка: ответ узла — новое состояние. */
  const send = async (path: string, method: string, body: unknown, onError: (e: unknown) => void) => {
    setBusy(true);
    setError('');
    try {
      const next = await nodeApi(path, method, body);
      setData({ sources: next.sources, active_id: next.active_id });
      return next;
    } catch (e) {
      onError(e);
      return null;
    } finally {
      setBusy(false);
    }
  };

  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    setFormError('');
    const path = editing ? `/api/video-sources/${editing}` : '/api/video-sources';
    const ok = await send(path, editing ? 'PUT' : 'POST', { name, url }, (err) => setFormError(explain(err, 'save')));
    if (ok) closeForm();
  };

  const remove = async (id: number) => {
    const ok = await send(`/api/video-sources/${id}`, 'DELETE', undefined, (e) => setError(explain(e, 'delete')));
    setConfirmId(null);
    if (ok && editing === id) closeForm();
  };

  const importFile = async (file: File) => {
    setResult(null);
    setError('');
    if (file.size > MAX_FILE_BYTES) {
      setError(ru ? ERRORS.video_file_too_large.ru : ERRORS.video_file_too_large.en);
      return;
    }
    let content: string;
    try {
      content = await file.text();
    } catch {
      setError(t('Не получилось прочитать файл.', 'Could not read the file.'));
      return;
    }
    const next = await send('/api/video-sources/import', 'POST', { content }, (e) => setError(explain(e, 'save')));
    if (next) setResult({ added: next.added, skipped: next.skipped });
  };

  const skippedByReason = new Map<string, number[]>();
  result?.skipped.forEach((s) => skippedByReason.set(s.reason, [...(skippedByReason.get(s.reason) ?? []), s.n]));

  const header = (
    <div className="space-y-1">
      <h2 className="text-base font-semibold text-[var(--text-primary)]">{t('Источники видео', 'Video sources')}</h2>
      <p className="text-xs text-[var(--text-secondary)]">
        {t(
          'Свои адреса (видео, плейлисты, потоки) для раздела «Кинотеатр». Хранятся только на этом устройстве, готовых ссылок нет; по адресу обращаются, только когда вы его открываете.',
          'Your own addresses (videos, playlists, streams) for the Cinema section. Stored on this device only, none are bundled; an address is contacted only when you open it.',
        )}
      </p>
    </div>
  );

  if (child || refused) {
    return (
      <section className="ms-card p-5 sm:p-6 space-y-4" data-testid="video-sources">
        {header}
        <SoftNotice kind="info" testId="child-notice-video-sources">
          {t('Это детский профиль. Источники видео настраивает взрослый.', 'This is a child profile. Video sources are set up by an adult.')}
        </SoftNotice>
      </section>
    );
  }

  return (
    <section className="ms-card p-5 sm:p-6 space-y-4" data-testid="video-sources">
      {header}

      {loadError && (
        <SoftNotice>
          {loadError}{' '}
          <button type="button" onClick={load} className="underline cursor-pointer">
            {t('Повторить', 'Retry')}
          </button>
        </SoftNotice>
      )}
      {!data && !loadError && <p className="text-xs text-[var(--text-muted)]">{t('Загрузка…', 'Loading…')}</p>}

      {data && (
        <>
          {data.sources.length > 0 && (
            <label className="block space-y-1.5">
              <span className="text-xs font-medium text-[var(--text-secondary)]">{t('Активный источник', 'Active source')}</span>
              <select
                className="ms-input text-sm"
                value={data.active_id ?? ''}
                disabled={busy}
                onChange={(e) =>
                  send('/api/video-sources/active', 'PUT', { id: e.target.value ? Number(e.target.value) : null }, (err) =>
                    setError(explain(err, 'save')),
                  )
                }
              >
                <option value="">{t('— не выбран —', '— none —')}</option>
                {data.sources.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name}
                  </option>
                ))}
              </select>
            </label>
          )}

          <div className="flex flex-wrap items-center gap-2">
            <button type="button" onClick={() => openForm()} className="ms-btn-primary text-xs">
              <Icon name="plus" size={14} />
              <span>{t('Добавить источник', 'Add source')}</span>
            </button>
            <button type="button" disabled={busy} onClick={() => fileRef.current?.click()} className="ms-btn-secondary text-xs disabled:opacity-50">
              <Icon name="upload" size={14} />
              <span>{t('Импорт из файла', 'Import from file')}</span>
            </button>
            <input
              ref={fileRef}
              type="file"
              accept=".json,.txt,application/json,text/plain"
              className="hidden"
              data-testid="video-sources-file"
              onChange={(e) => {
                const file = e.target.files?.[0];
                // Сброс, чтобы тот же файл можно было выбрать ещё раз.
                e.target.value = '';
                if (file) void importFile(file);
              }}
            />
          </div>
          <p className="text-[11px] text-[var(--text-muted)] break-words">
            {t(
              'Файл — JSON-массив вида [{"name": "…", "url": "…"}] или текст: по одному адресу на строку, можно «название | адрес». До 256 КБ, в списке до 200 источников.',
              'The file is a JSON array like [{"name": "…", "url": "…"}] or plain text with one address per line, optionally "name | address". Up to 256 KB, 200 sources in the list.',
            )}
          </p>

          {error && <SoftNotice>{error}</SoftNotice>}
          {result && (
            <SoftNotice kind={result.skipped.length ? 'warn' : 'info'} testId="video-sources-import-result">
              <div>
                {t(`Добавлено: ${result.added}. Пропущено: ${result.skipped.length}.`, `Added: ${result.added}. Skipped: ${result.skipped.length}.`)}
              </div>
              {[...skippedByReason].map(([reason, numbers]) => (
                <div key={reason}>
                  {(ru ? REASONS[reason]?.ru : REASONS[reason]?.en) ?? reason}: {numbers.length} (
                  {t('№ в файле', 'entry no.')} {numbers.slice(0, 10).join(', ')}
                  {numbers.length > 10 ? '…' : ''})
                </div>
              ))}
            </SoftNotice>
          )}

          {editing !== null && (
            <form
              onSubmit={save}
              noValidate
              aria-label={editing ? t('Изменение источника', 'Edit source') : t('Новый источник', 'New source')}
              className="rounded-xl border border-[var(--accent)]/40 bg-[var(--bg-elevated)] p-4 space-y-3"
            >
              <label className="block space-y-1.5">
                <span className="text-xs font-medium text-[var(--text-secondary)]">{t('Название', 'Name')}</span>
                <input type="text" value={name} maxLength={100} autoFocus onChange={(e) => setName(e.target.value)} className="ms-input text-sm" />
              </label>
              <label className="block space-y-1.5">
                <span className="text-xs font-medium text-[var(--text-secondary)]">{t('Адрес', 'Address')}</span>
                <input
                  type="text"
                  inputMode="url"
                  autoComplete="off"
                  autoCapitalize="off"
                  spellCheck={false}
                  value={url}
                  onChange={(e) => setUrl(e.target.value)}
                  className="ms-input text-sm font-mono"
                />
              </label>
              <p className="text-[11px] leading-relaxed text-[var(--text-secondary)]" data-testid="msx-howto">
                {t(
                  'Портал Media Station X: впишите тот же адрес, что вводите на телевизоре (например, example.com), сохраните и нажмите «Смотреть» в «Кинотеатре». Откроется отдельное окно со сторонней веб-версией Media Station X (msx.benzac.de); программа не отвечает за то, что показывает портал.',
                  'Media Station X portal: type the same address you enter on the TV (for example, example.com), save it and press Play in Cinema. A separate window opens with the third-party web version of Media Station X (msx.benzac.de); the app is not responsible for what the portal shows.',
                )}
              </p>
              {formError && <SoftNotice>{formError}</SoftNotice>}
              <div className="flex justify-end gap-2">
                <button type="button" onClick={closeForm} className="ms-btn-ghost text-xs py-2 px-3">
                  {t('Отмена', 'Cancel')}
                </button>
                <button type="submit" disabled={busy} className="ms-btn-primary text-xs disabled:opacity-50">
                  <Icon name="check" size={14} />
                  <span>{editing ? t('Сохранить', 'Save') : t('Добавить', 'Add')}</span>
                </button>
              </div>
            </form>
          )}

          {data.sources.length === 0 ? (
            <div className="py-8 px-4 text-center rounded-xl border border-dashed border-[var(--border-strong)] text-sm text-[var(--text-muted)]">
              {t('Список источников пуст', 'No video sources yet')}
            </div>
          ) : (
            <ul className="divide-y divide-[var(--border-hairline)] border border-[var(--border-hairline)] rounded-xl overflow-hidden">
              {data.sources.map((s) => (
                <li key={s.id} className="p-4 flex flex-col md:flex-row md:items-center justify-between gap-3">
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="text-sm font-semibold text-[var(--text-primary)] truncate">{s.name}</div>
                    <div className="text-xs text-[var(--text-secondary)] truncate font-mono">{s.url}</div>
                  </div>
                  <div className="flex items-center gap-1.5 shrink-0 flex-wrap">
                    <button type="button" onClick={() => openForm(s)} className="ms-btn-ghost text-xs py-1.5 px-2.5">
                      <Icon name="pencil" size={13} />
                      <span>{t('Изменить', 'Edit')}</span>
                    </button>
                    {confirmId === s.id ? (
                      <>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => remove(s.id)}
                          className="px-2.5 py-1.5 rounded-md text-xs font-semibold bg-[var(--status-danger)] text-white cursor-pointer whitespace-nowrap"
                        >
                          {t('Точно удалить', 'Confirm delete')}
                        </button>
                        <button type="button" onClick={() => setConfirmId(null)} className="ms-btn-ghost text-xs py-1.5 px-2">
                          {t('Нет', 'No')}
                        </button>
                      </>
                    ) : (
                      <button
                        type="button"
                        onClick={() => setConfirmId(s.id)}
                        className="ms-btn-ghost text-xs py-1.5 px-2.5"
                        aria-label={t(`Удалить ${s.name}`, `Delete ${s.name}`)}
                      >
                        <Icon name="trash" size={13} />
                        <span>{t('Удалить', 'Delete')}</span>
                      </button>
                    )}
                  </div>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
    </section>
  );
};
