import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  api,
  type BootstrapResponse,
  type DownloadTask,
  type PlayerSnapshot,
  type ServerEvent,
  type Track,
} from '../api/client';
import { audioReactiveEngine } from '../motion/audioReactive';
import { useAppStore } from './useAppStore';

class MockEventSource {
  static instances: MockEventSource[] = [];
  url: string;
  onmessage: ((ev: MessageEvent) => void) | null = null;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  closed = false;

  constructor(url: string) {
    this.url = url;
    MockEventSource.instances.push(this);
  }

  emit(event: ServerEvent) {
    this.onmessage?.({ data: JSON.stringify(event) } as MessageEvent);
  }

  triggerError() {
    this.onerror?.();
  }

  triggerOpen() {
    this.onopen?.();
  }

  close() {
    this.closed = true;
  }
}

class MockAudio {
  static instances: MockAudio[] = [];
  preload = '';
  crossOrigin: string | null = null;
  private _src = '';
  currentTime = 0;
  duration = 240;
  volume = 1;
  paused = true;
  ended = false;
  readyState = 0;
  error: { code: number } | null = null;
  private listeners = new Map<string, Set<() => void>>();

  constructor() {
    MockAudio.instances.push(this);
  }

  get src() {
    return this._src;
  }

  set src(val: string) {
    this._src = val;
    this.readyState = 0;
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
    if (this.readyState === 0) this.readyState = 4;
  });

  pause = vi.fn(() => {
    this.paused = true;
  });

  removeAttribute(name: string) {
    if (name === 'src') {
      this._src = '';
      this.readyState = 0;
    }
  }

  dispatch(type: string) {
    if (type === 'loadedmetadata' && this.readyState === 0) {
      this.readyState = 1;
    }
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

const SECOND_TRACK: Track = {
  id: 'wy_2002',
  source: 'wy',
  songmid: '2002',
  name: '稻香',
  singer: '周杰伦',
  albumName: '魔杰座',
  albumId: 'alb_2',
  interval: '03:43',
  durationSecs: 223,
  picUrl: 'https://img.example.test/cover2.jpg',
  qualities: [{ type: '320k' }],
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
      appMode: 'local',
      thirdPartyResolversEnabled: false,
      thirdPartyMembershipOnly: false,
      reduceMotion: false,
      liquidGlassEnabled: true,
      flowingLightEnabled: true,
      playerTransitionMs: 460,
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
    vi.spyOn(api, 'playTrack').mockResolvedValue(makeBootstrap().player);
    vi.spyOn(api, 'getPlayerQueue').mockResolvedValue({
      queue: [SAMPLE_TRACK, SECOND_TRACK],
      queueIndex: 0,
      playMode: 'listloop',
    });
    vi.spyOn(api, 'listLocalTracks').mockResolvedValue({ tracks: [] });
    vi.spyOn(api, 'reportDecodeError').mockResolvedValue(makeBootstrap().player);
    vi.spyOn(api, 'updateSettings').mockImplementation(async (patch) => ({
      ...makeBootstrap().settings,
      ...patch,
    }));
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it('hydrates state from bootstrap, refreshes localTracks/queue, avoids audio crossOrigin, and applies theme', async () => {
    const { result, unmount } = renderHook(() => useAppStore());

    await waitFor(() => {
      expect(result.current.sources.state).toBe('ready');
    });

    expect(result.current.settings.appearance).toBe('dark');
    expect(document.documentElement.dataset.theme).toBe('dark');
    expect(localStorage.getItem('1music.appearance')).toBe('dark');
    expect(result.current.openApiUrl).toBe('http://127.0.0.1:23330');
    expect(result.current.openApiToken).toBe('secret-session-token');
    expect(MockAudio.instances[0].crossOrigin).toBeNull();
    expect(api.listLocalTracks).toHaveBeenCalled();
    expect(api.getPlayerQueue).toHaveBeenCalled();
    expect(MockEventSource.instances).toHaveLength(1);
    expect(MockEventSource.instances[0].url).toBe('/api/events');

    unmount();
    expect(MockEventSource.instances[0].closed).toBe(true);
  });

  it('handles SSE events for player failure deduplication, completed download local refresh, settings, and saved refresh', async () => {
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

    // Download added, completed (triggers localTracks refresh), and removed via SSE
    vi.mocked(api.listLocalTracks).mockClear();
    act(() => {
      es.emit({ type: 'download', payload: SAMPLE_DOWNLOAD });
    });
    expect(result.current.downloads).toHaveLength(1);
    expect(result.current.downloads[0].progress).toBe(40);
    expect(api.listLocalTracks).not.toHaveBeenCalled();

    act(() => {
      es.emit({
        type: 'download',
        payload: { ...SAMPLE_DOWNLOAD, progress: 100, status: 'completed' },
      });
    });
    expect(result.current.downloads).toHaveLength(1);
    expect(result.current.downloads[0].status).toBe('completed');
    expect(api.listLocalTracks).toHaveBeenCalledTimes(1);

    act(() => {
      es.emit({ type: 'download_removed', payload: { ids: [SAMPLE_DOWNLOAD.id] } });
    });
    expect(result.current.downloads).toHaveLength(0);

    // Settings event updates DOM theme and refreshes localTracks when downloadDir changes
    vi.mocked(api.listLocalTracks).mockClear();
    act(() => {
      es.emit({
        type: 'settings',
        payload: {
          downloadDir: '/tmp/new-music-dir',
          language: 'en',
          appearance: 'light',
          playQuality: 'flac',
          downloadQuality: '320k',
          appMode: 'streaming',
          thirdPartyResolversEnabled: true,
          thirdPartyMembershipOnly: false,
          reduceMotion: false,
          liquidGlassEnabled: true,
          flowingLightEnabled: true,
          playerTransitionMs: 360,
        },
      });
    });
    expect(result.current.settings.language).toBe('en');
    expect(result.current.settings.playQuality).toBe('flac');
    expect(document.documentElement.dataset.theme).toBe('light');
    expect(api.listLocalTracks).toHaveBeenCalledTimes(1);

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

  it('handles play/pause/retry, seek, volume, quality switch, playMode, queue jump, and keyboard shortcuts', async () => {
    const playingSnap: PlayerSnapshot = {
      ...makeBootstrap().player,
      status: 'playing',
      track: SAMPLE_TRACK,
      streamUrl: '/api/stream/tok1',
      duration: 269,
      queueLen: 2,
    };
    vi.spyOn(api, 'bootstrap').mockResolvedValue(makeBootstrap({ player: playingSnap }));
    vi.spyOn(api, 'playerCommand').mockResolvedValue(playingSnap);
    vi.spyOn(api, 'playTrack').mockResolvedValue({ ...playingSnap, track: SECOND_TRACK });

    const { result } = renderHook(() => useAppStore());
    await waitFor(() => expect(result.current.player.status).toBe('playing'));
    await waitFor(() => expect(result.current.queue).toHaveLength(2));

    // Live playback quality switch updates setting and invokes player quality command
    await act(async () => {
      await result.current.changePlayQuality('flac');
    });
    expect(api.updateSettings).toHaveBeenCalledWith({ playQuality: 'flac' });
    expect(api.playerCommand).toHaveBeenCalledWith('quality', { quality: 'flac' });

    // PlayMode change invokes player mode command
    await act(async () => {
      await result.current.setPlayMode('shuffle');
    });
    expect(api.playerCommand).toHaveBeenCalledWith('mode', { playMode: 'shuffle' });

    // Jumping to a queue track invokes playTrack without replacing queue
    await act(async () => {
      await result.current.jumpQueueTrack(SECOND_TRACK);
    });
    expect(api.playTrack).toHaveBeenCalledWith(SECOND_TRACK, undefined);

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

    // Rapid volume dragging updates audio immediately while throttling backend requests
    vi.mocked(api.playerCommand).mockClear();
    await act(async () => {
      await result.current.setVolume(0.55);
      await result.current.setVolume(0.6);
      await result.current.setVolume(0.65);
    });
    expect(MockAudio.instances[0].volume).toBe(0.65);
    expect(api.playerCommand).not.toHaveBeenCalled();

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

    // Space inside <input>, role="button", and role="slider" should NOT trigger playback command
    vi.mocked(api.playerCommand).mockClear();
    const input = document.createElement('input');
    const roleBtn = document.createElement('div');
    roleBtn.setAttribute('role', 'button');
    const roleSlider = document.createElement('div');
    roleSlider.setAttribute('role', 'slider');
    document.body.append(input, roleBtn, roleSlider);
    act(() => {
      input.dispatchEvent(new KeyboardEvent('keydown', { code: 'Space', bubbles: true }));
      roleBtn.dispatchEvent(new KeyboardEvent('keydown', { code: 'Space', bubbles: true }));
      roleSlider.dispatchEvent(new KeyboardEvent('keydown', { code: 'Space', bubbles: true }));
    });
    expect(api.playerCommand).not.toHaveBeenCalled();
    input.remove();
    roleBtn.remove();
    roleSlider.remove();

    // Audio ended advances to next track; Audio decode error reports MEDIA_ERR_DECODE with streamUrl
    const audio = MockAudio.instances[0];
    act(() => {
      audio.dispatch('ended');
    });
    expect(api.playerCommand).toHaveBeenCalledWith('next');

    act(() => {
      audio.error = { code: 3 };
      audio.dispatch('error');
    });
    expect(api.reportDecodeError).toHaveBeenCalledWith('MEDIA_ERR_DECODE', '/api/stream/tok1');
  });

  it('defers hydration seek until loadedmetadata, reconciles server seek, tracks buffering, syncs OS pause, and handles NotAllowedError', async () => {
    const createMediaElementSource = vi.fn();
    vi.stubGlobal(
      'AudioContext',
      vi.fn(() => ({ state: 'running', createMediaElementSource })),
    );

    const pausedHydration: PlayerSnapshot = {
      ...makeBootstrap().player,
      status: 'paused',
      track: SAMPLE_TRACK,
      streamUrl: '/api/stream/hydrate1',
      progress: 55,
      duration: 240,
    };
    vi.spyOn(api, 'bootstrap').mockResolvedValue(makeBootstrap({ player: pausedHydration }));

    const { result } = renderHook(() => useAppStore());
    await waitFor(() => expect(result.current.player.streamUrl).toBe('/api/stream/hydrate1'));

    // audioReactiveEngine must never hijack <audio> via createMediaElementSource
    audioReactiveEngine.resumeIfSuspended();
    const sample = audioReactiveEngine.sample(true, 1.5);
    expect(sample.isPlaying).toBe(true);
    expect(sample.energy).toBeGreaterThan(0);
    expect(createMediaElementSource).not.toHaveBeenCalled();

    const audio = MockAudio.instances[0];
    // Never seek synchronously while readyState === 0
    expect(audio.readyState).toBe(0);
    expect(audio.currentTime).toBe(0);
    expect(result.current.localProgress).toBe(55);

    // Apply pending seek once loadedmetadata fires
    act(() => {
      audio.dispatch('loadedmetadata');
    });
    expect(audio.currentTime).toBe(55);

    // Reconcile server-initiated seek on the same streamUrl
    const es = MockEventSource.instances[0];
    act(() => {
      es.emit({
        type: 'player',
        payload: { ...pausedHydration, progress: 120 },
      });
    });
    expect(audio.currentTime).toBe(120);
    expect(result.current.localProgress).toBe(120);

    // NotAllowedError pauses cleanly and pushes autoplay-blocked toast
    const notAllowed = Object.assign(new Error('play blocked'), { name: 'NotAllowedError' });
    audio.play.mockRejectedValueOnce(notAllowed);
    act(() => {
      es.emit({
        type: 'player',
        payload: { ...pausedHydration, status: 'playing', progress: 120 },
      });
    });
    await waitFor(() => {
      expect(result.current.player.status).toBe('paused');
      expect(api.playerCommand).toHaveBeenCalledWith('pause');
      expect(result.current.toasts.length).toBeGreaterThan(0);
    });

    // Buffering state responds to native waiting/playing events
    act(() => {
      es.emit({
        type: 'player',
        payload: { ...pausedHydration, status: 'playing', progress: 120 },
      });
    });
    await waitFor(() => expect(result.current.player.status).toBe('playing'));
    act(() => {
      audio.paused = false;
      audio.dispatch('waiting');
    });
    expect(result.current.buffering).toBe(true);
    act(() => {
      audio.dispatch('playing');
    });
    expect(result.current.buffering).toBe(false);

    // OS-initiated pause (e.g. headphone unplug) syncs UI to paused and notifies core
    vi.mocked(api.playerCommand).mockClear();
    act(() => {
      audio.paused = true;
      audio.ended = false;
      audio.dispatch('pause');
    });
    expect(result.current.player.status).toBe('paused');
    expect(api.playerCommand).toHaveBeenCalledWith('pause');
  });

  it('re-bootstraps when SSE reconnects after error and refreshes localTracks on downloadDir update', async () => {
    const { result } = renderHook(() => useAppStore());
    await waitFor(() => expect(result.current.sources.state).toBe('ready'));

    expect(api.bootstrap).toHaveBeenCalledTimes(1);
    const es = MockEventSource.instances[0];

    // Normal initial open without prior error should not double-bootstrap
    act(() => {
      es.triggerOpen();
    });
    expect(api.bootstrap).toHaveBeenCalledTimes(1);

    // Error followed by reconnect open triggers re-bootstrap
    act(() => {
      es.triggerError();
      es.triggerOpen();
    });
    await waitFor(() => {
      expect(api.bootstrap).toHaveBeenCalledTimes(2);
    });

    // Changing downloadDir via updateSettings refreshes localTracks
    vi.mocked(api.listLocalTracks).mockClear();
    await act(async () => {
      await result.current.updateSettings({ downloadDir: '/Users/test/Music/Flac' }, true);
    });
    expect(api.listLocalTracks).toHaveBeenCalledTimes(1);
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

  it('switches between local and streaming modes and persists resolver/plugin updates', async () => {
    const mockResolver = {
      kind: 'meting' as const,
      enabled: true,
      endpoint: 'https://meting.example.test/api',
      credential: '',
      unmServers: '',
    };
    const mockPlugin = {
      id: 'com.demo.plugin',
      name: 'Demo Plugin',
      version: '1.0.0',
      description: 'Demo',
      author: '1Music',
      apiVersion: 1,
      capabilities: ['search', 'playback'],
      networkDomains: ['api.example.com'],
      hasAuth: false,
      authType: null,
      hasCredential: false,
      enabled: true,
      status: 'enabled' as const,
      error: null,
      archiveSha256: 'abc',
      updatedAt: 1000,
    };

    vi.spyOn(api, 'updateResolver').mockResolvedValue({
      resolvers: [mockResolver],
    });
    vi.spyOn(api, 'installPlugin').mockResolvedValue({
      ok: true,
      plugin: mockPlugin,
      plugins: [mockPlugin],
    });

    vi.spyOn(api, 'listStreamingAccounts').mockResolvedValue({
      accounts: [
        {
          platform: 'wy',
          loggedIn: true,
          userId: '12345',
          nickname: '网易测试号',
          avatarUrl: 'https://img.example.test/av.jpg',
          extraLabel: '黑胶 VIP',
          loginMethod: 'netease_qr',
          updatedAt: 2000,
        },
      ],
    });
    vi.spyOn(api, 'logoutStreamingAccount').mockResolvedValue({
      ok: true,
      accounts: [
        {
          platform: 'wy',
          loggedIn: false,
          userId: '',
          nickname: '',
          avatarUrl: null,
          extraLabel: '',
          loginMethod: '',
          updatedAt: 0,
        },
      ],
    });

    const { result } = renderHook(() => useAppStore());
    await waitFor(() => expect(result.current.sources.state).toBe('ready'));

    // Switching to streaming mode updates settings and navigates to My Streaming Library tab
    await act(async () => {
      await result.current.switchAppMode('streaming');
    });
    expect(api.updateSettings).toHaveBeenCalledWith({ appMode: 'streaming' });
    expect(result.current.settings.appMode).toBe('streaming');
    expect(result.current.tab).toBe('library');

    // Refreshing official streaming accounts updates streamingAccounts state (after QR / Google login)
    await act(async () => {
      await result.current.refreshStreamingAccounts();
    });
    expect(api.listStreamingAccounts).toHaveBeenCalled();
    expect(result.current.streamingAccounts[0].loggedIn).toBe(true);
    expect(result.current.streamingAccounts[0].nickname).toBe('网易测试号');

    // Logging out clears streaming account status
    await act(async () => {
      await result.current.logoutStreamingAccount('wy');
    });
    expect(api.logoutStreamingAccount).toHaveBeenCalledWith('wy');
    expect(result.current.streamingAccounts[0].loggedIn).toBe(false);

    // Switching back to local (third-party sources) mode navigates from streaming-only tab to search
    await act(async () => {
      await result.current.switchAppMode('local');
    });
    expect(api.updateSettings).toHaveBeenCalledWith({ appMode: 'local' });
    expect(result.current.tab).toBe('search');

    // Saving resolver config refreshes resolver state
    await act(async () => {
      await result.current.saveResolverConfig(mockResolver);
    });
    expect(result.current.resolvers).toHaveLength(1);
    expect(result.current.resolvers[0].kind).toBe('meting');

    // Installing a .melox-plugin archive updates plugins list
    await act(async () => {
      await result.current.installPluginArchive('UEsDBAoAAAAAA==');
    });
    expect(result.current.plugins).toHaveLength(1);
    expect(result.current.plugins[0].id).toBe('com.demo.plugin');
  });
});
