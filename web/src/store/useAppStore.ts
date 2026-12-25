import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  api,
  type AppMode,
  type AppSettings,
  type Appearance,
  type DownloadTask,
  type PlayMode,
  type PlayerSnapshot,
  type PluginSummary,
  type Quality,
  type ResolverConfig,
  type ServerEvent,
  type SourceScriptSummary,
  type SourceSyncSnapshot,
  type StreamingAccountStatus,
  type StreamingPlatform,
  type Track,
} from '../api/client';
import { translate, type Language, type TranslationKey } from '../i18n';
import { audioReactiveEngine } from '../motion/audioReactive';

export type NavTab =
  | 'library'
  | 'discover'
  | 'rankings'
  | 'search'
  | 'local'
  | 'downloads'
  | 'saved'
  | 'settings';

export interface ToastItem {
  id: number;
  text: string;
  tone: 'info' | 'error';
}

const DEFAULT_STREAMING_ACCOUNTS: StreamingAccountStatus[] = [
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
  {
    platform: 'tx',
    loggedIn: false,
    userId: '',
    nickname: '',
    avatarUrl: null,
    extraLabel: '',
    loginMethod: '',
    updatedAt: 0,
  },
  {
    platform: 'ytm',
    loggedIn: false,
    userId: '',
    nickname: '',
    avatarUrl: null,
    extraLabel: '',
    loginMethod: '',
    updatedAt: 0,
  },
];

const DEFAULT_PLAYER: PlayerSnapshot = {
  status: 'idle',
  track: null,
  lyric: { lyric: '', tlyric: '', rlyric: '', lxlyric: '' },
  progress: 0,
  duration: 0,
  volume: 0.85,
  playMode: 'listloop',
  queueIndex: 0,
  queueLen: 0,
};

const DEFAULT_SOURCES: SourceSyncSnapshot = {
  state: 'idle',
  totalScripts: 0,
  healthySources: 0,
  healthyByPlatform: {},
  message: '',
};

export const DEFAULT_SETTINGS: AppSettings = {
  downloadDir: '',
  language: 'zh-CN',
  appearance: 'system',
  playQuality: '320k',
  downloadQuality: 'flac24bit',
  appMode: 'local',
  thirdPartyResolversEnabled: false,
  thirdPartyMembershipOnly: false,
  reduceMotion: false,
  liquidGlassEnabled: true,
  flowingLightEnabled: true,
  playerTransitionMs: 460,
};

function applyThemeToDom(appearance: Appearance) {
  const root = document.documentElement;
  if (appearance === 'system') {
    delete root.dataset.theme;
  } else {
    root.dataset.theme = appearance;
  }
  try {
    localStorage.setItem('1music.appearance', appearance);
  } catch {
    // ignore storage errors
  }
}

