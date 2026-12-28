import { localDateKey } from './lib/dates';
import { LocalMediaItem } from './api';
import { MusicTrack, PhotoItem, VideoItem } from './types';

/** Размер файла для подписи. */
export function formatBytes(bytes: number): string {
  if (!bytes) return '';
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} ГБ`;
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} МБ`;
  return `${Math.max(1, Math.round(bytes / 1024))} КБ`;
}

function lastSegment(path: string): string {
  const parts = path.replace(/\\/g, '/').split('/').filter(Boolean);
  return parts[parts.length - 1] || '';
}

function stripExt(name: string): string {
  return name.replace(/\.[^.\\/]+$/, '');
}

function extOf(name: string): string {
  const m = name.match(/\.([^.\\/]+)$/);
  return m ? m[1].toUpperCase() : '';
}

function isoDate(mtime: number | undefined, createdAt: string): string {
  if (mtime && mtime > 0) return localDateKey(new Date(mtime * 1000)); // местный день, а не день по Гринвичу
  return (createdAt || '').slice(0, 10);
}

/** Путь файла для дерева папок: папка + имя файла (последний сегмент отбрасывается при построении дерева). */
function filePath(m: LocalMediaItem): string | undefined {
  return m.folder ? `${m.folder}\\${m.title}` : undefined;
}

export function mapLocalVideo(m: LocalMediaItem, ru: boolean): VideoItem {
  return {
    id: m.id,
    title: stripExt(m.title),
    subtitle: m.folder ? lastSegment(m.folder) : '',
    folder: m.folder ? lastSegment(m.folder) : '',
    fullPath: filePath(m),
    dateIso: isoDate(m.mtime, m.created_at),
    durationSec: m.duration && m.duration > 0 ? Math.round(m.duration) : 0,
    progressSec: 0,
    resolution: '',
    codec: extOf(m.title),
    size: formatBytes(m.size),
    sizeBytes: m.size,
    // Готовое превью (на Android — от самой системы) вместо разбора видео в окне.
    poster: m.cover_url || '',
    videoUrl: m.stream_url,
    audioTracks: [ru ? 'Оригинал' : 'Original'],
    subtitleTracks: [{ id: 'off', label: ru ? 'Выключены' : 'Off', sampleLine: '' }],
    sourceDevice: '',
    sourceKind: 'local',
    isLocalFile: true,
  };
}

export function mapLocalTrack(m: LocalMediaItem): MusicTrack {
  return {
    id: m.id,
    title: (m.tag_title || '').trim() || stripExt(m.title),
    artist: (m.artist || '').trim(),
    album: (m.album || '').trim(),
    folder: m.folder ? lastSegment(m.folder) : '',
    fullPath: filePath(m),
    dateIso: isoDate(m.mtime, m.created_at),
    size: formatBytes(m.size),
    sizeBytes: m.size,
    durationSec: m.duration && m.duration > 0 ? Math.round(m.duration) : 0,
    format: extOf(m.title),
    bitrate: '',
    cover: m.cover_url || '',
    audioUrl: m.stream_url,
    baseFreq: 220,
    sourceKind: 'local',
    isLocalFile: true,
  };
}

export function mapFramePhotoItem(p: { path?: string; name?: string; folder?: string; size?: number; mtime?: number; document?: boolean }, rawUrl: (path: string) => string): PhotoItem {
  const path = String(p?.path || '');
  const norm = path.replace(/\\/g, '/');
  const dir = norm.slice(0, Math.max(0, norm.lastIndexOf('/')));
  const iso = p?.mtime ? new Date(p.mtime * 1000).toISOString().slice(0, 10) : '';
  return {
    id: path,
    title: p?.name || lastSegment(path),
    // Android отдаёт папку отдельно (из content://-адреса её не вывести): «DCIM/Camera».
    album: lastSegment(p?.folder || dir),
    folder: lastSegment(p?.folder || dir),
    fullPath: path.startsWith('content:')
      ? p?.folder ? `${p.folder}/${p.name || lastSegment(path)}` : undefined
      : path.includes('/') || path.includes('\\') ? path : undefined,
    date: iso,
    dateIso: iso,
    size: formatBytes(p?.size || 0),
    sizeBytes: p?.size || 0,
    dimensions: '',
    camera: '',
    src: rawUrl(path),
    thumb: `${rawUrl(path)}&thumb=1`,
    sharedWithFamily: false,
    sha256: '',
    sourceKind: 'local',
    isLocalFile: true,
    isDocument: Boolean(p?.document),
  };
}
