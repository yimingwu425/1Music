import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  api,
  type BootstrapResponse,
  type DownloadTask,
  type PlayerSnapshot,
  type ServerEvent,
  type Track,
} from '../api/client';
import { useAppStore } from './useAppStore';

class MockEventSource {
  static instances: MockEventSource[] = [];
  url: string;
  onmessage: ((ev: MessageEvent) => void) | null = null;
  closed = false;

  constructor(url: string) {
    this.url = url;
    MockEventSource.instances.push(this);
  }

  emit(event: ServerEvent) {
    this.onmessage?.({ data: JSON.stringify(event) } as MessageEvent);
  }

  close() {
    this.closed = true;
  }
}

class MockAudio {
  static instances: MockAudio[] = [];
  preload = '';
  src = '';
  currentTime = 0;
  duration = 240;
  volume = 1;
  paused = true;
  error: { code: number } | null = null;
  private listeners = new Map<string, Set<() => void>>();

  constructor() {
    MockAudio.instances.push(this);
  }

  addEventListener(type: string, cb: () => void) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type)?.add(cb);
  }

  removeEventListener(type: string, cb: () => void) {
    this.listeners.get(type)?.delete(cb);
  }

  play = vi.fn(async () => {
    this.paused = false;
  });

  pause = vi.fn(() => {
    this.paused = true;
  });

  removeAttribute(name: string) {
    if (name === 'src') this.src = '';
  }

  dispatch(type: string) {
    this.listeners.get(type)?.forEach((cb) => cb());
  }
}

const SAMPLE_TRACK: Track = {
  id: 'kw_1001',
  source: 'kw',
  songmid: '1001',
  name: '晴天',
  singer: '周杰伦',
  albumName: '叶惠美',
  albumId: 'alb_1',
  interval: '04:29',
  durationSecs: 269,
  picUrl: 'https://img.example.test/cover.jpg',
  qualities: [{ type: 'flac' }, { type: '320k' }],
};

const SAMPLE_DOWNLOAD: DownloadTask = {
  id: 'dl_1',
  track: SAMPLE_TRACK,
  targetQuality: 'flac24bit',
  resolvedQuality: 'flac',
  resolvedSourceName: 'MockSource',
  status: 'running',
  progress: 40,
  downloadedBytes: 4000,
  totalBytes: 10000,
  speedBps: 1024,
  filePath: '/tmp/qingtian.flac',
  createdAt: 1000,
  updatedAt: 1000,
};

function makeBootstrap(overrides: Partial<BootstrapResponse> = {}): BootstrapResponse {
  return {
    settings: {
      downloadDir: '/Users/test/Downloads/1Music',
      language: 'zh-CN',
      appearance: 'dark',
      playQuality: '320k',
      downloadQuality: 'flac24bit',
    },
    saved: [],
    downloads: [],
    player: {
      status: 'idle',
      track: null,
      lyric: { lyric: '', tlyric: '', rlyric: '', lxlyric: '' },
      progress: 0,
      duration: 0,
      volume: 0.85,
      playMode: 'listloop',
      queueIndex: 0,
      queueLen: 0,
    },
    sources: {
      state: 'ready',
      totalScripts: 5,
      healthySources: 3,
      healthyByPlatform: { kw: 2 },
      message: '3 healthy sources ready',
    },
    openApiUrl: 'http://127.0.0.1:23330',
    openApiToken: 'secret-session-token',
    version: '0.2.0',
    ...overrides,
  };
}

