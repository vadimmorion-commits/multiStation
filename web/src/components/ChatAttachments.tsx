import React, { useEffect, useRef, useState } from 'react';
import * as api from '../api';
import { useDeviceRole } from '../lib/deviceRole';
import { notifyError } from '../lib/notify';
import { ChatMessage } from '../types';
import { Icon } from './Icons';
import { FilePreview, isImageName } from './FilePreview';

/** Вложение чата: показ в переписке и выбор, съёмка, запись перед отправкой. */

type Attachment = NonNullable<ChatMessage['attachment']>;
type Lang = 'ru' | 'en';

const MAX_BYTES = 100 * 1024 * 1024;
const MAX_VOICE_SECS = 10 * 60;
/** Такие файлы запускаются: перед сохранением предупреждаем. */
const RUNNABLE = /\.(exe|msi|bat|cmd|ps1|vbs|js|jar|scr|lnk|com|apk|reg|hta)$/i;
const isAndroid = () => /Android/i.test(navigator.userAgent);

export function sizeText(bytes: number, lang: Lang): string {
  const units = lang === 'ru' ? ['Б', 'КБ', 'МБ'] : ['B', 'KB', 'MB'];
  let v = bytes;
  let u = 0;
  while (v >= 1024 && u < units.length - 1) {
    v /= 1024;
    u += 1;
  }
  return `${u === 0 ? v : v.toFixed(1)} ${units[u]}`;
}

export const durationText = (secs: number) =>
  `${Math.floor(secs / 60)}:${String(Math.floor(secs % 60)).padStart(2, '0')}`;

export const ChatAttachmentView: React.FC<{
  attachment: Attachment;
  lang: Lang;
}> = ({ attachment: a, lang }) => {
  const ru = lang === 'ru';
  const [local, setLocal] = useState(Boolean(a.local));
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (a.local) setLocal(true);
  }, [a.local]);
  const src = api.attachmentUrl(a.hash!);
  const [preview, setPreview] = useState(false);
  const viewer = preview && (
    <FilePreview src={src} downloadUrl={`${src}?dl=1`} name={a.title} lang={lang} onClose={() => setPreview(false)} />
  );

  const download = (then?: () => void) => {
    setBusy(true);
    api
      .fetchAttachment(a.hash!)
      .then((done) => {
        if (done) {
          setLocal(true);
          then?.();
        }
      })
      .catch((e) => notifyError(e, 'load'))
      .finally(() => setBusy(false));
  };
  const downloadText = busy
    ? ru ? 'Загрузка…' : 'Downloading…'
    : `${ru ? 'Скачать' : 'Download'}${a.size ? ` · ${sizeText(a.size, lang)}` : ''}`;

  if (a.type === 'photo') {
    const thumb = a.thumb ? `data:image/jpeg;base64,${a.thumb}` : local ? src : '';
    return (
      <>
      {viewer}
      <button
        type="button"
        data-testid="chat-att-photo"
        disabled={busy}
        onClick={() => (local ? setPreview(true) : download(() => setPreview(true)))}
        className="block mb-2 rounded-lg overflow-hidden border border-[var(--border-hairline)] bg-[var(--bg-subtle)] cursor-pointer min-w-40"
      >
        {thumb ? (
          <img src={thumb} alt={a.title} className="w-full max-h-52 object-cover" />
        ) : (
          <span className="flex items-center justify-center h-28 text-2xl">📷</span>
        )}
        {!local && (
          <span className="block px-2.5 py-1.5 text-[11px] text-[var(--text-secondary)]">{downloadText}</span>
        )}
      </button>
      </>
    );
  }

  if (a.type === 'voice') {
    return (
      <div className="mb-2 p-2 rounded-lg bg-[var(--bg-subtle)] flex items-center gap-2 text-xs" data-testid="chat-att-voice">
        {local ? (
          <audio controls preload="metadata" src={src} className="max-w-full h-9 w-56" />
        ) : (
          <button type="button" className="ms-btn-secondary text-xs" disabled={busy} onClick={() => download()}>
            ▶ {downloadText}
          </button>
        )}
        {a.duration ? <span className="text-[var(--text-muted)]">{a.duration}</span> : null}
      </div>
    );
  }

  return (
    <div className="mb-2 p-2.5 rounded-lg bg-[var(--bg-subtle)] flex items-center gap-3" data-testid="chat-att-file">
      <Icon name="files" size={18} className="text-[var(--accent)] shrink-0" />
      <div className="min-w-0">
        <div className="text-xs font-semibold break-all">{a.title}</div>
        <div className="text-[11px] text-[var(--text-muted)]">{a.size ? sizeText(a.size, lang) : ''}</div>
        {RUNNABLE.test(a.title) && (
          <div className="text-[11px] text-[var(--status-warn)]">
            {ru ? 'Это программа: открывайте, только если доверяете отправителю' : 'This is a program: open it only if you trust the sender'}
          </div>
        )}
        {viewer}
        {local && isImageName(a.title) && (
          <button type="button" className="text-xs text-[var(--accent)] underline cursor-pointer mr-3" onClick={() => setPreview(true)}>
            {ru ? 'Посмотреть' : 'View'}
          </button>
        )}
        {local ? (
          <a href={`${src}?dl=1`} download={a.title} className="text-xs text-[var(--accent)] underline">
            {ru ? 'Сохранить' : 'Save'}
          </a>
        ) : (
          <button type="button" className="text-xs text-[var(--accent)] underline cursor-pointer" disabled={busy} onClick={() => download()}>
            {downloadText}
          </button>
        )}
      </div>
    </div>
  );
};

