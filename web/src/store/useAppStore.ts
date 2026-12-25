import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  api,
  type AppMode,
  type AppSettings,
  type Appearance,
  type DownloadTask,
  type PlayHistoryEntry,
  type PlayMode,
  type PlayStatus,
  type PlayerSnapshot,
  type PluginSummary,
  type Quality,
  type QueueSnapshot,
  type ResolverConfig,
  type ServerEvent,
  type SourceScriptSummary,
  type SourceSyncSnapshot,
  type StreamingAccountStatus,
  type StreamingPlatform,
  type Track,
  type UserPlaylistDetail,
  type UserPlaylistSummary,
} from '../api/client';
import { translate, type Language, type TranslationKey } from '../i18n';
import { audioReactiveEngine } from '../motion/audioReactive';

export type NavTab =
  | 'library'
  | 'discover'
  | 'rankings'
  | 'search'
  | 'local'
  | 'playlists'
  | 'downloads'
  | 'saved'
  | 'settings';

export type SleepTimerMode = 'off' | 15 | 30 | 45 | 60 | 'eot';
export const PLAYBACK_RATES = [0.75, 1, 1.25, 1.5] as const;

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
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const [localProgress, setLocalProgress] = useState(0);
  const [localDuration, setLocalDuration] = useState(0);
  const [buffering, setBuffering] = useState(false);
  const [queue, setQueue] = useState<Track[]>([]);
  const [queueIndex, setQueueIndex] = useState<number>(0);
  const [playlists, setPlaylists] = useState<UserPlaylistSummary[]>([]);
  const [history, setHistory] = useState<PlayHistoryEntry[]>([]);
  const [searchHistory, setSearchHistory] = useState<string[]>([]);
  const [playbackRate, setPlaybackRateState] = useState<number>(1);
  const [sleepTimerMode, setSleepTimerMode] = useState<SleepTimerMode>('off');
  const [sleepTimerRemainingSecs, setSleepTimerRemainingSecs] = useState<number | null>(null);

  const audioRef = useRef<HTMLAudioElement | null>(null);
  const lastStreamUrlRef = useRef<string | null>(null);
  const lastProgressSentRef = useRef<number>(0);
  const lastFailureIdRef = useRef<string>('');
  const toastSeqRef = useRef(1);
  const langRef = useRef<Language>('zh-CN');
  const playerStatusRef = useRef<PlayStatus>(DEFAULT_PLAYER.status);
  const playerVolumeRef = useRef<number>(DEFAULT_PLAYER.volume);
  const preMuteVolumeRef = useRef<number>(DEFAULT_PLAYER.volume);
  const playbackRateRef = useRef<number>(1);
  const sleepTimerModeRef = useRef<SleepTimerMode>('off');
  const sleepTimerEndsAtRef = useRef<number | null>(null);
  const settingsDownloadDirRef = useRef<string>(DEFAULT_SETTINGS.downloadDir);
  const pendingSeekRef = useRef<number | null>(null);
  const isScrubbingRef = useRef<boolean>(false);
  const localSeekGraceUntilRef = useRef<number>(0);
  const srcSwapUntilRef = useRef<number>(0);
  const programmaticPlayRef = useRef<boolean>(false);
  const completedDownloadIdsRef = useRef<Set<string>>(new Set());
  const volumeTimerRef = useRef<number | null>(null);
  const lastVolumeSentRef = useRef<number>(0);
  const pendingVolumeRef = useRef<number | null>(null);

  useEffect(() => {
    langRef.current = settings.language;
    document.documentElement.lang = settings.language;
  }, [settings.language]);

  useEffect(() => {
    settingsDownloadDirRef.current = settings.downloadDir;
  }, [settings.downloadDir]);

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

  const applyQueueSnapshot = useCallback((snap: QueueSnapshot) => {
    const list = snap.tracks ?? snap.queue ?? [];
    const nextIdx = snap.queueIndex ?? 0;
    const nextLen = snap.queueLen ?? list.length;
    setQueue(list);
    setQueueIndex(nextIdx);
    setPlayer((prev) => ({
      ...prev,
      queueIndex: nextIdx,
      queueLen: nextLen,
      playMode: snap.playMode ?? prev.playMode,
    }));
  }, []);

  const refreshSaved = useCallback(async () => {
    try {
      const res = await api.listSaved();
      setSaved(res.tracks);
    } catch {
      // ignore
    }
  }, []);

  const refreshPlaylists = useCallback(async () => {
    try {
      const res = await api.listPlaylists();
      setPlaylists(res.playlists);
    } catch {
      // ignore
    }
  }, []);

  const refreshHistory = useCallback(async () => {
    try {
      const res = await api.listHistory();
      setHistory(res.entries);
    } catch {
      // ignore
    }
  }, []);

  const refreshSearchHistory = useCallback(async () => {
    try {
      const res = await api.listSearchHistory();
      setSearchHistory(res.queries);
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
      const res = await api.getPlayerQueue();
      const list = res.tracks ?? res.queue ?? [];
      setQueue(list);
      setQueueIndex(res.queueIndex ?? 0);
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

  // Initial bootstrap (with retry backoff) + SSE connection (re-bootstrap on reconnect)
  useEffect(() => {
    let cancelled = false;
    const retryTimers = new Set<number>();

    const applyBootstrap = (data: Awaited<ReturnType<typeof api.bootstrap>>) => {
      const mergedSettings: AppSettings = { ...DEFAULT_SETTINGS, ...data.settings };
      settingsDownloadDirRef.current = mergedSettings.downloadDir;
      setSettings(mergedSettings);
      applyThemeToDom(mergedSettings.appearance);
      if (mergedSettings.appMode === 'streaming') {
        setTab((cur) => (cur === 'search' ? 'library' : cur));
      }
      setSaved(data.saved);
      if (data.playlists) setPlaylists(data.playlists);
      if (data.history) setHistory(data.history);
      if (data.searchHistory) setSearchHistory(data.searchHistory);
      completedDownloadIdsRef.current = new Set(
        data.downloads.filter((d) => d.status === 'completed').map((d) => d.id),
      );
      setDownloads(data.downloads);
      playerStatusRef.current = data.player.status;
      playerVolumeRef.current = data.player.volume;
      if (data.player.volume > 0.01) {
        preMuteVolumeRef.current = data.player.volume;
      }
      setPlayer(data.player);
      setQueueIndex(data.queue?.queueIndex ?? data.player.queueIndex ?? 0);
      if (data.queue) {
        setQueue(data.queue.tracks ?? data.queue.queue ?? []);
      }
      setLocalProgress(data.player.progress || 0);
      setLocalDuration(data.player.duration || 0);
      setSources(data.sources);
      if (data.sourceList) setSourceList(data.sourceList);
      if (data.resolvers) setResolvers(data.resolvers);
      if (data.plugins) setPlugins(data.plugins);
      if (data.streamingAccounts) setStreamingAccounts(data.streamingAccounts);
      if (data.openApiUrl) setOpenApiUrl(data.openApiUrl);
      setOpenApiToken(data.openApiToken ?? null);
    };

    const runBootstrapWithRetry = async () => {
      const delays = [0, 500, 1200, 2200, 3500];
      for (let attempt = 0; attempt < delays.length; attempt++) {
        if (cancelled) return;
        const delay = delays[attempt];
        if (delay > 0) {
          await new Promise<void>((resolve) => {
            const tid = window.setTimeout(() => {
              retryTimers.delete(tid);
              resolve();
            }, delay);
            retryTimers.add(tid);
          });
          if (cancelled) return;
        }
        try {
          const data = await api.bootstrap();
          if (cancelled) return;
          applyBootstrap(data);
          void refreshLocalTracks(false);
          if (!data.queue) {
            void refreshQueue();
          }
          return;
        } catch {
          // core still starting; retry with backoff
        }
      }
    };

    void runBootstrapWithRetry();

    let sseHadError = false;
    const es = new EventSource('/api/events');
    es.onerror = () => {
      sseHadError = true;
    };
    es.onopen = () => {
      if (sseHadError && !cancelled) {
        sseHadError = false;
        void runBootstrapWithRetry();
      }
    };
    es.onmessage = (ev) => {
      try {
        const event = JSON.parse(ev.data) as ServerEvent;
        switch (event.type) {
          case 'player': {
            const snap = event.payload;
            playerStatusRef.current = snap.status;
            playerVolumeRef.current = snap.volume;
            if (snap.volume > 0.01) {
              preMuteVolumeRef.current = snap.volume;
            }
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
            if (task.status === 'completed' && !completedDownloadIdsRef.current.has(task.id)) {
              completedDownloadIdsRef.current.add(task.id);
              void refreshLocalTracks(false);
            }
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
            for (const id of removed) completedDownloadIdsRef.current.delete(id);
            setDownloads((prev) => prev.filter((x) => !removed.has(x.id)));
            break;
          }
          case 'saved_updated':
            void refreshSaved();
            break;
          case 'queue_updated':
            void refreshQueue();
            break;
          case 'playlists_updated':
            void refreshPlaylists();
            break;
          case 'history_updated':
            void refreshHistory();
            break;
          case 'settings': {
            const merged: AppSettings = { ...DEFAULT_SETTINGS, ...event.payload };
            const dirChanged = merged.downloadDir !== settingsDownloadDirRef.current;
            settingsDownloadDirRef.current = merged.downloadDir;
            setSettings(merged);
            applyThemeToDom(merged.appearance);
            if (dirChanged) {
              void refreshLocalTracks(false);
            }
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
        }
      } catch {
        // ignore malformed SSE
      }
    };

    return () => {
      cancelled = true;
      for (const tid of retryTimers) window.clearTimeout(tid);
      retryTimers.clear();
      es.close();
    };
  }, [
    pushToast,
    refreshSaved,
    refreshPlaylists,
    refreshHistory,
    refreshResolvers,
    refreshPlugins,
    refreshSourcesList,
    refreshStreamingAccounts,
    refreshLocalTracks,
    refreshQueue,
  ]);

  // Keep play queue synced whenever queue length or active track changes
  useEffect(() => {
    if (player.queueLen <= 0 && !player.track?.id) return;
    let cancelled = false;
    api
      .getPlayerQueue()
      .then((res) => {
        if (!cancelled) {
          setQueue(res.tracks ?? res.queue ?? []);
          setQueueIndex(res.queueIndex ?? 0);
        }
      })
      .catch(() => {
        // ignore
      });
    return () => {
      cancelled = true;
    };
  }, [player.queueLen, player.track?.id]);

  // Cleanup pending volume throttle timer on unmount
  useEffect(() => {
    return () => {
      if (volumeTimerRef.current !== null) {
        window.clearTimeout(volumeTimerRef.current);
        volumeTimerRef.current = null;
      }
    };
  }, []);

  // Timed Sleep Timer countdown & 3-second gentle volume fade-out
  useEffect(() => {
    if (typeof sleepTimerMode !== 'number') return;
    const tick = () => {
      const endsAt = sleepTimerEndsAtRef.current;
      if (!endsAt) return;
      const remMs = endsAt - Date.now();
      if (remMs <= 0) {
        sleepTimerModeRef.current = 'off';
        sleepTimerEndsAtRef.current = null;
        setSleepTimerMode('off');
        setSleepTimerRemainingSecs(null);
        const audio = audioRef.current;
        if (audio) {
          audio.pause();
          audio.volume = playerVolumeRef.current;
        }
        playerStatusRef.current = 'paused';
        setPlayer((p) => (p.status === 'playing' ? { ...p, status: 'paused' } : p));
        void api.playerCommand('pause').catch(() => {});
        pushToast(translate(langRef.current, 'sleepTimer.completedToast'));
      } else {
        setSleepTimerRemainingSecs(Math.ceil(remMs / 1000));
        if (remMs <= 3000 && audioRef.current && !audioRef.current.paused) {
          audioRef.current.volume = playerVolumeRef.current * Math.max(0.05, remMs / 3000);
        }
      }
    };
    const timerId = window.setInterval(tick, 500);
    return () => window.clearInterval(timerId);
  }, [sleepTimerMode, pushToast]);

  // HTMLAudioElement lifecycle & native OS audio event sync (without Web Audio hijacking)
  useEffect(() => {
    const audio = new Audio();
    audio.preload = 'auto';
    audioRef.current = audio;
    audioReactiveEngine.attach(audio);

    const applyPlaybackRate = () => {
      try {
        audio.playbackRate = playbackRateRef.current;
        if ('preservesPitch' in audio) {
          audio.preservesPitch = true;
        }
      } catch {
        // ignore unsupported browser playbackRate edge cases
      }
    };

    const onTimeUpdate = () => {
      const cur = audio.currentTime || 0;
      const dur = Number.isFinite(audio.duration) ? audio.duration : 0;
      if (!isScrubbingRef.current) {
        setLocalProgress(cur);
      }
      if (dur > 0) setLocalDuration(dur);
      const now = Date.now();
      if (now - lastProgressSentRef.current > 1000) {
        lastProgressSentRef.current = now;
        void api.reportProgress(cur, dur > 0 ? dur : undefined).catch(() => {});
      }
    };

    const onLoadedMetadata = () => {
      applyPlaybackRate();
      if (Number.isFinite(audio.duration) && audio.duration > 0) {
        setLocalDuration(audio.duration);
      }
      if (pendingSeekRef.current !== null) {
        const target = pendingSeekRef.current;
        pendingSeekRef.current = null;
        const clamped =
          Number.isFinite(audio.duration) && audio.duration > 0
            ? Math.min(target, audio.duration)
            : target;
        audio.currentTime = clamped;
        setLocalProgress(clamped);
      }
    };

    const onPlay = () => {
      applyPlaybackRate();
      const wasProgrammatic = programmaticPlayRef.current;
      programmaticPlayRef.current = false;
      if (!wasProgrammatic && lastStreamUrlRef.current && playerStatusRef.current === 'paused') {
        playerStatusRef.current = 'playing';
        setPlayer((p) => (p.status === 'paused' ? { ...p, status: 'playing' } : p));
        void api.playerCommand('play').catch(() => {});
      }
    };

    const onPause = () => {
      setBuffering(false);
      // Sync genuine OS-initiated pauses (headphone unplug, Control Center) without fighting swaps/ends
      if (
        !audio.ended &&
        audio.paused &&
        lastStreamUrlRef.current &&
        playerStatusRef.current === 'playing' &&
        Date.now() > srcSwapUntilRef.current
      ) {
        playerStatusRef.current = 'paused';
        setPlayer((p) => (p.status === 'playing' ? { ...p, status: 'paused' } : p));
        void api.playerCommand('pause').catch(() => {});
      }
    };

    const onWaiting = () => {
      if (lastStreamUrlRef.current && !audio.paused && playerStatusRef.current === 'playing') {
        setBuffering(true);
      }
    };

    const onStalled = () => {
      if (lastStreamUrlRef.current && !audio.paused && playerStatusRef.current === 'playing') {
        setBuffering(true);
      }
    };

    const onPlaying = () => {
      setBuffering(false);
      srcSwapUntilRef.current = 0;
    };

    const onCanPlay = () => {
      setBuffering(false);
    };

    const onEnded = () => {
      setBuffering(false);
      if (sleepTimerModeRef.current === 'eot') {
        sleepTimerModeRef.current = 'off';
        sleepTimerEndsAtRef.current = null;
        setSleepTimerMode('off');
        setSleepTimerRemainingSecs(null);
        playerStatusRef.current = 'paused';
        setPlayer((p) => ({ ...p, status: 'paused' }));
        void api.playerCommand('pause').catch(() => {});
        pushToast(translate(langRef.current, 'sleepTimer.completedToast'));
        return;
      }
      void api.playerCommand('next').catch(() => {});
    };

    const onError = () => {
      setBuffering(false);
      const streamUrl = lastStreamUrlRef.current;
      if (!audio.src || !streamUrl) return;
      const code = audio.error?.code;
      const detail =
        code === 3
          ? 'MEDIA_ERR_DECODE'
          : code === 4
            ? 'MEDIA_ERR_SRC_NOT_SUPPORTED'
            : 'MEDIA_ERR_NETWORK';
      void api.reportDecodeError(detail, streamUrl).catch(() => {});
    };

    audio.addEventListener('timeupdate', onTimeUpdate);
    audio.addEventListener('loadedmetadata', onLoadedMetadata);
    audio.addEventListener('play', onPlay);
    audio.addEventListener('pause', onPause);
    audio.addEventListener('waiting', onWaiting);
    audio.addEventListener('stalled', onStalled);
    audio.addEventListener('playing', onPlaying);
    audio.addEventListener('canplay', onCanPlay);
    audio.addEventListener('ended', onEnded);
    audio.addEventListener('error', onError);

    return () => {
      playerStatusRef.current = 'idle';
      audio.pause();
      audio.src = '';
      audio.removeEventListener('timeupdate', onTimeUpdate);
      audio.removeEventListener('loadedmetadata', onLoadedMetadata);
      audio.removeEventListener('play', onPlay);
      audio.removeEventListener('pause', onPause);
      audio.removeEventListener('waiting', onWaiting);
      audio.removeEventListener('stalled', onStalled);
      audio.removeEventListener('playing', onPlaying);
      audio.removeEventListener('canplay', onCanPlay);
      audio.removeEventListener('ended', onEnded);
      audio.removeEventListener('error', onError);
      audioReactiveEngine.dispose();
    };
  }, [pushToast]);

  // Synchronize PlayerSnapshot -> HTMLAudioElement & MediaSession
  useEffect(() => {
    const audio = audioRef.current;
    if (!audio) return;

    playerStatusRef.current = player.status;
    playerVolumeRef.current = player.volume;
    audio.volume = player.volume;

    const playAudioSafely = (streamUrl: string | null) => {
      programmaticPlayRef.current = true;
      void audio
        .play()
        .then(() => {
          programmaticPlayRef.current = false;
        })
        .catch((err: { name?: string; message?: string } | null) => {
          programmaticPlayRef.current = false;
          if (streamUrl && lastStreamUrlRef.current !== streamUrl) return;
          if (err?.name === 'NotAllowedError') {
            playerStatusRef.current = 'paused';
            setBuffering(false);
            setPlayer((prev) =>
              prev.status === 'playing' ? { ...prev, status: 'paused' } : prev,
            );
            void api.playerCommand('pause').catch(() => {});
            pushToast(translate(langRef.current, 'player.autoplayBlocked'), 'info');
          } else if (err?.name && err.name !== 'AbortError') {
            setBuffering(false);
            void api
              .reportDecodeError(String(err.message || err.name), streamUrl ?? undefined)
              .catch(() => {});
          }
        });
    };

    if (player.streamUrl && player.streamUrl !== lastStreamUrlRef.current) {
      const isHydration = lastStreamUrlRef.current === null && player.progress > 0;
      lastStreamUrlRef.current = player.streamUrl;
      srcSwapUntilRef.current = Date.now() + 250;
      audio.src = player.streamUrl;
      if (isHydration) {
        // Defer seek until `loadedmetadata` so we never seek while `readyState === 0`
        pendingSeekRef.current = player.progress;
        setLocalProgress(player.progress);
      } else {
        pendingSeekRef.current = null;
        setLocalProgress(0);
      }
      setLocalDuration(player.duration || 0);
      if (player.status === 'playing') {
        playAudioSafely(player.streamUrl);
      }
    } else if (!player.streamUrl && lastStreamUrlRef.current) {
      lastStreamUrlRef.current = null;
      pendingSeekRef.current = null;
      audio.pause();
      audio.removeAttribute('src');
    } else {
      // Same stream: reconcile server-initiated seeks (e.g. Open API /seek)
      if (
        player.streamUrl &&
        player.streamUrl === lastStreamUrlRef.current &&
        !isScrubbingRef.current &&
        pendingSeekRef.current === null &&
        Date.now() > localSeekGraceUntilRef.current &&
        Math.abs(player.progress - (audio.currentTime || 0)) > 2.5
      ) {
        if (audio.readyState === 0) {
          pendingSeekRef.current = player.progress;
        } else {
          audio.currentTime = player.progress;
        }
        setLocalProgress(player.progress);
      }

      if (player.status === 'playing' && audio.paused && audio.src) {
        playAudioSafely(player.streamUrl ?? lastStreamUrlRef.current);
      } else if (player.status !== 'playing' && !audio.paused) {
        audio.pause();
      }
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
  }, [
    player.streamUrl,
    player.status,
    player.volume,
    player.track,
    player.duration,
    player.progress,
    pushToast,
  ]);

  const savedIds = useMemo(() => new Set(saved.map((item) => item.id)), [saved]);

  const playTrack = useCallback(
    async (track: Track, nextQueue?: Track[]) => {
      lastFailureIdRef.current = '';
      audioReactiveEngine.resumeIfSuspended();
      try {
        const snap = await api.playTrack(track, nextQueue);
        playerStatusRef.current = snap.status;
        setPlayer(snap);
        setQueueIndex(snap.queueIndex);
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast],
  );

  const shufflePlayTracks = useCallback(
    async (tracks: Track[]) => {
      if (tracks.length === 0) return;
      try {
        await api.playerCommand('mode', { playMode: 'shuffle' });
      } catch {
        // best-effort mode switch before playTrack
      }
      const startIdx = Math.floor(Math.random() * tracks.length);
      await playTrack(tracks[startIdx], tracks);
    },
    [playTrack],
  );

  const jumpQueueTrack = useCallback(
    async (track: Track) => {
      await playTrack(track);
    },
    [playTrack],
  );

  const jumpToQueueIndex = useCallback(
    async (index: number) => {
      lastFailureIdRef.current = '';
      audioReactiveEngine.resumeIfSuspended();
      try {
        const snap = await api.jumpQueue(index);
        playerStatusRef.current = snap.status;
        setPlayer(snap);
        setQueueIndex(snap.queueIndex);
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast],
  );

  const enqueueNext = useCallback(
    async (trackOrTracks: Track | Track[]) => {
      const list = Array.isArray(trackOrTracks) ? trackOrTracks : [trackOrTracks];
      if (list.length === 0) return;
      try {
        const snap = await api.enqueueNext(list);
        applyQueueSnapshot(snap);
        const label = list.length === 1 ? list[0].name : `${list.length}`;
        pushToast(t('track.addedPlayNextToast', { name: label }));
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [applyQueueSnapshot, pushToast, t],
  );

  const appendToQueue = useCallback(
    async (trackOrTracks: Track | Track[]) => {
      const list = Array.isArray(trackOrTracks) ? trackOrTracks : [trackOrTracks];
      if (list.length === 0) return;
      try {
        const snap = await api.appendQueue(list);
        applyQueueSnapshot(snap);
        const label = list.length === 1 ? list[0].name : `${list.length}`;
        pushToast(t('track.addedToQueueToast', { name: label }));
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [applyQueueSnapshot, pushToast, t],
  );

  const reorderQueue = useCallback(
    async (fromIndex: number, toIndex: number) => {
      try {
        const snap = await api.reorderQueue(fromIndex, toIndex);
        applyQueueSnapshot(snap);
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [applyQueueSnapshot, pushToast],
  );

  const removeQueueItem = useCallback(
    async (index: number) => {
      try {
        const snap = await api.removeQueueItem(index);
        applyQueueSnapshot(snap);
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [applyQueueSnapshot, pushToast],
  );

  const clearQueue = useCallback(async () => {
    try {
      const snap = await api.clearQueue();
      applyQueueSnapshot(snap);
      pushToast(t('queue.clearedToast'));
    } catch (err) {
      pushToast(String(err), 'error');
    }
  }, [applyQueueSnapshot, pushToast, t]);

  const saveQueueAsPlaylist = useCallback(
    async (name: string, tracksToSave: Track[]): Promise<boolean> => {
      try {
        const res = await api.createPlaylist(name, '', tracksToSave);
        setPlaylists(res.playlists);
        pushToast(t('queue.savedAsPlaylistToast', { name: res.playlist.summary.name }));
        return true;
      } catch (err) {
        pushToast(String(err), 'error');
        return false;
      }
    },
    [pushToast, t],
  );

  const createPlaylist = useCallback(
    async (name: string, initialTracks: Track[] = []): Promise<UserPlaylistDetail | null> => {
      try {
        const res = await api.createPlaylist(name, '', initialTracks);
        setPlaylists(res.playlists);
        pushToast(
          initialTracks.length > 0
            ? t('playlists.addedTracksToast', { name: res.playlist.summary.name })
            : t('playlists.createdToast', { name: res.playlist.summary.name }),
        );
        return res.playlist;
      } catch (err) {
        pushToast(String(err), 'error');
        return null;
      }
    },
    [pushToast, t],
  );

  const renamePlaylist = useCallback(
    async (id: string, name: string): Promise<UserPlaylistDetail | null> => {
      try {
        const res = await api.updatePlaylist(id, { name });
        setPlaylists(res.playlists);
        pushToast(t('playlists.renamedToast', { name: res.playlist.summary.name }));
        return res.playlist;
      } catch (err) {
        pushToast(String(err), 'error');
        return null;
      }
    },
    [pushToast, t],
  );

  const deletePlaylist = useCallback(
    async (id: string): Promise<boolean> => {
      try {
        const res = await api.deletePlaylist(id);
        setPlaylists(res.playlists);
        pushToast(t('playlists.deletedToast'));
        return true;
      } catch (err) {
        pushToast(String(err), 'error');
        return false;
      }
    },
    [pushToast, t],
  );

  const addTracksToPlaylist = useCallback(
    async (id: string, tracksToAdd: Track[]): Promise<UserPlaylistDetail | null> => {
      try {
        const res = await api.addPlaylistTracks(id, tracksToAdd);
        setPlaylists(res.playlists);
        pushToast(t('playlists.addedTracksToast', { name: res.playlist.summary.name }));
        return res.playlist;
      } catch (err) {
        pushToast(String(err), 'error');
        return null;
      }
    },
    [pushToast, t],
  );

  const reorderPlaylistTrack = useCallback(
    async (
      id: string,
      fromIndex: number,
      toIndex: number,
    ): Promise<UserPlaylistDetail | null> => {
      try {
        const res = await api.reorderPlaylistTracks(id, fromIndex, toIndex);
        setPlaylists(res.playlists);
        return res.playlist;
      } catch (err) {
        pushToast(String(err), 'error');
        return null;
      }
    },
    [pushToast],
  );

  const removePlaylistTrack = useCallback(
    async (id: string, index: number): Promise<UserPlaylistDetail | null> => {
      try {
        const res = await api.removePlaylistTrack(id, index);
        setPlaylists(res.playlists);
        return res.playlist;
      } catch (err) {
        pushToast(String(err), 'error');
        return null;
      }
    },
    [pushToast],
  );

  const exportPlaylist = useCallback(
    async (id: string, format: 'm3u8' | 'json'): Promise<void> => {
      try {
        const res = await api.exportPlaylist(id, format);
        const blob = new Blob([res.content], { type: res.mimeType });
        const url = URL.createObjectURL(blob);
        const link = document.createElement('a');
        link.href = url;
        link.download = res.filename;
        document.body.appendChild(link);
        link.click();
        link.remove();
        window.setTimeout(() => URL.revokeObjectURL(url), 1000);
        pushToast(t('playlists.exportedToast', { filename: res.filename }));
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast, t],
  );

  const importPlaylist = useCallback(
    async (filename: string, content: string): Promise<UserPlaylistDetail | null> => {
      try {
        const res = await api.importPlaylist(filename, content);
        setPlaylists(res.playlists);
        pushToast(
          t('playlists.importedToast', {
            name: res.playlist.summary.name,
            n: res.playlist.tracks.length,
          }),
        );
        return res.playlist;
      } catch (err) {
        pushToast(String(err), 'error');
        return null;
      }
    },
    [pushToast, t],
  );

  const clearHistory = useCallback(async () => {
    try {
      const res = await api.clearHistory();
      setHistory(res.entries);
    } catch (err) {
      pushToast(String(err), 'error');
    }
  }, [pushToast]);

  const removeSearchQuery = useCallback(async (query: string) => {
    try {
      const res = await api.removeSearchHistory(query);
      setSearchHistory(res.queries);
    } catch {
      // ignore
    }
  }, []);

  const clearSearchHistory = useCallback(async () => {
    try {
      const res = await api.clearSearchHistory();
      setSearchHistory(res.queries);
    } catch {
      // ignore
    }
  }, []);

  const cyclePlaybackRate = useCallback(() => {
    const idx = PLAYBACK_RATES.indexOf(playbackRate as (typeof PLAYBACK_RATES)[number]);
    const next = PLAYBACK_RATES[(idx + 1) % PLAYBACK_RATES.length];
    playbackRateRef.current = next;
    setPlaybackRateState(next);
    if (audioRef.current) {
      try {
        audioRef.current.playbackRate = next;
        if ('preservesPitch' in audioRef.current) {
          audioRef.current.preservesPitch = true;
        }
      } catch {
        // ignore
      }
    }
  }, [playbackRate]);

  const setSleepTimer = useCallback(
    (mode: SleepTimerMode) => {
      sleepTimerModeRef.current = mode;
      setSleepTimerMode(mode);
      if (mode === 'off') {
        sleepTimerEndsAtRef.current = null;
        setSleepTimerRemainingSecs(null);
        if (audioRef.current) {
          audioRef.current.volume = playerVolumeRef.current;
        }
        pushToast(t('sleepTimer.cancelledToast'));
      } else if (mode === 'eot') {
        sleepTimerEndsAtRef.current = null;
        setSleepTimerRemainingSecs(null);
        pushToast(t('sleepTimer.startedToast', { label: t('sleepTimer.endOfTrackShort') }));
      } else {
        const secs = mode * 60;
        sleepTimerEndsAtRef.current = Date.now() + secs * 1000;
        setSleepTimerRemainingSecs(secs);
        const key: TranslationKey =
          mode === 15
            ? 'sleepTimer.min15'
            : mode === 30
              ? 'sleepTimer.min30'
              : mode === 45
                ? 'sleepTimer.min45'
                : 'sleepTimer.min60';
        pushToast(t('sleepTimer.startedToast', { label: t(key) }));
      }
    },
    [pushToast, t],
  );

  const setPlayMode = useCallback(
    async (mode: PlayMode) => {
      try {
        const snap = await api.playerCommand('mode', { playMode: mode });
        playerStatusRef.current = snap.status;
        setPlayer(snap);
      } catch (err) {
        pushToast(String(err), 'error');
      }
    },
    [pushToast],
  );

  const togglePlayPause = useCallback(async () => {
    if (!player.track && queue.length === 0) return;
    audioReactiveEngine.resumeIfSuspended();
    try {
      if (player.status === 'failed') {
        const snap = await api.playerCommand('retry');
        playerStatusRef.current = snap.status;
        setPlayer(snap);
        return;
      }
      const snap = await api.playerCommand(player.status === 'playing' ? 'pause' : 'play');
      playerStatusRef.current = snap.status;
      setPlayer(snap);
    } catch (err) {
      pushToast(String(err), 'error');
    }
  }, [player.status, player.track, queue.length, pushToast]);

  const setScrubbing = useCallback((dragging: boolean) => {
    isScrubbingRef.current = dragging;
  }, []);

  const seekTo = useCallback(async (secs: number) => {
    localSeekGraceUntilRef.current = Date.now() + 800;
    const audio = audioRef.current;
    if (audio && audio.src) {
      if (audio.readyState === 0) {
        pendingSeekRef.current = secs;
      } else {
        pendingSeekRef.current = null;
        audio.currentTime = secs;
      }
    }
    setLocalProgress(secs);
    await api.playerCommand('seek', { offset: secs }).catch(() => {});
  }, []);

  const setVolume = useCallback(async (vol: number) => {
    const clamped = Math.max(0, Math.min(1, vol));
    playerVolumeRef.current = clamped;
    if (clamped > 0.01) {
      preMuteVolumeRef.current = clamped;
    }
    if (audioRef.current) audioRef.current.volume = clamped;
    setPlayer((p) => ({ ...p, volume: clamped }));

    const now = Date.now();
    const elapsed = now - lastVolumeSentRef.current;
    if (elapsed >= 150) {
      if (volumeTimerRef.current !== null) {
        window.clearTimeout(volumeTimerRef.current);
        volumeTimerRef.current = null;
      }
      lastVolumeSentRef.current = now;
      pendingVolumeRef.current = null;
      await api.playerCommand('volume', { volume: clamped }).catch(() => {});
    } else {
      pendingVolumeRef.current = clamped;
      if (volumeTimerRef.current === null) {
        volumeTimerRef.current = window.setTimeout(() => {
          volumeTimerRef.current = null;
          const nextVol = pendingVolumeRef.current;
          pendingVolumeRef.current = null;
          if (nextVol !== null) {
            lastVolumeSentRef.current = Date.now();
            void api.playerCommand('volume', { volume: nextVol }).catch(() => {});
          }
        }, 150 - elapsed);
      }
    }
  }, []);

  const toggleMute = useCallback(async () => {
    if (player.volume > 0.01) {
      preMuteVolumeRef.current = player.volume;
      await setVolume(0);
    } else {
      const restored = preMuteVolumeRef.current > 0.01 ? preMuteVolumeRef.current : 0.85;
      await setVolume(restored);
    }
  }, [player.volume, setVolume]);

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

  // Global keyboard shortcuts (Esc fallback closes stacked overlays; Space/Arrows/U/L/M/S/R/F/?)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented) {
        if (shortcutsOpen) {
          setShortcutsOpen(false);
          return;
        }
        if (queueOpen) {
          setQueueOpen(false);
          return;
        }
        if (detailOpen) {
          setDetailOpen(false);
          return;
        }
      }
      if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return;

      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      const role = target?.getAttribute?.('role');
      if (
        tag === 'INPUT' ||
        tag === 'TEXTAREA' ||
        tag === 'SELECT' ||
        tag === 'BUTTON' ||
        tag === 'A' ||
        tag === 'SUMMARY' ||
        role === 'button' ||
        role === 'slider' ||
        role === 'tab' ||
        role === 'switch' ||
        role === 'checkbox' ||
        role === 'menuitemradio' ||
        target?.isContentEditable ||
        Boolean(target?.closest?.('[role="button"], [role="slider"]'))
      ) {
        return;
      }

      if (e.code === 'Space' && (player.track || queue.length > 0)) {
        e.preventDefault();
        void togglePlayPause();
        return;
      }

      if (e.key === 'ArrowLeft') {
        if (e.shiftKey) {
          e.preventDefault();
          audioReactiveEngine.resumeIfSuspended();
          void api.playerCommand('prev').catch(() => {});
        } else if (player.track) {
          e.preventDefault();
          void seekTo(Math.max(0, localProgress - 5));
        }
        return;
      }

      if (e.key === 'ArrowRight') {
        if (e.shiftKey) {
          e.preventDefault();
          audioReactiveEngine.resumeIfSuspended();
          void api.playerCommand('next').catch(() => {});
        } else if (player.track) {
          e.preventDefault();
          const dur = localDuration || player.duration || 0;
          const nextPos = dur > 0 ? Math.min(dur, localProgress + 5) : localProgress + 5;
          void seekTo(nextPos);
        }
        return;
      }

      if (e.key === '?') {
        e.preventDefault();
        setShortcutsOpen((v) => !v);
        return;
      }

      if (e.shiftKey) return;
      const lower = e.key.toLowerCase();
      if (lower === 'm') {
        e.preventDefault();
        void toggleMute();
      } else if (lower === 'u') {
        e.preventDefault();
        setQueueOpen((v) => !v);
      } else if (lower === 'l' && player.track) {
        e.preventDefault();
        setDetailOpen((v) => !v);
      } else if (lower === 's') {
        e.preventDefault();
        void setPlayMode(player.playMode === 'shuffle' ? 'listloop' : 'shuffle');
      } else if (lower === 'r') {
        e.preventDefault();
        void setPlayMode(player.playMode === 'singleloop' ? 'listloop' : 'singleloop');
      } else if (lower === 'f' && player.track) {
        e.preventDefault();
        void toggleSaveTrack(player.track);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    detailOpen,
    queueOpen,
    shortcutsOpen,
    player.track,
    player.playMode,
    player.duration,
    queue.length,
    localProgress,
    localDuration,
    togglePlayPause,
    seekTo,
    toggleMute,
    setPlayMode,
    toggleSaveTrack,
  ]);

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
      const prevDir = settingsDownloadDirRef.current;
      try {
        const updated = await api.updateSettings(patch);
        const merged: AppSettings = { ...DEFAULT_SETTINGS, ...updated };
        const dirChanged =
          patch.downloadDir !== undefined && merged.downloadDir !== prevDir;
        settingsDownloadDirRef.current = merged.downloadDir;
        setSettings(merged);
        applyThemeToDom(merged.appearance);
        if (dirChanged) {
          void refreshLocalTracks(false);
        }
        if (notify) {
          pushToast(translate(merged.language, 'settings.savedToast'));
        }
        return true;
      } catch (err) {
        pushToast(String(err), 'error');
        return false;
      }
    },
    [pushToast, refreshLocalTracks],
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

  const effectiveBuffering = buffering && player.status === 'playing';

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
    playlists,
    refreshPlaylists,
    createPlaylist,
    renamePlaylist,
    deletePlaylist,
    addTracksToPlaylist,
    reorderPlaylistTrack,
    removePlaylistTrack,
    exportPlaylist,
    importPlaylist,
    history,
    refreshHistory,
    clearHistory,
    searchHistory,
    refreshSearchHistory,
    removeSearchQuery,
    clearSearchHistory,
    downloads,
    enqueueDownloads,
    localTracks,
    localScanning,
    refreshLocalTracks,
    player,
    buffering: effectiveBuffering,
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
    saveQueueAsPlaylist,
    localProgress,
    localDuration: localDuration || player.duration || 0,
    playTrack,
    shufflePlayTracks,
    jumpQueueTrack,
    setPlayMode,
    togglePlayPause,
    setScrubbing,
    seekTo,
    setVolume,
    toggleMute,
    playbackRate,
    cyclePlaybackRate,
    sleepTimerMode,
    sleepTimerRemainingSecs,
    setSleepTimer,
    shortcutsOpen,
    setShortcutsOpen,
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