describe('useAppStore', () => {
  beforeEach(() => {
    MockEventSource.instances = [];
    MockAudio.instances = [];
    localStorage.clear();
    delete document.documentElement.dataset.theme;

    vi.stubGlobal('EventSource', MockEventSource);
    vi.stubGlobal('Audio', MockAudio);
    vi.stubGlobal('matchMedia', vi.fn(() => ({ matches: false })));

    vi.spyOn(api, 'bootstrap').mockResolvedValue(makeBootstrap());
    vi.spyOn(api, 'listSaved').mockResolvedValue({ tracks: [SAMPLE_TRACK] });
    vi.spyOn(api, 'addSaved').mockResolvedValue({ ok: true, count: 1 });
    vi.spyOn(api, 'removeSaved').mockResolvedValue({ ok: true, count: 0 });
    vi.spyOn(api, 'enqueueDownloads').mockResolvedValue({ tasks: [SAMPLE_DOWNLOAD] });
    vi.spyOn(api, 'playerCommand').mockResolvedValue(makeBootstrap().player);
    vi.spyOn(api, 'reportDecodeError').mockResolvedValue(makeBootstrap().player);
    vi.spyOn(api, 'updateSettings').mockImplementation(async (patch) => ({
      ...makeBootstrap().settings,
      ...patch,
    }));
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('hydrates state from bootstrap and applies appearance theme to DOM', async () => {
    const { result, unmount } = renderHook(() => useAppStore());

    await waitFor(() => {
      expect(result.current.sources.state).toBe('ready');
    });

    expect(result.current.settings.appearance).toBe('dark');
    expect(document.documentElement.dataset.theme).toBe('dark');
    expect(localStorage.getItem('1music.appearance')).toBe('dark');
    expect(result.current.openApiUrl).toBe('http://127.0.0.1:23330');
    expect(result.current.openApiToken).toBe('secret-session-token');
    expect(MockEventSource.instances).toHaveLength(1);
    expect(MockEventSource.instances[0].url).toBe('/api/events');

    unmount();
    expect(MockEventSource.instances[0].closed).toBe(true);
  });

  it('handles SSE events for player failure deduplication, downloads, settings, and saved refresh', async () => {
    const { result } = renderHook(() => useAppStore());
    await waitFor(() => expect(result.current.sources.state).toBe('ready'));

    const es = MockEventSource.instances[0];
    const failedSnap: PlayerSnapshot = {
      ...makeBootstrap().player,
      status: 'failed',
      track: SAMPLE_TRACK,
      failure: {
        code: 'ALL_SOURCES_FAILED',
        summary: '解析失败',
        summaryEn: 'Resolution failed',
        attempts: [],
        actions: ['retry'],
      },
    };

    // Same failure signature emitted twice should only produce one toast
    act(() => {
      es.emit({ type: 'player', payload: failedSnap });
      es.emit({ type: 'player', payload: failedSnap });
    });
    expect(result.current.player.status).toBe('failed');
    expect(result.current.toasts).toHaveLength(1);
    expect(result.current.toasts[0].tone).toBe('error');
    expect(result.current.toasts[0].text).toBe('解析失败');

    // Download added, updated, and removed via SSE
    act(() => {
      es.emit({ type: 'download', payload: SAMPLE_DOWNLOAD });
    });
    expect(result.current.downloads).toHaveLength(1);
    expect(result.current.downloads[0].progress).toBe(40);

    act(() => {
      es.emit({
        type: 'download',
        payload: { ...SAMPLE_DOWNLOAD, progress: 100, status: 'completed' },
      });
    });
    expect(result.current.downloads).toHaveLength(1);
    expect(result.current.downloads[0].status).toBe('completed');

    act(() => {
      es.emit({ type: 'download_removed', payload: { ids: [SAMPLE_DOWNLOAD.id] } });
    });
    expect(result.current.downloads).toHaveLength(0);

    // Settings event updates DOM theme
    act(() => {
      es.emit({
        type: 'settings',
        payload: {
          downloadDir: '/tmp',
          language: 'en',
          appearance: 'light',
          playQuality: 'flac',
          downloadQuality: '320k',
        },
      });
    });
    expect(result.current.settings.language).toBe('en');
    expect(result.current.settings.playQuality).toBe('flac');
    expect(document.documentElement.dataset.theme).toBe('light');

    // saved_updated triggers refreshSaved()
    act(() => {
      es.emit({ type: 'saved_updated', payload: { count: 1 } });
    });
    await waitFor(() => {
      expect(result.current.saved).toHaveLength(1);
      expect(result.current.savedIds.has(SAMPLE_TRACK.id)).toBe(true);
    });
  });

  it('toggles saved tracks, enqueues downloads, and cycles theme', async () => {
    const { result } = renderHook(() => useAppStore());
    await waitFor(() => expect(result.current.settings.appearance).toBe('dark'));

    await act(async () => {
      await result.current.toggleSaveTrack(SAMPLE_TRACK);
    });
    expect(api.addSaved).toHaveBeenCalledWith(SAMPLE_TRACK);
    expect(result.current.savedIds.has(SAMPLE_TRACK.id)).toBe(true);

    await act(async () => {
      await result.current.toggleSaveTrack(SAMPLE_TRACK);
    });
    expect(api.removeSaved).toHaveBeenCalledWith(SAMPLE_TRACK.id);
    expect(result.current.savedIds.has(SAMPLE_TRACK.id)).toBe(false);

    await act(async () => {
      await result.current.enqueueDownloads([]);
    });
    expect(api.enqueueDownloads).not.toHaveBeenCalled();

    await act(async () => {
      await result.current.enqueueDownloads([SAMPLE_TRACK]);
    });
    expect(api.enqueueDownloads).toHaveBeenCalledWith([SAMPLE_TRACK], 'flac24bit');

    await act(async () => {
      await result.current.changeDownloadQuality('320k');
    });
    expect(api.updateSettings).toHaveBeenCalledWith({ downloadQuality: '320k' });

    await act(async () => {
      await result.current.enqueueDownloads([SAMPLE_TRACK]);
    });
    expect(api.enqueueDownloads).toHaveBeenLastCalledWith([SAMPLE_TRACK], '320k');

    await act(async () => {
      result.current.cycleTheme();
    });
    await waitFor(() => {
      expect(api.updateSettings).toHaveBeenCalledWith({ appearance: 'light' });
    });
  });

  it('handles play/pause/retry, seek, volume, quality switch, and keyboard shortcuts', async () => {
    const playingSnap: PlayerSnapshot = {
      ...makeBootstrap().player,
      status: 'playing',
      track: SAMPLE_TRACK,
      streamUrl: '/api/stream/tok1',
      duration: 269,
    };
    vi.spyOn(api, 'bootstrap').mockResolvedValue(makeBootstrap({ player: playingSnap }));
    vi.spyOn(api, 'playerCommand').mockResolvedValue(playingSnap);

    const { result } = renderHook(() => useAppStore());
    await waitFor(() => expect(result.current.player.status).toBe('playing'));

    // Live playback quality switch updates setting and invokes player quality command
    await act(async () => {
      await result.current.changePlayQuality('flac');
    });
    expect(api.updateSettings).toHaveBeenCalledWith({ playQuality: 'flac' });
    expect(api.playerCommand).toHaveBeenCalledWith('quality', { quality: 'flac' });

    // Space toggles play -> pause
    act(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { code: 'Space' }));
    });
    expect(api.playerCommand).toHaveBeenCalledWith('pause');

    // Esc closes PlayDetail when open
    act(() => {
      result.current.setDetailOpen(true);
    });
    expect(result.current.detailOpen).toBe(true);
    act(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    });
    expect(result.current.detailOpen).toBe(false);

    // Seek and volume update local audio and notify core
    await act(async () => {
      await result.current.seekTo(42);
      await result.current.setVolume(0.5);
    });
    expect(result.current.localProgress).toBe(42);
    expect(MockAudio.instances[0].currentTime).toBe(42);
    expect(MockAudio.instances[0].volume).toBe(0.5);
    expect(api.playerCommand).toHaveBeenCalledWith('seek', { offset: 42 });
    expect(api.playerCommand).toHaveBeenCalledWith('volume', { volume: 0.5 });

    // Failed state retries on togglePlayPause
    const es = MockEventSource.instances[0];
    act(() => {
      es.emit({
        type: 'player',
        payload: { ...result.current.player, status: 'failed' },
      });
    });
    await act(async () => {
      await result.current.togglePlayPause();
    });
    expect(api.playerCommand).toHaveBeenCalledWith('retry');

    // Space inside <input> should NOT trigger playback command
    vi.mocked(api.playerCommand).mockClear();
    const input = document.createElement('input');
    document.body.appendChild(input);
    act(() => {
      input.dispatchEvent(new KeyboardEvent('keydown', { code: 'Space', bubbles: true }));
    });
    expect(api.playerCommand).not.toHaveBeenCalled();
    document.body.removeChild(input);

    // Audio ended advances to next track; Audio decode error reports MEDIA_ERR_DECODE
    const audio = MockAudio.instances[0];
    act(() => {
      audio.dispatch('ended');
    });
    expect(api.playerCommand).toHaveBeenCalledWith('next');

    act(() => {
      audio.error = { code: 3 };
      audio.dispatch('error');
    });
    expect(api.reportDecodeError).toHaveBeenCalledWith('MEDIA_ERR_DECODE');
  });

  it('surfaces an error toast when updateSettings fails', async () => {
    vi.spyOn(api, 'updateSettings').mockRejectedValueOnce(new Error('disk full'));
    const { result } = renderHook(() => useAppStore());
    await waitFor(() => expect(result.current.sources.state).toBe('ready'));

    await act(async () => {
      await result.current.updateSettings({ downloadDir: '/bad/path' }, true);
    });

    expect(result.current.toasts.some((item) => item.tone === 'error' && item.text.includes('disk full'))).toBe(
      true,
    );
  });
});
