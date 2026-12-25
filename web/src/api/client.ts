import type { Language } from '../i18n';

export type Platform = 'kw' | 'kg' | 'tx' | 'wy' | 'mg' | 'ytm' | 'local' | 'plugin';
export type OnlinePlatform = 'kw' | 'kg' | 'tx' | 'wy' | 'mg';
export type StreamingPlatform = 'wy' | 'tx' | 'ytm';
export type Quality = 'flac24bit' | 'flac' | '320k' | '128k';
export type Appearance = 'system' | 'light' | 'dark';
export type AppMode = 'local' | 'streaming';
export type PlayStatus = 'idle' | 'resolving' | 'playing' | 'paused' | 'failed';
export type PlayMode = 'listloop' | 'singleloop' | 'shuffle';
export type DownloadStatus = 'waiting' | 'running' | 'tagging' | 'paused' | 'completed' | 'error';
export type ResolverKind = 'meting' | 'chksz' | 'unm';

export interface StreamingAccountStatus {
  platform: StreamingPlatform;
  loggedIn: boolean;
  userId: string;
  nickname: string;
  avatarUrl?: string | null;
  extraLabel: string;
  loginMethod: string;
  updatedAt: number;
}

export interface QrLoginSession {
  sessionId: string;
  platform: StreamingPlatform;
  channel: string;
  qrImageDataUrl: string;
  qrUrl?: string | null;
  expiresAt: number;
}

export interface QrPollResult {
  status: 'waiting' | 'scanned' | 'authorized' | 'expired' | 'rejected' | string;
  message: string;
  account?: StreamingAccountStatus | null;
}

export interface GoogleLoginSession {
  sessionId: string;
  platform: StreamingPlatform;
  message: string;
  expiresAt: number;
}

export interface GoogleLoginPollResult {
  status: 'pending' | 'authorized' | 'cancelled' | 'expired' | 'failed' | string;
  message: string;
  account?: StreamingAccountStatus | null;
}

export interface StreamingLibraryOverview {
  accounts: StreamingAccountStatus[];
  playlists: CollectionSummary[];
  dailySongs: Track[];
}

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
  localPath?: string | null;
  pluginId?: string | null;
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
  appMode: AppMode;
  thirdPartyResolversEnabled: boolean;
  thirdPartyMembershipOnly: boolean;
  reduceMotion: boolean;
  liquidGlassEnabled: boolean;
  flowingLightEnabled: boolean;
  playerTransitionMs: number;
}

export interface SourceScriptSummary {
  id: string;
  name: string;
  version: string;
  author: string;
  description: string;
  syncRepo: string;
  declaredPlatforms: Platform[];
  initError?: string | null;
  healthyPlatforms: Platform[];
  avgScore: number;
  enabled: boolean;
  origin: string;
}

export interface SourceSyncSnapshot {
  state: 'idle' | 'syncing' | 'probing' | 'ready' | 'error';
  totalScripts: number;
  healthySources: number;
  healthyByPlatform: Record<string, number>;
  lastSyncAt?: number | null;
  message: string;
}

export interface ResolverConfig {
  kind: ResolverKind;
  enabled: boolean;
  endpoint: string;
  credential: string;
  unmServers: string;
}

export interface ResolverTestResult {
  ok: boolean;
  url?: string | null;
  httpStatus?: number | null;
  contentType?: string | null;
  responseBody?: string | null;
  responseTruncated: boolean;
  requestError?: string | null;
  elapsedMs: number;
}

export interface PluginSummary {
  id: string;
  name: string;
  version: string;
  description: string;
  author: string;
  apiVersion: number;
  capabilities: string[];
  networkDomains: string[];
  hasAuth: boolean;
  authType?: string | null;
  hasCredential: boolean;
  enabled: boolean;
  status: 'disabled' | 'enabled' | 'failed';
  error?: string | null;
  archiveSha256: string;
  updatedAt: number;
}

export interface CollectionSummary {
  id: string;
  source: string;
  kind: 'playlist' | 'ranking' | 'album' | string;
  title: string;
  subtitle: string;
  coverUrl?: string | null;
  trackCount?: number | null;
  playCount?: number | null;
  pluginId?: string | null;
}

