import type { Language } from '../i18n';

export type Platform = 'kw' | 'kg' | 'tx' | 'wy' | 'mg';
export type Quality = 'flac24bit' | 'flac' | '320k' | '128k';
export type Appearance = 'system' | 'light' | 'dark';
export type PlayStatus = 'idle' | 'resolving' | 'playing' | 'paused' | 'failed';
export type PlayMode = 'listloop' | 'singleloop' | 'shuffle';
export type DownloadStatus = 'waiting' | 'running' | 'tagging' | 'paused' | 'completed' | 'error';

export interface QualityInfo {
  type: Quality;
  size?: string | null;
  hash?: string | null;
}

export interface Track {
  id: string;
  source: Platform;
  songmid: string;
  name: string;
  singer: string;
  albumName: string;
  albumId: string;
  interval: string;
  durationSecs: number;
  picUrl?: string | null;
  qualities: QualityInfo[];
  hash?: string | null;
  copyrightId?: string | null;
  strMediaMid?: string | null;
  songId?: string | null;
  lrcUrl?: string | null;
}

export interface LyricBundle {
  lyric: string;
  tlyric: string;
  rlyric: string;
  lxlyric: string;
}

export interface AttemptTrace {
  sourceName: string;
  platform: Platform;
  quality: Quality;
  failureKind: string;
  httpStatus?: number | null;
  detail: string;
}

export interface PlaybackFailure {
  code: string;
  summary: string;
  summaryEn: string;
  attempts: AttemptTrace[];
  actions: string[];
}

export interface PlayerSnapshot {
  status: PlayStatus;
  track: Track | null;
  lyric: LyricBundle;
  progress: number;
  duration: number;
  volume: number;
  playMode: PlayMode;
  resolvingSource?: string | null;
  resolvedSourceName?: string | null;
  resolvedQuality?: Quality | null;
  streamUrl?: string | null;
  failure?: PlaybackFailure | null;
  queueIndex: number;
  queueLen: number;
}

export interface DownloadTask {
  id: string;
  track: Track;
  targetQuality: Quality;
  resolvedQuality?: Quality | null;
  resolvedSourceName?: string | null;
  status: DownloadStatus;
  progress: number;
  downloadedBytes: number;
  totalBytes: number;
  speedBps: number;
  filePath: string;
  errorMessage?: string | null;
  createdAt: number;
  updatedAt: number;
}

export interface AppSettings {
  downloadDir: string;
  language: Language;
  appearance: Appearance;
  playQuality: Quality;
  downloadQuality: Quality;
}

export interface SourceSyncSnapshot {
  state: 'idle' | 'syncing' | 'probing' | 'ready' | 'error';
  totalScripts: number;
  healthySources: number;
  healthyByPlatform: Record<string, number>;
  lastSyncAt?: number | null;
  message: string;
}

export interface BootstrapResponse {
  settings: AppSettings;
  saved: Track[];
  downloads: DownloadTask[];
  player: PlayerSnapshot;
  sources: SourceSyncSnapshot;
  openApiUrl?: string | null;
  openApiToken?: string | null;
  version: string;
}

export type ServerEvent =
  | { type: 'player'; payload: PlayerSnapshot }
  | { type: 'download'; payload: DownloadTask }
  | { type: 'download_removed'; payload: { ids: string[] } }
  | { type: 'saved_updated'; payload: { count: number } }
  | { type: 'settings'; payload: AppSettings }
  | { type: 'sources'; payload: SourceSyncSnapshot };

async function jsonFetch<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      ...(init?.headers ?? {}),
    },
  });
  if (!resp.ok) {
    const text = await resp.text().catch(() => '');
    throw new Error(text || `HTTP ${resp.status}`);
  }
  if (resp.status === 204) {
    return undefined as T;
  }
  return (await resp.json()) as T;
}