export function useAppStore() {
  const [tab, setTab] = useState<NavTab>('search');
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [saved, setSaved] = useState<Track[]>([]);
  const [downloads, setDownloads] = useState<DownloadTask[]>([]);
  const [player, setPlayer] = useState<PlayerSnapshot>(DEFAULT_PLAYER);
  const [sources, setSources] = useState<SourceSyncSnapshot>(DEFAULT_SOURCES);
  const [sourceList, setSourceList] = useState<SourceScriptSummary[]>([]);
  const [resolvers, setResolvers] = useState<ResolverConfig[]>([]);
  const [plugins, setPlugins] = useState<PluginSummary[]>([]);
  const [streamingAccounts, setStreamingAccounts] = useState<StreamingAccountStatus[]>(
    DEFAULT_STREAMING_ACCOUNTS,
  );
  const [localTracks, setLocalTracks] = useState<Track[]>([]);
  const [localScanning, setLocalScanning] = useState(false);
  const [openApiUrl, setOpenApiUrl] = useState<string>('http://127.0.0.1:23330');
  const [openApiToken, setOpenApiToken] = useState<string | null>(null);
  const [detailOpen, setDetailOpen] = useState(false);
  const [queueOpen, setQueueOpen] = useState(false);
  const [queue, setQueue] = useState<Track[]>([]);
  const [queueIndex, setQueueIndex] = useState(0);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const [localProgress, setLocalProgress] = useState(0);
  const [localDuration, setLocalDuration] = useState(0);

  const audioRef = useRef<HTMLAudioElement | null>(null);
  const lastStreamUrlRef = useRef<string | null>(null);
  const lastProgressSentRef = useRef<number>(0);
  const lastFailureIdRef = useRef<string>('');
  const toastSeqRef = useRef(1);
  const langRef = useRef<Language>('zh-CN');

  useEffect(() => {
    langRef.current = settings.language;
    document.documentElement.lang = settings.language;
  }, [settings.language]);

  const t = useCallback(
    (key: TranslationKey, vars?: Record<string, string | number>) =>
      translate(settings.language, key, vars),
    [settings.language],
  );

  const pushToast = useCallback((text: string, tone: 'info' | 'error' = 'info') => {
    const id = toastSeqRef.current++;
    setToasts((prev) => [...prev.slice(-3), { id, text, tone }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((item) => item.id !== id));
    }, tone === 'error' ? 4500 : 2600);
  }, []);

  const refreshSaved = useCallback(async () => {
    try {
      const res = await api.listSaved();
      setSaved(res.tracks);
    } catch {
      // ignore
    }
  }, []);

  const refreshResolvers = useCallback(async () => {
    try {
      const res = await api.listResolvers();
      setResolvers(res.resolvers);
    } catch {
      // ignore
    }
  }, []);

  const refreshPlugins = useCallback(async () => {
    try {
      const res = await api.listPlugins();
      setPlugins(res.plugins);
    } catch {
      // ignore
    }
  }, []);

  const refreshSourcesList = useCallback(async () => {
    try {
      const res = await api.listSources();
      setSources(res.snapshot);
      setSourceList(res.sources);
    } catch {
      // ignore
    }
  }, []);

  const refreshStreamingAccounts = useCallback(async () => {
    try {
      const res = await api.listStreamingAccounts();
      setStreamingAccounts(res.accounts);
    } catch {
      // ignore
    }
  }, []);

  const refreshQueue = useCallback(async () => {
    try {
      const res = await api.getQueue();
      setQueue(res.tracks);
      setQueueIndex(res.queueIndex);
    } catch {
      // ignore
    }
  }, []);

  const localScanSeqRef = useRef(0);

  const refreshLocalTracks = useCallback(
    async (forceScan = false) => {
      const seq = ++localScanSeqRef.current;
      setLocalScanning(true);
      try {
        const res = forceScan ? await api.scanLocalTracks() : await api.listLocalTracks();
        if (seq !== localScanSeqRef.current) return;
        setLocalTracks(res.tracks);
        if (forceScan) {
          pushToast(translate(langRef.current, 'local.scannedToast', { n: res.tracks.length }));
        }
      } catch (err) {
        if (seq === localScanSeqRef.current && forceScan) {
          pushToast(String(err), 'error');
        }
      } finally {
        if (seq === localScanSeqRef.current) {
          setLocalScanning(false);
        }
      }
    },
    [pushToast],
  );

  // Initial bootstrap + SSE connection
  useEffect(() => {
    let cancelled = false;
    api
      .bootstrap()
      .then((data) => {
        if (cancelled) return;
        const mergedSettings: AppSettings = { ...DEFAULT_SETTINGS, ...data.settings };
        setSettings(mergedSettings);
        applyThemeToDom(mergedSettings.appearance);
        if (mergedSettings.appMode === 'streaming') {
          setTab((cur) => (cur === 'search' ? 'library' : cur));
        }
        setSaved(data.saved);
        setDownloads(data.downloads);
        setPlayer(data.player);
        setLocalProgress(data.player.progress || 0);
        setLocalDuration(data.player.duration || 0);
        setQueueIndex(data.player.queueIndex || 0);
        if (data.player.queueLen > 0) {
          void refreshQueue();
        }
        setSources(data.sources);
        if (data.sourceList) setSourceList(data.sourceList);
        if (data.resolvers) setResolvers(data.resolvers);
        if (data.plugins) setPlugins(data.plugins);
        if (data.streamingAccounts) setStreamingAccounts(data.streamingAccounts);
        if (data.openApiUrl) setOpenApiUrl(data.openApiUrl);
        setOpenApiToken(data.openApiToken ?? null);
      })
      .catch(() => {
        // core starting
      });

    const es = new EventSource('/api/events');
    es.onmessage = (ev) => {
      try {
        const event = JSON.parse(ev.data) as ServerEvent;
        switch (event.type) {
          case 'player': {
            const snap = event.payload;
            setPlayer(snap);
            setQueueIndex(snap.queueIndex);
            if (snap.status === 'failed' && snap.failure) {
              const sig = `${snap.track?.id ?? ''}:${snap.failure.code}:${snap.failure.attempts.length}`;
              if (sig !== lastFailureIdRef.current) {
                lastFailureIdRef.current = sig;
                const msg =
                  langRef.current === 'en' ? snap.failure.summaryEn : snap.failure.summary;
                pushToast(msg, 'error');
              }
            }
            break;
          }
          case 'download': {
            const task = event.payload;
            setDownloads((prev) => {
              const idx = prev.findIndex((x) => x.id === task.id);
              if (idx === -1) return [task, ...prev];
              const next = [...prev];
              next[idx] = task;
              return next;
            });
            break;
          }
          case 'download_removed': {
            const removed = new Set(event.payload.ids);
            setDownloads((prev) => prev.filter((x) => !removed.has(x.id)));
            break;
          }
          case 'saved_updated':
            void refreshSaved();
            break;
          case 'settings': {
            const merged: AppSettings = { ...DEFAULT_SETTINGS, ...event.payload };
            setSettings(merged);
            applyThemeToDom(merged.appearance);
            setTab((cur) => {
              if (merged.appMode === 'streaming' && (cur === 'local' || cur === 'downloads')) {
                return 'library';
              }
              if (
                merged.appMode === 'local' &&
                (cur === 'library' || cur === 'discover' || cur === 'rankings')
              ) {
                return 'search';
              }
              return cur;
            });
            break;
          }
          case 'sources':
            setSources(event.payload);
            if (event.payload.state === 'ready' || event.payload.state === 'error') {
              void refreshSourcesList();
            }
            break;
          case 'resolvers_updated':
            void refreshResolvers();
            break;
          case 'plugins_updated':
            void refreshPlugins();
            break;
          case 'accounts_updated':
            void refreshStreamingAccounts();
            break;
          case 'queue_updated':
            void refreshQueue();
            break;
        }
      } catch {
        // ignore malformed SSE
      }
    };

    return () => {
      cancelled = true;
      es.close();
    };
  }, [
    pushToast,
    refreshSaved,
    refreshResolvers,
    refreshPlugins,
    refreshSourcesList,
    refreshStreamingAccounts,
    refreshQueue,
  ]);

  // HTMLAudioElement lifecycle, Web Audio reactive bridge & MediaSession sync
  useEffect(() => {
    const audio = new Audio();
    audio.preload = 'auto';
    audio.crossOrigin = 'anonymous';
    audioRef.current = audio;
    audioReactiveEngine.attach(audio);

    const onTimeUpdate = () => {
      const cur = audio.currentTime || 0;
      const dur = Number.isFinite(audio.duration) ? audio.duration : 0;
      setLocalProgress(cur);
      if (dur > 0) setLocalDuration(dur);
      const now = Date.now();
      if (now - lastProgressSentRef.current > 1000) {
        lastProgressSentRef.current = now;
        void api.reportProgress(cur, dur > 0 ? dur : undefined).catch(() => {});
      }
    };

    const onLoadedMetadata = () => {
      if (Number.isFinite(audio.duration) && audio.duration > 0) {
        setLocalDuration(audio.duration);
      }
    };

    const onEnded = () => {
      void api.playerCommand('next').catch(() => {});
    };

    const onError = () => {
      if (!audio.src) return;
      const code = audio.error?.code;
      const detail =
        code === 3
          ? 'MEDIA_ERR_DECODE'
          : code === 4
            ? 'MEDIA_ERR_SRC_NOT_SUPPORTED'
            : 'MEDIA_ERR_NETWORK';
      void api.reportDecodeError(detail).catch(() => {});
    };

    audio.addEventListener('timeupdate', onTimeUpdate);
    audio.addEventListener('loadedmetadata', onLoadedMetadata);
    audio.addEventListener('ended', onEnded);
    audio.addEventListener('error', onError);

    return () => {
      audio.pause();
      audio.src = '';
      audio.removeEventListener('timeupdate', onTimeUpdate);
      audio.removeEventListener('loadedmetadata', onLoadedMetadata);
      audio.removeEventListener('ended', onEnded);
      audio.removeEventListener('error', onError);
      audioReactiveEngine.dispose();
    };
  }, []);

  // Synchronize PlayerSnapshot -> HTMLAudioElement
  useEffect(() => {
    const audio = audioRef.current;
    if (!audio) return;

    audio.volume = player.volume;

    if (player.streamUrl && player.streamUrl !== lastStreamUrlRef.current) {
      const isHydration = lastStreamUrlRef.current === null && player.progress > 0;
      lastStreamUrlRef.current = player.streamUrl;
      audio.src = player.streamUrl;
      if (isHydration) {
        audio.currentTime = player.progress;
        setLocalProgress(player.progress);
      } else {
        setLocalProgress(0);
      }
      setLocalDuration(player.duration || 0);
      if (player.status === 'playing') {
        void audio.play().catch((err) => {
          if (err?.name && err.name !== 'AbortError' && err.name !== 'NotAllowedError') {
            void api.reportDecodeError(String(err.message || err.name)).catch(() => {});
          }
        });
      }
    } else if (!player.streamUrl && lastStreamUrlRef.current) {
      lastStreamUrlRef.current = null;
      audio.pause();
      audio.removeAttribute('src');
    } else if (player.status === 'playing' && audio.paused && audio.src) {
      void audio.play().catch(() => {});
    } else if (player.status !== 'playing' && !audio.paused) {
      audio.pause();
    }

    if ('mediaSession' in navigator && player.track) {
      navigator.mediaSession.metadata = new MediaMetadata({
        title: player.track.name,
        artist: player.track.singer,
        album: player.track.albumName,
        artwork: player.track.picUrl ? [{ src: player.track.picUrl }] : [],
      });
      navigator.mediaSession.setActionHandler('play', () => {
        audioReactiveEngine.resumeIfSuspended();
        void api.playerCommand('play').catch(() => {});
      });
      navigator.mediaSession.setActionHandler('pause', () => void api.playerCommand('pause').catch(() => {}));
      navigator.mediaSession.setActionHandler('nexttrack', () => {
        audioReactiveEngine.resumeIfSuspended();
        void api.playerCommand('next').catch(() => {});
      });
      navigator.mediaSession.setActionHandler('previoustrack', () => {
        audioReactiveEngine.resumeIfSuspended();
        void api.playerCommand('prev').catch(() => {});
      });
    }
  }, [player.streamUrl, player.status, player.volume, player.track, player.duration, player.progress]);

  const savedIds = useMemo(() => new Set(saved.map((item) => item.id)), [saved]);

  const playTrack = useCallback(
    async (track: Track, queue?: Track[]) => {
      lastFailureIdRef.current = '';
      audioReactiveEngine.resumeIfSuspended();
      try {
        const snap = await api.playTrack(track, queue);
        setPlayer(snap);
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast],
  );

  const togglePlayPause = useCallback(async () => {
    if (!player.track) return;
    audioReactiveEngine.resumeIfSuspended();
    try {
      if (player.status === 'failed') {
        await api.playerCommand('retry');
        return;
      }
      await api.playerCommand(player.status === 'playing' ? 'pause' : 'play');
    } catch (err) {
      pushToast(String(err), 'error');
    }
  }, [player.status, player.track, pushToast]);

  // Global keyboard shortcuts (Esc closes QueueDrawer before PlayDetail, Space toggles play when not typing/interacting)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        if (queueOpen) {
          setQueueOpen(false);
          return;
        }
        if (detailOpen) {
          setDetailOpen(false);
          return;
        }
      }
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      if (
        tag === 'INPUT' ||
        tag === 'TEXTAREA' ||
        tag === 'SELECT' ||
        tag === 'BUTTON' ||
        tag === 'A' ||
        target?.isContentEditable
      ) {
        return;
      }
      if (e.code === 'Space' && player.track) {
        e.preventDefault();
        void togglePlayPause();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [queueOpen, detailOpen, player.track, togglePlayPause]);

  // Refresh queue whenever the drawer is opened
  useEffect(() => {
    if (!queueOpen) return;
    let cancelled = false;
    api
      .getQueue()
      .then((res) => {
        if (cancelled) return;
        setQueue(res.tracks);
        setQueueIndex(res.queueIndex);
      })
      .catch(() => {
        // ignore
      });
    return () => {
      cancelled = true;
    };
  }, [queueOpen]);

  const setPlayMode = useCallback(
    async (mode: PlayMode) => {
      setPlayer((p) => ({ ...p, playMode: mode }));
      try {
        const snap = await api.playerCommand('mode', { playMode: mode });
        setPlayer(snap);
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast],
  );

  const enqueueNext = useCallback(
    async (tracks: Track[]) => {
      if (tracks.length === 0) return;
      try {
        const res = await api.enqueueNext(tracks);
        setQueue(res.tracks);
        setQueueIndex(res.queueIndex);
        setPlayer((p) => ({ ...p, queueIndex: res.queueIndex, queueLen: res.queueLen }));
        const label = tracks.length === 1 ? tracks[0].name : t('queue.trackCount', { n: tracks.length });
        pushToast(t('track.addedPlayNextToast', { name: label }));
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast, t],
  );

  const appendToQueue = useCallback(
    async (tracks: Track[]) => {
      if (tracks.length === 0) return;
      try {
        const res = await api.appendQueue(tracks);
        setQueue(res.tracks);
        setQueueIndex(res.queueIndex);
        setPlayer((p) => ({ ...p, queueIndex: res.queueIndex, queueLen: res.queueLen }));
        const label = tracks.length === 1 ? tracks[0].name : t('queue.trackCount', { n: tracks.length });
        pushToast(t('track.addedToQueueToast', { name: label }));
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast, t],
  );

  const reorderQueue = useCallback(
    async (fromIndex: number, toIndex: number) => {
      if (fromIndex === toIndex) return;
      try {
        const res = await api.reorderQueue(fromIndex, toIndex);
        setQueue(res.tracks);
        setQueueIndex(res.queueIndex);
        setPlayer((p) => ({ ...p, queueIndex: res.queueIndex, queueLen: res.queueLen }));
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast],
  );

  const removeQueueItem = useCallback(
    async (index: number) => {
      try {
        const res = await api.removeQueueItem(index);
        setQueue(res.tracks);
        setQueueIndex(res.queueIndex);
        setPlayer((p) => ({ ...p, queueIndex: res.queueIndex, queueLen: res.queueLen }));
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast],
  );

  const clearQueue = useCallback(async () => {
    try {
      const res = await api.clearQueue();
      setQueue(res.tracks);
      setQueueIndex(res.queueIndex);
      setPlayer((p) => ({ ...p, queueIndex: res.queueIndex, queueLen: res.queueLen }));
      pushToast(t('queue.clearedToast'));
    } catch (err) {
      pushToast(String(err), 'error');
    }
  }, [pushToast, t]);

  const jumpToQueueIndex = useCallback(
    async (index: number) => {
      lastFailureIdRef.current = '';
      audioReactiveEngine.resumeIfSuspended();
      try {
        const snap = await api.jumpQueue(index);
        setPlayer(snap);
        setQueueIndex(snap.queueIndex);
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast],
  );

  const seekTo = useCallback(async (secs: number) => {
    const audio = audioRef.current;
    if (audio && audio.src) {
      audio.currentTime = secs;
    }
    setLocalProgress(secs);
    await api.playerCommand('seek', { offset: secs }).catch(() => {});
  }, []);

  const setVolume = useCallback(async (vol: number) => {
    if (audioRef.current) audioRef.current.volume = vol;
    setPlayer((p) => ({ ...p, volume: vol }));
    await api.playerCommand('volume', { volume: vol }).catch(() => {});
  }, []);

  const toggleSaveTrack = useCallback(
    async (track: Track) => {
      const exists = saved.some((x) => x.id === track.id);
      try {
        if (exists) {
          await api.removeSaved(track.id);
          setSaved((prev) => prev.filter((x) => x.id !== track.id));
          pushToast(t('track.unsavedToast'));
        } else {
          await api.addSaved(track);
          setSaved((prev) => [track, ...prev.filter((x) => x.id !== track.id)]);
          pushToast(t('track.savedToast'));
        }
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [saved, pushToast, t],
  );

  const enqueueDownloads = useCallback(
    async (tracks: Track[], qualityOverride?: Quality) => {
      if (tracks.length === 0) return;
      try {
        await api.enqueueDownloads(tracks, qualityOverride ?? settings.downloadQuality);
        pushToast(t('track.downloadQueued', { n: tracks.length }));
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast, settings.downloadQuality, t],
  );

  const updateSettings = useCallback(
    async (patch: Partial<AppSettings>, notify = false): Promise<boolean> => {
      try {
        const updated = await api.updateSettings(patch);
        const merged: AppSettings = { ...DEFAULT_SETTINGS, ...updated };
        setSettings(merged);
        applyThemeToDom(merged.appearance);
        if (notify) {
          pushToast(translate(merged.language, 'settings.savedToast'));
        }
        return true;
      } catch (err) {
        pushToast(String(err), 'error');
        return false;
      }
    },
    [pushToast],
  );

  const switchAppMode = useCallback(
    async (mode: AppMode) => {
      if (mode === settings.appMode) return;
      const ok = await updateSettings({ appMode: mode }, false);
      if (!ok) return;
      if (mode === 'streaming') {
        if (tab === 'local' || tab === 'search' || tab === 'downloads') setTab('library');
        pushToast(t('mode.switchedToStreaming'));
      } else {
        if (tab === 'library' || tab === 'discover' || tab === 'rankings') setTab('search');
        pushToast(t('mode.switchedToLocal'));
      }
    },
    [settings.appMode, tab, updateSettings, pushToast, t],
  );

  const logoutStreamingAccount = useCallback(
    async (platform: StreamingPlatform) => {
      try {
        const res = await api.logoutStreamingAccount(platform);
        setStreamingAccounts(res.accounts);
        pushToast(
          t('streaming.logoutSuccess', {
            platform: t(`streaming.platform.${platform}` as TranslationKey),
          }),
        );
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast, t],
  );

  const changePlayQuality = useCallback(
    async (quality: Quality) => {
      const ok = await updateSettings({ playQuality: quality }, false);
      if (!ok) return;
      if (player.track) {
        lastFailureIdRef.current = '';
        try {
          const snap = await api.playerCommand('quality', { quality });
          setPlayer(snap);
        } catch (err) {
          pushToast(String(err), 'error');
        }
      }
    },
    [player.track, pushToast, updateSettings],
  );

  const changeDownloadQuality = useCallback(
    async (quality: Quality) => {
      await updateSettings({ downloadQuality: quality }, true);
    },
    [updateSettings],
  );

  const cycleTheme = useCallback(() => {
    const isDarkNow =
      settings.appearance === 'dark' ||
      (settings.appearance === 'system' &&
        window.matchMedia('(prefers-color-scheme: dark)').matches);
    const next: Appearance = isDarkNow ? 'light' : 'dark';
    void updateSettings({ appearance: next }, false);
  }, [settings.appearance, updateSettings]);

  const resyncSources = useCallback(async () => {
    try {
      const res = await api.syncSources();
      setSources(res.snapshot);
      if (res.sources) setSourceList(res.sources);
      pushToast(t('sources.syncedToast', { n: res.snapshot.healthySources }));
    } catch (err) {
      pushToast(String(err), 'error');
    }
  }, [pushToast, t]);

  const importLxScript = useCallback(
    async (filename: string, script: string) => {
      try {
        const res = await api.importLxScript(filename, script);
        setSourceList(res.sources);
        setSources(res.snapshot);
        pushToast(t('settings.lxImported', { name: res.source.name }));
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast, t],
  );

  const toggleLxScript = useCallback(
    async (id: string, enabled: boolean) => {
      try {
        const res = await api.toggleLxScript(id, enabled);
        setSourceList(res.sources);
        setSources(res.snapshot);
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast],
  );

  const deleteLxScript = useCallback(
    async (id: string) => {
      try {
        const res = await api.deleteLxScript(id);
        setSourceList(res.sources);
        setSources(res.snapshot);
        pushToast(t('settings.lxDeleted'));
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast, t],
  );

  const saveResolverConfig = useCallback(
    async (cfg: ResolverConfig): Promise<boolean> => {
      try {
        const res = await api.updateResolver(cfg);
        setResolvers(res.resolvers);
        pushToast(t('settings.resolverSaved', { name: cfg.kind.toUpperCase() }));
        return true;
      } catch (err) {
        pushToast(String(err), 'error');
        return false;
      }
    },
    [pushToast, t],
  );

  const installPluginArchive = useCallback(
    async (archiveBase64: string) => {
      try {
        const res = await api.installPlugin(archiveBase64);
        setPlugins(res.plugins);
        pushToast(t('settings.pluginInstalled', { name: res.plugin.name }));
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast, t],
  );

  const togglePlugin = useCallback(
    async (id: string, enabled: boolean) => {
      try {
        const res = await api.togglePlugin(id, enabled);
        setPlugins(res.plugins);
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast],
  );

  const uninstallPlugin = useCallback(
    async (id: string) => {
      try {
        const res = await api.uninstallPlugin(id);
        setPlugins(res.plugins);
        pushToast(t('settings.pluginUninstalled'));
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast, t],
  );

  const setPluginCredential = useCallback(
    async (id: string, token: string | null): Promise<boolean> => {
      try {
        const res = await api.setPluginCredential(id, token);
        setPlugins(res.plugins);
        pushToast(t('settings.savedToast'));
        return true;
      } catch (err) {
        pushToast(String(err), 'error');
        return false;
      }
    },
    [pushToast, t],
  );

  return {
    tab,
    setTab,
    settings,
    updateSettings,
    switchAppMode,
    changePlayQuality,
    changeDownloadQuality,
    cycleTheme,
    saved,
    savedIds,
    toggleSaveTrack,
    downloads,
    enqueueDownloads,
    localTracks,
    localScanning,
    refreshLocalTracks,
    player,
    localProgress,
    localDuration: localDuration || player.duration || 0,
    playTrack,
    togglePlayPause,
    seekTo,
    setVolume,
    setPlayMode,
    queue,
    queueIndex,
    queueOpen,
    setQueueOpen,
    refreshQueue,
    enqueueNext,
    appendToQueue,
    reorderQueue,
    removeQueueItem,
    clearQueue,
    jumpToQueueIndex,
    sources,
    sourceList,
    resyncSources,
    refreshSourcesList,
    importLxScript,
    toggleLxScript,
    deleteLxScript,
    resolvers,
    saveResolverConfig,
    plugins,
    installPluginArchive,
    togglePlugin,
    uninstallPlugin,
    setPluginCredential,
    streamingAccounts,
    refreshStreamingAccounts,
    logoutStreamingAccount,
    openApiUrl,
    openApiToken,
    detailOpen,
    setDetailOpen,
    toasts,
    pushToast,
    t,
  };
}