export interface CollectionDetail {
  summary: CollectionSummary;
  description: string;
  tracks: Track[];
}

export interface DiscoverFeed {
  featured: CollectionSummary[];
  playlists: CollectionSummary[];
  rankings: CollectionSummary[];
  pluginCollections: CollectionSummary[];
}

export interface UserPlaylistSummary {
  id: string;
  name: string;
  description: string;
  coverUrl?: string | null;
  trackCount: number;
  totalDurationSecs: number;
  createdAt: number;
  updatedAt: number;
}

export interface UserPlaylistDetail {
  summary: UserPlaylistSummary;
  tracks: Track[];
}

export interface PlayHistoryEntry {
  track: Track;
  playCount: number;
  lastPlayedAt: number;
}

export interface LocalAudioInspection {
  id: string;
  fileName: string;
  format: string;
  fileSizeBytes: number;
  durationSecs: number;
  sampleRateHz?: number | null;
  bitDepth?: number | null;
  channels?: number | null;
  overallBitrateKbps?: number | null;
  audioBitrateKbps?: number | null;
  hasCover: boolean;
  coverMime?: string | null;
  hasEmbeddedLyrics: boolean;
  lyricLines: number;
  title: string;
  artist: string;
  album: string;
}

export interface QueueSnapshot {
  tracks: Track[];
  queue: Track[];
  queueIndex: number;
  queueLen: number;
  playMode?: PlayMode;
}

export type PlayerQueueSnapshot = QueueSnapshot;

export interface BootstrapResponse {
  settings: AppSettings;
  saved: Track[];
  playlists?: UserPlaylistSummary[];
  history?: PlayHistoryEntry[];
  searchHistory?: string[];
  downloads: DownloadTask[];
  player: PlayerSnapshot;
  queue?: QueueSnapshot;
  sources: SourceSyncSnapshot;
  sourceList?: SourceScriptSummary[];
  resolvers?: ResolverConfig[];
  plugins?: PluginSummary[];
  streamingAccounts?: StreamingAccountStatus[];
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
  | { type: 'sources'; payload: SourceSyncSnapshot }
  | { type: 'resolvers_updated' }
  | { type: 'plugins_updated' }
  | { type: 'accounts_updated' }
  | { type: 'queue_updated' }
  | { type: 'playlists_updated' }
  | { type: 'history_updated' };

export class ApiError extends Error {
  status: number;
  constructor(message: string, status: number) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
  }
}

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
    let message = text;
    try {
      const parsed = JSON.parse(text) as { error?: unknown };
      if (typeof parsed?.error === 'string' && parsed.error.trim()) {
        message = parsed.error;
      }
    } catch {
      // keep raw text fallback
    }
    throw new ApiError(message || `HTTP ${resp.status}`, resp.status);
  }
  if (resp.status === 204) {
    return undefined as T;
  }
  return (await resp.json()) as T;
}