export const api = {
  bootstrap: () => jsonFetch<BootstrapResponse>('/api/bootstrap'),
  search: (q: string, platform: Platform | 'all', page = 1, limit = 25) => {
    const params = new URLSearchParams({ q, platform, page: String(page), limit: String(limit) });
    return jsonFetch<{ tracks: Track[] }>(`/api/search?${params.toString()}`);
  },
  listSaved: () => jsonFetch<{ tracks: Track[] }>('/api/saved'),
  addSaved: (track: Track) =>
    jsonFetch<{ ok: boolean; count: number }>('/api/saved', {
      method: 'POST',
      body: JSON.stringify(track),
    }),
  removeSaved: (id: string) =>
    jsonFetch<{ ok: boolean; count: number }>(`/api/saved/${encodeURIComponent(id)}`, {
      method: 'DELETE',
    }),
  enqueueDownloads: (tracks: Track[], quality?: Quality) =>
    jsonFetch<{ tasks: DownloadTask[] }>('/api/downloads', {
      method: 'POST',
      body: JSON.stringify({ tracks, quality }),
    }),
  pauseDownload: (id: string) =>
    jsonFetch<{ task: DownloadTask }>(`/api/downloads/${encodeURIComponent(id)}/pause`, {
      method: 'POST',
    }),
  resumeDownload: (id: string) =>
    jsonFetch<{ task: DownloadTask }>(`/api/downloads/${encodeURIComponent(id)}/resume`, {
      method: 'POST',
    }),
  revealDownload: (id: string) =>
    jsonFetch<{ ok: boolean }>(`/api/downloads/${encodeURIComponent(id)}/reveal`, {
      method: 'POST',
    }),
  removeDownloads: (ids: string[]) =>
    jsonFetch<{ ok: boolean }>('/api/downloads', {
      method: 'DELETE',
      body: JSON.stringify({ ids }),
    }),
  playTrack: (track: Track, queue?: Track[]) =>
    jsonFetch<PlayerSnapshot>('/api/player/play', {
      method: 'POST',
      body: JSON.stringify({ track, queue }),
    }),
  playerCommand: (
    action: string,
    extra?: { offset?: number; volume?: number; playMode?: PlayMode; quality?: Quality },
  ) =>
    jsonFetch<PlayerSnapshot>('/api/player/command', {
      method: 'POST',
      body: JSON.stringify({ action, ...extra }),
    }),
  reportProgress: (progress: number, duration?: number) =>
    jsonFetch<void>('/api/player/progress', {
      method: 'POST',
      body: JSON.stringify({ progress, duration }),
    }),
  reportDecodeError: (detail: string) =>
    jsonFetch<PlayerSnapshot>('/api/player/decode-error', {
      method: 'POST',
      body: JSON.stringify({ detail }),
    }),
  syncSources: () =>
    jsonFetch<{ snapshot: SourceSyncSnapshot }>('/api/sources/sync', { method: 'POST' }),
  updateSettings: (patch: Partial<AppSettings>) =>
    jsonFetch<AppSettings>('/api/settings', {
      method: 'PUT',
      body: JSON.stringify(patch),
    }),
};

export function qualityLabel(q: Quality): string {
  switch (q) {
    case 'flac24bit':
      return 'Hi-Res';
    case 'flac':
      return 'FLAC';
    case '320k':
      return '320K';
    default:
      return '128K';
  }
}

export function bestQuality(track: Track): Quality {
  const order: Quality[] = ['flac24bit', 'flac', '320k', '128k'];
  for (const q of order) {
    if (track.qualities.some((item) => item.type === q)) return q;
  }
  return '128k';
}

export function formatTime(secs: number): string {
  if (!Number.isFinite(secs) || secs <= 0) return '00:00';
  const total = Math.floor(secs);
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

export function formatSpeed(bps: number): string {
  if (bps <= 0) return '';
  if (bps >= 1024 * 1024) return `${(bps / (1024 * 1024)).toFixed(1)} MB/s`;
  if (bps >= 1024) return `${Math.round(bps / 1024)} KB/s`;
  return `${bps} B/s`;
}

export function formatBytes(bytes: number): string {
  if (bytes <= 0) return '';
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}