/** Уменьшенная копия фото (base64 JPEG) для ленты; null — браузер не смог разобрать картинку. */
async function makeThumb(file: Blob): Promise<string | null> {
  try {
    const bitmap = await createImageBitmap(file);
    const k = Math.min(1, 320 / Math.max(bitmap.width, bitmap.height));
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.round(bitmap.width * k));
    canvas.height = Math.max(1, Math.round(bitmap.height * k));
    const ctx = canvas.getContext('2d');
    if (!ctx) return null;
    // Прозрачные участки в JPEG стали бы чёрными.
    ctx.fillStyle = '#fff';
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    bitmap.close();
    return canvas.toDataURL('image/jpeg', 0.7).split(',')[1] || null;
  } catch {
    return null;
  }
}

interface Pending {
  kind: 'photo' | 'file' | 'voice';
  blob: Blob;
  name: string;
  seconds?: number;
  thumb?: string;
  url: string;
}

export const ChatAttachComposer: React.FC<{
  chatId: string;
  lang: Lang;
  /** Отправить сообщение с уже загруженным вложением и подписью из поля ввода. */
  onSend: (attachment: Attachment) => void;
  onNotify: (msg: string) => void;
}> = ({ chatId, lang, onSend, onNotify }) => {
  const ru = lang === 'ru';
  const child = useDeviceRole().child;
  const [pending, setPending] = useState<Pending | null>(null);
  const [progress, setProgress] = useState<number | null>(null);
  const [recording, setRecording] = useState<number | null>(null);
  const recorderRef = useRef<MediaRecorder | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const photoRef = useRef<HTMLInputElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const cameraRef = useRef<HTMLInputElement>(null);

  const drop = () => {
    abortRef.current?.abort();
    abortRef.current = null;
    setProgress(null);
    setPending((p) => {
      if (p) URL.revokeObjectURL(p.url);
      return null;
    });
  };
  const stopRecorder = (keep: boolean) => {
    const rec = recorderRef.current;
    recorderRef.current = null;
    if (!rec) return;
    if (!keep) rec.onstop = null;
    if (rec.state !== 'inactive') rec.stop();
    rec.stream.getTracks().forEach((t) => t.stop());
    setRecording(null);
  };
  // Другой чат — выбранное и запись не переносятся.
  useEffect(() => () => { stopRecorder(false); drop(); }, [chatId]);
  useEffect(() => {
    if (recording === null) return;
    if (recording >= MAX_VOICE_SECS) {
      stopRecorder(true);
      return;
    }
    const timer = setTimeout(() => setRecording((s) => (s === null ? s : s + 1)), 1000);
    return () => clearTimeout(timer);
  }, [recording]);

  const tooBig = () => onNotify(ru ? 'Файл больше 100 МБ, отправить его в чат нельзя' : 'The file is over 100 MB');

  const pick = async (e: React.ChangeEvent<HTMLInputElement>, photo: boolean) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    if (file.size > MAX_BYTES) return tooBig();
    drop();
    let kind: Pending['kind'] = 'file';
    let thumb: string | undefined;
    if (photo || /^image\/(jpeg|png|gif|webp)$/.test(file.type)) {
      const made = await makeThumb(file);
      if (made && /^image\/(jpeg|png|gif|webp)$/.test(file.type)) {
        kind = 'photo';
        thumb = made;
      }
    }
    if (kind === 'file' && child) {
      onNotify(ru ? 'В детском профиле можно отправлять только фото и голосовые' : 'A child can send only photos and voice messages');
      return;
    }
    setPending({ kind, blob: file, name: file.name, thumb, url: URL.createObjectURL(file) });
  };

  const record = async () => {
    drop();
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      const rec = new MediaRecorder(stream);
      const parts: Blob[] = [];
      const started = Date.now();
      rec.ondataavailable = (ev) => {
        if (ev.data.size) parts.push(ev.data);
      };
      rec.onstop = () => {
        const blob = new Blob(parts, { type: rec.mimeType || 'audio/webm' });
        if (!blob.size) return;
        const seconds = Math.max(1, Math.round((Date.now() - started) / 1000));
        setPending({ kind: 'voice', blob, name: 'voice.webm', seconds, url: URL.createObjectURL(blob) });
      };
      rec.start();
      recorderRef.current = rec;
      setRecording(0);
    } catch {
      onNotify(ru ? 'Нет доступа к микрофону. Разрешите его для программы.' : 'No access to the microphone. Allow it for the app.');
    }
  };

  const send = () => {
    if (!pending || progress !== null) return;
    const ctl = new AbortController();
    abortRef.current = ctl;
    setProgress(0);
    api
      .uploadAttachment(chatId, pending.blob, { kind: pending.kind, name: pending.name, duration: pending.seconds }, setProgress, ctl.signal)
      .then((up) => {
        onSend({
          type: pending.kind,
          title: up.name,
          meta: sizeText(up.size, lang),
          hash: up.hash,
          size: up.size,
          thumb: pending.thumb,
          duration: pending.seconds ? durationText(pending.seconds) : undefined,
          local: true,
        });
        drop();
      })
      .catch((e) => {
        if (ctl.signal.aborted) return;
        setProgress(null);
        notifyError(e, 'upload');
      });
  };

  const tool = 'ms-btn-ghost p-2 inline-flex items-center gap-1 text-xs';
  return (
    <div className="space-y-2">
      <input ref={photoRef} type="file" accept="image/*" className="hidden" data-testid="chat-att-photo-input" onChange={(e) => void pick(e, true)} />
      <input ref={cameraRef} type="file" accept="image/*" capture="environment" className="hidden" onChange={(e) => void pick(e, true)} />
      <input ref={fileRef} type="file" className="hidden" data-testid="chat-att-file-input" onChange={(e) => void pick(e, false)} />

      {pending && (
        <div className="p-2.5 rounded-lg bg-[var(--bg-subtle)] space-y-2" data-testid="chat-att-preview">
          {pending.kind === 'photo' && <img src={pending.url} alt={pending.name} className="max-h-40 rounded-md mx-auto" />}
          {pending.kind === 'voice' && <audio controls src={pending.url} className="w-full h-9" />}
          <div className="text-xs text-[var(--text-secondary)] break-all">
            {pending.kind === 'voice'
              ? `${ru ? 'Голосовое' : 'Voice'} · ${durationText(pending.seconds || 0)}`
              : `${pending.name} · ${sizeText(pending.blob.size, lang)}`}
          </div>
          {progress !== null && <progress className="w-full h-1.5" max={1} value={progress} />}
          <div className="grid grid-cols-2 gap-2">
            <button type="button" className="ms-btn-primary text-xs h-10 justify-center" data-testid="chat-att-send" disabled={progress !== null} onClick={send}>
              {ru ? 'Отправить' : 'Send'}
            </button>
            <button type="button" className="ms-btn-secondary text-xs h-10 justify-center" onClick={drop}>
              {ru ? 'Отмена' : 'Cancel'}
            </button>
          </div>
        </div>
      )}

      {recording !== null ? (
        <div className="p-2.5 rounded-lg bg-[var(--bg-subtle)] space-y-2">
          <div className="text-xs text-[var(--status-danger)]">
            ● {ru ? 'Идёт запись' : 'Recording'} {durationText(recording)}
          </div>
          <div className="grid grid-cols-2 gap-2">
            <button type="button" className="ms-btn-primary text-xs h-10 justify-center" onClick={() => stopRecorder(true)}>
              {ru ? 'Готово' : 'Done'}
            </button>
            <button type="button" className="ms-btn-secondary text-xs h-10 justify-center" onClick={() => stopRecorder(false)}>
              {ru ? 'Отмена' : 'Cancel'}
            </button>
          </div>
        </div>
      ) : (
        <div className="flex items-center gap-1">
          <button type="button" className={tool} onClick={() => photoRef.current?.click()} data-testid="chat-att-photo-btn">
            🖼 {ru ? 'Фото' : 'Photo'}
          </button>
          {isAndroid() && (
            <button type="button" className={tool} onClick={() => cameraRef.current?.click()}>
              📷 {ru ? 'Камера' : 'Camera'}
            </button>
          )}
          {!child && (
            <button type="button" className={tool} onClick={() => fileRef.current?.click()} data-testid="chat-att-file-btn">
              <Icon name="paperclip" size={14} /> {ru ? 'Файл' : 'File'}
            </button>
          )}
          <button type="button" className={tool} onClick={() => void record()}>
            🎤 {ru ? 'Голос' : 'Voice'}
          </button>
        </div>
      )}
    </div>
  );
};