export const api = {
  bootstrap: () => jsonFetch<BootstrapResponse>('/api/bootstrap'),
  search: (q: string, platform: Platform | 'all', page = 1, limit = 25, mode?: AppMode) => {
    const params = new URLSearchParams({ q, platform, page: String(page), limit: String(limit) });
    if (mode) params.set('mode', mode);
    return jsonFetch<{ tracks: Track[] }>(`/api/search?${params.toString()}`);
  },
  listSearchHistory: () => jsonFetch<{ queries: string[] }>('/api/search/history'),
  recordSearchHistory: (query: string) =>
    jsonFetch<{ queries: string[] }>('/api/search/history', {
      method: 'POST',
      body: JSON.stringify({ query }),
    }),
  removeSearchHistory: (query: string) =>
    jsonFetch<{ queries: string[] }>(`/api/search/history?q=${encodeURIComponent(query)}`, {
      method: 'DELETE',
    }),
  clearSearchHistory: () =>
    jsonFetch<{ queries: string[] }>('/api/search/history', { method: 'DELETE' }),
  listHistory: (limit = 50) =>
    jsonFetch<{ entries: PlayHistoryEntry[] }>(`/api/history?limit=${limit}`),
  clearHistory: () =>
    jsonFetch<{ ok: boolean; entries: PlayHistoryEntry[] }>('/api/history', {
      method: 'DELETE',
    }),
  getLyricOffset: (trackId: string) =>
    jsonFetch<{ trackId: string; offsetMs: number }>(
      `/api/lyrics/offset/${encodeURIComponent(trackId)}`,
    ),
  setLyricOffset: (trackId: string, offsetMs: number) =>
    jsonFetch<{ trackId: string; offsetMs: number }>(
      `/api/lyrics/offset/${encodeURIComponent(trackId)}`,
      {
        method: 'PUT',
        body: JSON.stringify({ offsetMs }),
      },
    ),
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
  listPlaylists: () => jsonFetch<{ playlists: UserPlaylistSummary[] }>('/api/playlists'),
  createPlaylist: (name: string, description = '', tracks: Track[] = []) =>
    jsonFetch<{ playlist: UserPlaylistDetail; playlists: UserPlaylistSummary[] }>(
      '/api/playlists',
      {
        method: 'POST',
        body: JSON.stringify({ name, description, tracks }),
      },
    ),
  getPlaylist: (id: string) =>
    jsonFetch<UserPlaylistDetail>(`/api/playlists/${encodeURIComponent(id)}`),
  updatePlaylist: (id: string, patch: { name?: string; description?: string }) =>
    jsonFetch<{ playlist: UserPlaylistDetail; playlists: UserPlaylistSummary[] }>(
      `/api/playlists/${encodeURIComponent(id)}`,
      {
        method: 'PUT',
        body: JSON.stringify(patch),
      },
    ),
  deletePlaylist: (id: string) =>
    jsonFetch<{ ok: boolean; playlists: UserPlaylistSummary[] }>(
      `/api/playlists/${encodeURIComponent(id)}`,
      { method: 'DELETE' },
    ),
  addPlaylistTracks: (id: string, tracks: Track[]) =>
    jsonFetch<{ playlist: UserPlaylistDetail; playlists: UserPlaylistSummary[] }>(
      `/api/playlists/${encodeURIComponent(id)}/tracks`,
      {
        method: 'POST',
        body: JSON.stringify({ tracks }),
      },
    ),
  reorderPlaylistTracks: (id: string, fromIndex: number, toIndex: number) =>
    jsonFetch<{ playlist: UserPlaylistDetail; playlists: UserPlaylistSummary[] }>(
      `/api/playlists/${encodeURIComponent(id)}/tracks/reorder`,
      {
        method: 'PUT',
        body: JSON.stringify({ fromIndex, toIndex }),
      },
    ),
  removePlaylistTrack: (id: string, index: number) =>
    jsonFetch<{ playlist: UserPlaylistDetail; playlists: UserPlaylistSummary[] }>(
      `/api/playlists/${encodeURIComponent(id)}/tracks/${index}`,
      { method: 'DELETE' },
    ),
  exportPlaylist: (id: string, format: 'm3u8' | 'json') =>
    jsonFetch<{ filename: string; mimeType: string; content: string }>(
      `/api/playlists/${encodeURIComponent(id)}/export?format=${format}`,
    ),
  importPlaylist: (filename: string, content: string) =>
    jsonFetch<{ playlist: UserPlaylistDetail; playlists: UserPlaylistSummary[] }>(
      '/api/playlists/import',
      {
        method: 'POST',
        body: JSON.stringify({ filename, content }),
      },
    ),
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
  getQueue: () => jsonFetch<QueueSnapshot>('/api/player/queue'),
  getPlayerQueue: () => jsonFetch<QueueSnapshot>('/api/player/queue'),
  enqueueNext: (tracks: Track[]) =>
    jsonFetch<QueueSnapshot>('/api/player/queue/next', {
      method: 'POST',
      body: JSON.stringify({ tracks }),
    }),
  appendQueue: (tracks: Track[]) =>
    jsonFetch<QueueSnapshot>('/api/player/queue/append', {
      method: 'POST',
      body: JSON.stringify({ tracks }),
    }),
  reorderQueue: (fromIndex: number, toIndex: number) =>
    jsonFetch<QueueSnapshot>('/api/player/queue/reorder', {
      method: 'PUT',
      body: JSON.stringify({ fromIndex, toIndex }),
    }),
  removeQueueItem: (index: number) =>
    jsonFetch<QueueSnapshot>(`/api/player/queue/${index}`, {
      method: 'DELETE',
    }),
  clearQueue: () =>
    jsonFetch<QueueSnapshot>('/api/player/queue', {
      method: 'DELETE',
    }),
  jumpQueue: (index: number) =>
    jsonFetch<PlayerSnapshot>('/api/player/queue/jump', {
      method: 'POST',
      body: JSON.stringify({ index }),
    }),
  reportProgress: (progress: number, duration?: number) =>
    jsonFetch<void>('/api/player/progress', {
      method: 'POST',
      body: JSON.stringify({ progress, duration }),
    }),
  reportDecodeError: (detail: string, streamUrl?: string | null) =>
    jsonFetch<PlayerSnapshot>('/api/player/decode-error', {
      method: 'POST',
      body: JSON.stringify(streamUrl ? { detail, streamUrl } : { detail }),
    }),
  listSources: () =>
    jsonFetch<{ snapshot: SourceSyncSnapshot; sources: SourceScriptSummary[] }>('/api/sources'),
  syncSources: () =>
    jsonFetch<{ snapshot: SourceSyncSnapshot; sources: SourceScriptSummary[] }>(
      '/api/sources/sync',
      { method: 'POST' },
    ),
  importLxScript: (filename: string, script: string) =>
    jsonFetch<{
      ok: boolean;
      source: SourceScriptSummary;
      sources: SourceScriptSummary[];
      snapshot: SourceSyncSnapshot;
    }>('/api/sources/import', {
      method: 'POST',
      body: JSON.stringify({ filename, script }),
    }),
  toggleLxScript: (id: string, enabled: boolean) =>
    jsonFetch<{
      ok: boolean;
      sources: SourceScriptSummary[];
      snapshot: SourceSyncSnapshot;
    }>(`/api/sources/${encodeURIComponent(id)}/toggle`, {
      method: 'POST',
      body: JSON.stringify({ enabled }),
    }),
  deleteLxScript: (id: string) =>
    jsonFetch<{
      ok: boolean;
      sources: SourceScriptSummary[];
      snapshot: SourceSyncSnapshot;
    }>(`/api/sources/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  listResolvers: () => jsonFetch<{ resolvers: ResolverConfig[] }>('/api/resolvers'),
  updateResolver: (config: ResolverConfig) =>
    jsonFetch<{ resolvers: ResolverConfig[] }>(
      `/api/resolvers/${encodeURIComponent(config.kind)}`,
      {
        method: 'PUT',
        body: JSON.stringify(config),
      },
    ),
  testResolver: (config: ResolverConfig, songId?: string, quality?: Quality) =>
    jsonFetch<ResolverTestResult>('/api/resolvers/test', {
      method: 'POST',
      body: JSON.stringify({ config, songId, quality }),
    }),
  listPlugins: () => jsonFetch<{ plugins: PluginSummary[] }>('/api/plugins'),
  installPlugin: (archiveBase64: string) =>
    jsonFetch<{ ok: boolean; plugin: PluginSummary; plugins: PluginSummary[] }>(
      '/api/plugins/install',
      {
        method: 'POST',
        body: JSON.stringify({ archiveBase64 }),
      },
    ),
  togglePlugin: (id: string, enabled: boolean) =>
    jsonFetch<{ ok: boolean; plugins: PluginSummary[] }>(
      `/api/plugins/${encodeURIComponent(id)}/toggle`,
      {
        method: 'POST',
        body: JSON.stringify({ enabled }),
      },
    ),
  uninstallPlugin: (id: string) =>
    jsonFetch<{ ok: boolean; plugins: PluginSummary[] }>(
      `/api/plugins/${encodeURIComponent(id)}`,
      { method: 'DELETE' },
    ),
  setPluginCredential: (id: string, token: string | null) =>
    jsonFetch<{ ok: boolean; plugins: PluginSummary[] }>(
      `/api/plugins/${encodeURIComponent(id)}/credential`,
      {
        method: 'PUT',
        body: JSON.stringify({ token }),
      },
    ),
  pluginDiagnostics: (id: string) =>
    jsonFetch<{ lines: string[] }>(`/api/plugins/${encodeURIComponent(id)}/diagnostics`),
  listLocalTracks: () => jsonFetch<{ tracks: Track[] }>('/api/local/tracks'),
  scanLocalTracks: () => jsonFetch<{ tracks: Track[] }>('/api/local/scan', { method: 'POST' }),
  inspectLocalTrack: (id: string) =>
    jsonFetch<LocalAudioInspection>(`/api/local/inspect/${encodeURIComponent(id)}`),
  listStreamingAccounts: () =>
    jsonFetch<{ accounts: StreamingAccountStatus[] }>('/api/streaming/accounts'),
  startStreamingQr: (platform: StreamingPlatform, channel?: string) =>
    jsonFetch<QrLoginSession>('/api/streaming/accounts/qr/start', {
      method: 'POST',
      body: JSON.stringify({ platform, channel }),
    }),
  pollStreamingQr: (sessionId: string) =>
    jsonFetch<QrPollResult>(
      `/api/streaming/accounts/qr/poll/${encodeURIComponent(sessionId)}`,
    ),
  startStreamingOAuth: (platform: StreamingPlatform) =>
    jsonFetch<GoogleLoginSession>('/api/streaming/oauth/start', {
      method: 'POST',
      body: JSON.stringify({ platform }),
    }),
  pollStreamingOAuth: (sessionId: string) =>
    jsonFetch<GoogleLoginPollResult>(
      `/api/streaming/oauth/poll/${encodeURIComponent(sessionId)}`,
    ),
  cancelStreamingOAuth: () =>
    jsonFetch<{ ok?: boolean }>('/api/streaming/oauth/cancel', {
      method: 'POST',
    }),
  pickDesktopFolder: () =>
    jsonFetch<{ path: string | null }>('/api/desktop/pick-folder', {
      method: 'POST',
    }),
  logoutStreamingAccount: (platform: StreamingPlatform) =>
    jsonFetch<{ ok: boolean; accounts: StreamingAccountStatus[] }>(
      `/api/streaming/accounts/${encodeURIComponent(platform)}`,
      { method: 'DELETE' },
    ),
  streamingLibrary: () => jsonFetch<StreamingLibraryOverview>('/api/streaming/library'),
  streamingDiscover: (platform?: StreamingPlatform | 'all') => {
    const qs = platform && platform !== 'all' ? `?platform=${encodeURIComponent(platform)}` : '';
    return jsonFetch<DiscoverFeed>(`/api/streaming/discover${qs}`);
  },
  streamingRankings: (platform?: StreamingPlatform | 'all') => {
    const qs = platform && platform !== 'all' ? `?platform=${encodeURIComponent(platform)}` : '';
    return jsonFetch<{ rankings: CollectionSummary[] }>(`/api/streaming/rankings${qs}`);
  },
  streamingCollectionDetail: (source: string, kind: string, id: string) =>
    jsonFetch<CollectionDetail>(
      `/api/streaming/collection/${encodeURIComponent(source)}/${encodeURIComponent(kind)}/${encodeURIComponent(id)}`,
    ),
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

export function safeQrDataUrl(url?: string | null): string | null {
  if (!url) return null;
  return /^data:image\/(png|jpeg|webp|svg\+xml);base64,[A-Za-z0-9+/=]+$/.test(url) ? url : null;
}

export function safeRemoteImageUrl(url?: string | null): string | null {
  if (!url) return null;
  if (url.startsWith('/api/local/cover/')) return url;
  return /^https?:\/\/.+/.test(url) ? url : null;
}

export function canDownloadTrack(track: Track, mode: AppMode): boolean {
  return mode === 'local' && track.source !== 'ytm' && track.source !== 'local';
}

