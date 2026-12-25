import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
} from 'react';
import {
  ChevronDown,
  Download,
  FileDown,
  FolderPlus,
  Heart,
  ListMusic,
  Minus,
  Music,
  Plus,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  Timer,
  Volume1,
  Volume2,
} from 'lucide-react';
import {
  api,
  canDownloadTrack,
  formatTime,
  qualityLabel,
  type AppMode,
  type PlayMode,
  type PlayerSnapshot,
  type Quality,
  type StreamingAccountStatus,
  type StreamingPlatform,
  type Track,
} from '../api/client';
import type { Language, TranslationKey } from '../i18n';
import type { SleepTimerMode } from '../store/useAppStore';
import { FlowingLightCanvas } from '../components/FlowingLightCanvas';
import { PlaybackErrorBanner } from '../components/PlaybackErrorBanner';
import { PlayPauseMorphButton } from '../components/PlayPauseMorphButton';
import { QualityPopover } from '../components/QualityPopover';
import { ScrubBar } from '../components/ScrubBar';
import { useSharedArtwork } from '../motion/sharedArtworkStore';
import { SpringDriver, playerSettleSpring } from '../motion/spring';
import { mergeLyrics } from '../utils/lyrics';

const SLEEP_OPTIONS: Array<{ mode: SleepTimerMode; labelKey: TranslationKey }> = [
  { mode: 15, labelKey: 'sleepTimer.min15' },
  { mode: 30, labelKey: 'sleepTimer.min30' },
  { mode: 45, labelKey: 'sleepTimer.min45' },
  { mode: 60, labelKey: 'sleepTimer.min60' },
  { mode: 'eot', labelKey: 'sleepTimer.endOfTrack' },
  { mode: 'off', labelKey: 'sleepTimer.off' },
];

export interface PlayDetailViewProps {
  mode: AppMode;
  player: PlayerSnapshot;
  buffering?: boolean;
  queue?: Track[];
  queueCount?: number;
  queueOpen?: boolean;
  streamingAccounts?: StreamingAccountStatus[];
  progress: number;
  duration: number;
  isSaved: boolean;
  language: Language;
  playQuality: Quality;
  downloadQuality: Quality;
  flowingLightEnabled: boolean;
  reduceMotion: boolean;
  transitionMs: number;
  playbackRate?: number;
  sleepTimerMode?: SleepTimerMode;
  sleepTimerRemainingSecs?: number | null;
  onTransitionProgress?: (p: number) => void;
  onClose: () => void;
  onTogglePlay: () => void;
  onPrev: () => void;
  onNext: () => void;
  onSeek: (secs: number) => void;
  onScrubbingChange?: (dragging: boolean) => void;
  onVolume: (vol: number) => void;
  onChangePlayMode: (mode: PlayMode) => void;
  onToggleQueue?: () => void;
  onAddToPlaylist?: (track: Track) => void;
  onCyclePlaybackRate?: () => void;
  onChangeSleepTimer?: (mode: SleepTimerMode) => void;
  onChangePlayQuality: (q: Quality) => void;
  onChangeDownloadQuality: (q: Quality) => void;
  onToggleSave: (track: Track) => void;
  onDownload: (track: Track) => void;
  onRetry: () => void;
  onResync: () => void;
  onOpenLogin: (platform: StreamingPlatform) => void;
  onNotifyInfo?: (text: string) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function PlayDetailView({
  mode,
  player,
  buffering = false,
  queue,
  queueCount,
  queueOpen = false,
  streamingAccounts,
  progress,
  duration,
  isSaved,
  language,
  playQuality,
  downloadQuality,
  flowingLightEnabled,
  reduceMotion,
  transitionMs,
  playbackRate = 1,
  sleepTimerMode = 'off',
  sleepTimerRemainingSecs = null,
  onTransitionProgress,
  onClose,
  onTogglePlay,
  onPrev,
  onNext,
  onSeek,
  onScrubbingChange,
  onVolume,
  onChangePlayMode,
  onToggleQueue,
  onAddToPlaylist,
  onCyclePlaybackRate,
  onChangeSleepTimer,
  onChangePlayQuality,
  onChangeDownloadQuality,
  onToggleSave,
  onDownload,
  onRetry,
  onResync,
  onOpenLogin,
  onNotifyInfo,
  t,
}: PlayDetailViewProps) {
  const track = player.track;
  const activeLineRef = useRef<HTMLButtonElement | null>(null);
  const overlayRef = useRef<HTMLDivElement | null>(null);
  const sleepWrapRef = useRef<HTMLDivElement | null>(null);
  const dragStartYRef = useRef<number | null>(null);
  const dragStartProgressRef = useRef(1);
  const activePointerIdRef = useRef<number | null>(null);
  const progressRef = useRef(0);
  const closingRef = useRef(false);
  const prevActiveIndexRef = useRef(-1);
  const manualScrollUntilRef = useRef(0);
  const [scrollDir, setScrollDir] = useState<1 | -1>(1);
  const [previewProgress, setPreviewProgress] = useState<number | null>(null);
  const [showTrans, setShowTrans] = useState(true);
  const [showRoma, setShowRoma] = useState(true);
  const [offsetState, setOffsetState] = useState<{ trackId: string; offsetMs: number } | null>(
    null,
  );
  const [sleepMenuOpen, setSleepMenuOpen] = useState(false);
  const { registerAnchor, hiddenKeys, flyArtwork } = useSharedArtwork();
  const lyricOffsetMs = track && offsetState?.trackId === track.id ? offsetState.offsetMs : 0;

  const applyMasterProgress = useCallback(
    (p: number) => {
      const clamped = Math.max(0, Math.min(1, p));
      progressRef.current = clamped;
      onTransitionProgress?.(clamped);
      const el = overlayRef.current;
      if (el) {
        const dy = (1 - clamped) * 56;
        const scale = 0.96 + clamped * 0.04;
        const radius = (1 - clamped) * 28;
        el.style.opacity = clamped.toFixed(4);
        el.style.transform = `translate3d(0, ${dy.toFixed(2)}px, 0) scale(${scale.toFixed(4)})`;
        el.style.borderRadius = `${radius.toFixed(1)}px`;
      }
    },
    [onTransitionProgress],
  );

  const driverRef = useRef<SpringDriver | null>(null);

  // Set initial frame synchronously before paint to prevent a 1-frame full-opacity flash
  useLayoutEffect(() => {
    applyMasterProgress(reduceMotion ? 1 : 0);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Mount entrance spring + shared artwork morph from PlayBar + modal focus
  useEffect(() => {
    overlayRef.current?.focus({ preventScroll: true });
    const driver = new SpringDriver(reduceMotion ? 1 : 0, applyMasterProgress);
    driverRef.current = driver;
    if (track?.picUrl) {
      flyArtwork({
        fromKey: 'mini-player-artwork',
        toKey: 'detail-hero-artwork',
        imageUrl: track.picUrl,
        fromRadius: 8,
        toRadius: 16,
        durationMs: transitionMs,
        reduceMotion,
      });
    }
    driver.animateTo(1, playerSettleSpring(transitionMs), { reduceMotion });

    return () => {
      driver.stop();
      onTransitionProgress?.(0);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Load persisted per-track lyric timing offset whenever active track changes
  useEffect(() => {
    const id = track?.id;
    if (!id) return;
    let cancelled = false;
    api
      .getLyricOffset(id)
      .then((res) => {
        if (!cancelled) setOffsetState({ trackId: id, offsetMs: res.offsetMs || 0 });
      })
      .catch(() => {
        // ignore
      });
    return () => {
      cancelled = true;
    };
  }, [track?.id]);

  // Close Sleep Timer popover on outside click or capture-phase Escape
  useEffect(() => {
    if (!sleepMenuOpen) return;
    const onPointerDown = (e: MouseEvent) => {
      if (sleepWrapRef.current && !sleepWrapRef.current.contains(e.target as Node)) {
        setSleepMenuOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        setSleepMenuOpen(false);
      }
    };
    window.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, [sleepMenuOpen]);

  const trackPicUrl = track?.picUrl ?? '';

  const triggerClose = useCallback(() => {
    if (closingRef.current) return;
    closingRef.current = true;
    if (trackPicUrl) {
      flyArtwork({
        fromKey: 'detail-hero-artwork',
        toKey: 'mini-player-artwork',
        imageUrl: trackPicUrl,
        fromRadius: 16,
        toRadius: 8,
        durationMs: Math.round(transitionMs * 0.85),
        reduceMotion,
      });
    }
    const driver = driverRef.current;
    if (!driver || reduceMotion) {
      applyMasterProgress(0);
      onClose();
      return;
    }
    driver.setValue(progressRef.current);
    driver.animateTo(0, playerSettleSpring(Math.round(transitionMs * 0.85)), {
      onComplete: () => {
        onClose();
      },
    });
  }, [applyMasterProgress, flyArtwork, onClose, reduceMotion, trackPicUrl, transitionMs]);

  // Smooth spring close on Escape (bubble on document runs after modal/drawer/popover capture handlers
  // and before useAppStore's window fallback)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented) {
        e.preventDefault();
        triggerClose();
      }
    };
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [triggerClose]);

  // Interactive drag-down-to-dismiss on the top pill handle (SeekableTransitionState equivalent)
  const handleDragStart = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (closingRef.current || e.button !== 0 || activePointerIdRef.current !== null) return;
    activePointerIdRef.current = e.pointerId;
    dragStartYRef.current = e.clientY;
    dragStartProgressRef.current = progressRef.current;
    driverRef.current?.setValue(progressRef.current);
    e.currentTarget.setPointerCapture(e.pointerId);
  };

  const handleDragMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (dragStartYRef.current === null || activePointerIdRef.current !== e.pointerId) return;
    const dy = Math.max(0, e.clientY - dragStartYRef.current);
    const nextProgress = Math.max(0, Math.min(1, dragStartProgressRef.current - dy / 340));
    driverRef.current?.setValue(nextProgress);
    applyMasterProgress(nextProgress);
  };

  const handleDragEnd = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (dragStartYRef.current === null || activePointerIdRef.current !== e.pointerId) return;
    if (e.currentTarget.hasPointerCapture?.(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    activePointerIdRef.current = null;
    dragStartYRef.current = null;
    if (progressRef.current < 0.72) {
      triggerClose();
    } else {
      driverRef.current?.setValue(progressRef.current);
      driverRef.current?.animateTo(1, playerSettleSpring(Math.round(transitionMs * 0.75)), {
        reduceMotion,
      });
    }
  };

  const lines = useMemo(
    () =>
      mergeLyrics(
        player.lyric.lyric || player.lyric.lxlyric,
        player.lyric.tlyric,
        player.lyric.rlyric,
      ),
    [player.lyric.lyric, player.lyric.lxlyric, player.lyric.tlyric, player.lyric.rlyric],
  );

  const hasTransLines = useMemo(() => lines.some((l) => Boolean(l.trans)), [lines]);
  const hasRomaLines = useMemo(() => lines.some((l) => Boolean(l.roma)), [lines]);

  const plainFallbackLines = useMemo(() => {
    if (lines.length > 0 || !player.lyric.lyric.trim()) return [];
    return player.lyric.lyric
      .split(/\r?\n/)
      .map((s) => s.replace(/^\[[^\]]+\]/g, '').trim())
      .filter(Boolean);
  }, [lines.length, player.lyric.lyric]);

  const shownProgress = previewProgress ?? progress;
  const effectiveLyricProgress = Math.max(0, shownProgress + lyricOffsetMs / 1000);

  const activeIndex = useMemo(() => {
    if (lines.length === 0) return -1;
    let idx = 0;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].time <= effectiveLyricProgress + 0.15) {
        idx = i;
      } else {
        break;
      }
    }
    return idx;
  }, [lines, effectiveLyricProgress]);

  useEffect(() => {
    prevActiveIndexRef.current = -1;
    manualScrollUntilRef.current = 0;
  }, [track?.id]);

  useEffect(() => {
    if (
      activeIndex >= 0 &&
      prevActiveIndexRef.current >= 0 &&
      activeIndex !== prevActiveIndexRef.current
    ) {
      setScrollDir(activeIndex > prevActiveIndexRef.current ? 1 : -1);
    }
    prevActiveIndexRef.current = activeIndex;
    if (activeIndex < 0) return;
    if (Date.now() < manualScrollUntilRef.current) return;
    activeLineRef.current?.scrollIntoView({
      behavior: reduceMotion ? 'auto' : 'smooth',
      block: 'center',
    });
  }, [activeIndex, track?.id, reduceMotion]);

  const pauseAutoScroll = useCallback(() => {
    manualScrollUntilRef.current = Date.now() + 4000;
  }, []);

  const updateLyricOffset = useCallback(
    (nextMs: number) => {
      if (!track) return;
      const clamped = Math.max(-30_000, Math.min(30_000, nextMs));
      setOffsetState({ trackId: track.id, offsetMs: clamped });
      void api.setLyricOffset(track.id, clamped).catch(() => {});
    },
    [track],
  );

  const handleExportLrc = useCallback(() => {
    if (!track) return;
    const rawMain = (player.lyric.lyric || player.lyric.lxlyric).trim();
    if (!rawMain) return;
    const parts: string[] = [];
    if (lyricOffsetMs !== 0) {
      parts.push(`[offset:${lyricOffsetMs}]`);
    }
    parts.push(rawMain);
    if (player.lyric.tlyric.trim()) {
      parts.push(player.lyric.tlyric.trim());
    }
    const content = `${parts.join('\n\n')}\n`;
    const safeBase = `${track.singer || 'Unknown'} - ${track.name || 'Track'}`
      .replace(/[/\\?%*:|"<>]/g, '_')
      .trim();
    const filename = `${safeBase}.lrc`;
    const blob = new Blob([content], { type: 'text/plain;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = filename;
    document.body.appendChild(link);
    link.click();
    link.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    onNotifyInfo?.(t('lyrics.exportedToast', { filename }));
  }, [track, player.lyric, lyricOffsetMs, onNotifyInfo, t]);

  if (!track) return null;

  const displayQuality = player.resolvedQuality ?? playQuality;
  const remaining = Math.max(0, duration - shownProgress);
  const losslessBadge =
    displayQuality === 'flac24bit'
      ? 'HI-RES LOSSLESS'
      : displayQuality === 'flac'
        ? 'LOSSLESS · FLAC'
        : `${qualityLabel(displayQuality)} · ${t(`search.platform.${track.source}` as TranslationKey)}`;
  const heroHidden = hiddenKeys.has('detail-hero-artwork');
  const safeBgUrl = track.picUrl ? `url("${track.picUrl.replace(/"/g, '\\"')}")` : undefined;
  const isShuffle = player.playMode === 'shuffle';
  const isSingleLoop = player.playMode === 'singleloop';
  const effectiveQueueCount = queueCount ?? queue?.length ?? player.queueLen ?? 0;
  const repeatTitle = isSingleLoop
    ? t('player.mode.singleloop')
    : t('player.mode.listloop');
  const hasRawLyrics = Boolean((player.lyric.lyric || player.lyric.lxlyric).trim());
  const offsetSecsLabel =
    lyricOffsetMs === 0
      ? '0.0s'
      : `${lyricOffsetMs > 0 ? '+' : ''}${(lyricOffsetMs / 1000).toFixed(1)}s`;
  const sleepActive = sleepTimerMode !== 'off';
  const sleepPillText =
    sleepTimerMode === 'eot'
      ? t('sleepTimer.endOfTrackShort')
      : sleepActive
        ? formatTime(
            sleepTimerRemainingSecs ??
              (typeof sleepTimerMode === 'number' ? sleepTimerMode * 60 : 0),
          )
        : t('sleepTimer.title');

  return (
    <div
      ref={overlayRef}
      className="play-detail-overlay"
      role="dialog"
      aria-modal="true"
      aria-label={track.name}
      tabIndex={-1}
      data-testid="play-detail-overlay"
    >
      {/* Audio-reactive WebGL2 Flowing Light shader background (with blurred artwork fallback) */}
      {flowingLightEnabled ? (
        <FlowingLightCanvas
          artworkUrl={track.picUrl}
          seed={`${track.name}-${track.singer}`}
          isPlaying={player.status === 'playing'}
          enabled={flowingLightEnabled}
          reduceMotion={reduceMotion}
        />
      ) : (
        safeBgUrl && (
          <>
            <div
              className="play-detail-bg play-detail-bg-a"
              style={{ backgroundImage: safeBgUrl }}
              aria-hidden="true"
            />
            <div
              className="play-detail-bg play-detail-bg-b"
              style={{ backgroundImage: safeBgUrl }}
              aria-hidden="true"
            />
          </>
        )
      )}
      <div className="play-detail-veil" aria-hidden="true" />

      {/* Interactive drag-down handle bar */}
      <div
        className="play-detail-drag-zone"
        onPointerDown={handleDragStart}
        onPointerMove={handleDragMove}
        onPointerUp={handleDragEnd}
        onPointerCancel={handleDragEnd}
        title={t('player.closeDetail')}
      >
        <span className="play-detail-grabber" aria-hidden="true" />
      </div>

      <button
        type="button"
        className="play-detail-close"
        onClick={triggerClose}
        title={t('player.closeDetail')}
        aria-label={t('player.closeDetail')}
        data-testid="play-detail-close"
      >
        <ChevronDown size={20} strokeWidth={2} />
      </button>

      {player.status === 'failed' && player.failure && (
        <div className="play-detail-error-slot">
          <PlaybackErrorBanner
            mode={mode}
            failure={player.failure}
            track={track}
            language={language}
            streamingAccounts={streamingAccounts}
            onRetry={onRetry}
            onResync={onResync}
            onDownload={onDownload}
            onOpenLogin={onOpenLogin}
            t={t}
          />
        </div>
      )}

      <div className="play-detail-content">
        <div className="detail-left-column">
          {/* Outer shadow box stays separate from shared artwork image to prevent transition halos */}
          <div className={`detail-artwork-shadow${player.status !== 'playing' ? ' paused' : ''}`}>
            <div
              ref={(el) => registerAnchor('detail-hero-artwork', el)}
              className="detail-artwork"
              style={{ opacity: heroHidden ? 0 : 1 }}
            >
              {track.picUrl ? (
                <img src={track.picUrl} alt={track.name} referrerPolicy="no-referrer" />
              ) : (
                <Music size={64} strokeWidth={1.25} style={{ opacity: 0.4 }} />
              )}
            </div>
          </div>

          <div className="detail-header-row">
            <div className="detail-meta">
              <h2 className="detail-title" title={track.name}>
                {track.name}
              </h2>
              <div className="detail-artist" title={track.singer}>
                {track.singer}
                {track.albumName ? ` — ${track.albumName}` : ''}
              </div>
            </div>

            <div className="detail-quick-actions">
              <button
                type="button"
                className={`detail-pill-icon${isSaved ? ' active' : ''}`}
                onClick={() => onToggleSave(track)}
                title={isSaved ? t('track.unsave') : t('track.save')}
                aria-label={isSaved ? t('track.unsave') : t('track.save')}
              >
                <Heart size={16} strokeWidth={1.9} fill={isSaved ? 'currentColor' : 'none'} />
              </button>
              {onAddToPlaylist && (
                <button
                  type="button"
                  className="detail-pill-icon"
                  onClick={() => onAddToPlaylist(track)}
                  title={t('track.addToPlaylist')}
                  aria-label={t('track.addToPlaylist')}
                  data-testid="detail-add-playlist-btn"
                >
                  <FolderPlus size={16} strokeWidth={1.85} />
                </button>
              )}
              {canDownloadTrack(track, mode) && (
                <button
                  type="button"
                  className="detail-pill-icon"
                  onClick={() => onDownload(track)}
                  title={t('track.download')}
                  aria-label={t('track.download')}
                >
                  <Download size={16} strokeWidth={1.9} />
                </button>
              )}
            </div>
          </div>

          <div className="detail-scrubber">
            <ScrubBar
              value={progress}
              max={duration}
              variant="detail"
              ariaLabel="Seek"
              onChange={onSeek}
              onPreview={setPreviewProgress}
              onDragChange={onScrubbingChange}
            />
            <div className="detail-time-row tabular">
              <span>{formatTime(shownProgress)}</span>
              <QualityPopover
                mode={mode}
                playQuality={playQuality}
                downloadQuality={downloadQuality}
                badgeText={losslessBadge}
                title={player.resolvedSourceName ?? t('player.qualityTitle')}
                variant="detail"
                onChangePlayQuality={onChangePlayQuality}
                onChangeDownloadQuality={onChangeDownloadQuality}
                t={t}
              />
              <span>-{formatTime(remaining)}</span>
            </div>
          </div>

          <div className="detail-transport">
            <button
              type="button"
              className={`detail-transport-btn detail-transport-sub${isShuffle ? ' active' : ''}`}
              onClick={() => onChangePlayMode(isShuffle ? 'listloop' : 'shuffle')}
              title={t('player.shuffle')}
              aria-label={t('player.shuffle')}
              aria-pressed={isShuffle}
              data-testid="detail-shuffle-btn"
            >
              <Shuffle size={18} strokeWidth={1.85} />
            </button>

            <button
              type="button"
              className="detail-transport-btn"
              onClick={onPrev}
              aria-label="Previous"
            >
              <SkipBack size={26} strokeWidth={1.6} fill="currentColor" />
            </button>

            <PlayPauseMorphButton
              isPlaying={player.status === 'playing'}
              isResolving={player.status === 'resolving' || buffering}
              reduceMotion={reduceMotion}
              size="detail"
              className="detail-transport-btn primary"
              onClick={onTogglePlay}
              testId="detail-play-btn"
            />

            <button
              type="button"
              className="detail-transport-btn"
              onClick={onNext}
              aria-label="Next"
            >
              <SkipForward size={26} strokeWidth={1.6} fill="currentColor" />
            </button>

            <button
              type="button"
              className={`detail-transport-btn detail-transport-sub${
                isSingleLoop ? ' active' : ''
              }`}
              onClick={() => onChangePlayMode(isSingleLoop ? 'listloop' : 'singleloop')}
              title={repeatTitle}
              aria-label={repeatTitle}
              aria-pressed={isSingleLoop}
              data-testid="detail-repeat-btn"
            >
              {isSingleLoop ? (
                <Repeat1 size={19} strokeWidth={1.85} />
              ) : (
                <Repeat size={19} strokeWidth={1.85} />
              )}
            </button>
          </div>

          <div className="detail-volume-row">
            <Volume1 size={15} strokeWidth={1.8} style={{ opacity: 0.58 }} />
            <ScrubBar
              value={player.volume}
              max={1}
              variant="detail-volume"
              ariaLabel="Volume"
              onChange={onVolume}
            />
            <Volume2 size={15} strokeWidth={1.8} style={{ opacity: 0.58 }} />
          </div>

          <div className="detail-utility-row">
            {onCyclePlaybackRate && (
              <button
                type="button"
                className={`detail-utility-pill tabular${playbackRate !== 1 ? ' active' : ''}`}
                onClick={onCyclePlaybackRate}
                title={t('player.speedLabel', { rate: playbackRate })}
                data-testid="detail-speed-btn"
              >
                <span>{playbackRate}x</span>
              </button>
            )}

            {onChangeSleepTimer && (
              <div ref={sleepWrapRef} className="sleep-popover-wrap">
                <button
                  type="button"
                  className={`detail-utility-pill tabular${sleepActive ? ' active' : ''}`}
                  onClick={() => setSleepMenuOpen((v) => !v)}
                  aria-expanded={sleepMenuOpen}
                  title={t('sleepTimer.title')}
                  data-testid="detail-sleep-btn"
                >
                  <Timer size={13} strokeWidth={1.85} />
                  <span>{sleepPillText}</span>
                </button>

                {sleepMenuOpen && (
                  <div
                    className="sleep-popover-menu"
                    role="menu"
                    aria-label={t('sleepTimer.title')}
                    data-testid="detail-sleep-menu"
                  >
                    {SLEEP_OPTIONS.map((opt) => {
                      if (opt.mode === 'off' && !sleepActive) return null;
                      const isSelected = sleepTimerMode === opt.mode;
                      return (
                        <button
                          key={String(opt.mode)}
                          type="button"
                          role="menuitemradio"
                          aria-checked={isSelected}
                          className={`sleep-popover-item${isSelected ? ' active' : ''}`}
                          onClick={() => {
                            onChangeSleepTimer(opt.mode);
                            setSleepMenuOpen(false);
                          }}
                          data-testid={`sleep-option-${opt.mode}`}
                        >
                          <span>{t(opt.labelKey)}</span>
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>
            )}

            {onToggleQueue && (
              <button
                type="button"
                className={`detail-utility-pill queue-trigger-btn${queueOpen ? ' active' : ''}`}
                onClick={onToggleQueue}
                title={t('player.queue')}
                aria-label={t('player.queue')}
                aria-expanded={queueOpen}
                data-testid="detail-queue-btn"
              >
                <ListMusic size={14} strokeWidth={1.85} />
                <span>{t('player.queue')}</span>
                {effectiveQueueCount > 0 && (
                  <span className="detail-utility-count tabular" data-testid="detail-queue-badge">
                    {effectiveQueueCount}
                  </span>
                )}
              </button>
            )}
          </div>
        </div>

        {/* Right Column: Lyric Stage Toolbar + Apple Music / MeloX Cascade Staggered Optical-Depth Lyrics */}
        <div className="detail-lyric-column">
          {(lines.length > 0 || hasRawLyrics) && (
            <div className="lyric-stage-toolbar" data-testid="lyric-stage-toolbar">
              {hasTransLines && (
                <button
                  type="button"
                  className={`lyric-tool-pill${showTrans ? ' active' : ''}`}
                  onClick={() => setShowTrans((v) => !v)}
                  title={t('lyrics.toggleTransTitle')}
                  aria-pressed={showTrans}
                  data-testid="lyric-toggle-trans"
                >
                  {t('lyrics.showTrans')}
                </button>
              )}

              {hasRomaLines && (
                <button
                  type="button"
                  className={`lyric-tool-pill${showRoma ? ' active' : ''}`}
                  onClick={() => setShowRoma((v) => !v)}
                  title={t('lyrics.toggleRomaTitle')}
                  aria-pressed={showRoma}
                  data-testid="lyric-toggle-roma"
                >
                  {t('lyrics.showRoma')}
                </button>
              )}

              {lines.length > 0 && (
                <div className="lyric-offset-group">
                  <button
                    type="button"
                    className="lyric-tool-icon"
                    onClick={() => updateLyricOffset(lyricOffsetMs - 500)}
                    title={t('lyrics.offsetMinus')}
                    aria-label={t('lyrics.offsetMinus')}
                    data-testid="lyric-offset-minus"
                  >
                    <Minus size={12} strokeWidth={2} />
                  </button>
                  <button
                    type="button"
                    className={`lyric-offset-value tabular${lyricOffsetMs !== 0 ? ' active' : ''}`}
                    onClick={() => updateLyricOffset(0)}
                    title={t('lyrics.offsetReset')}
                    data-testid="lyric-offset-reset"
                  >
                    {offsetSecsLabel}
                  </button>
                  <button
                    type="button"
                    className="lyric-tool-icon"
                    onClick={() => updateLyricOffset(lyricOffsetMs + 500)}
                    title={t('lyrics.offsetPlus')}
                    aria-label={t('lyrics.offsetPlus')}
                    data-testid="lyric-offset-plus"
                  >
                    <Plus size={12} strokeWidth={2} />
                  </button>
                </div>
              )}

              {hasRawLyrics && (
                <button
                  type="button"
                  className="lyric-tool-icon"
                  onClick={handleExportLrc}
                  title={t('lyrics.exportLrc')}
                  aria-label={t('lyrics.exportLrc')}
                  data-testid="lyric-export-btn"
                >
                  <FileDown size={13} strokeWidth={1.9} />
                </button>
              )}
            </div>
          )}

          <div
            className="lyric-scroll"
            data-testid="lyric-scroll"
            onWheel={pauseAutoScroll}
            onTouchMove={pauseAutoScroll}
            onPointerDown={pauseAutoScroll}
          >
            {lines.length > 0 ? (
              lines.map((line, idx) => {
                const signedDist = idx - activeIndex;
                const dist = Math.abs(signedDist);
                const isActive = dist === 0;
                // Continuous optical depth blur (MeloXIOSLyricsPanel distanceBlur)
                const blurPx = isActive ? 0 : Math.min(3.8, 0.55 + dist * 0.72);
                // Staggered cascade delay along scroll direction
                const cascadeIndex =
                  scrollDir > 0 ? Math.max(0, signedDist + 1) : Math.max(0, -signedDist + 1);
                const cascadeDelayMs = reduceMotion ? 0 : Math.min(180, cascadeIndex * 28);
                // Active line sweep glow progress
                const linePct = isActive
                  ? Math.max(
                      0,
                      Math.min(
                        100,
                        ((effectiveLyricProgress - line.time) /
                          Math.max(0.4, line.endTime - line.time)) *
                          100,
                      ),
                    )
                  : 0;
                const depthClass = isActive
                  ? 'active'
                  : dist === 1
                    ? 'near'
                    : dist === 2
                      ? 'mid'
                      : 'far';

                return (
                  <button
                    key={`${line.time}-${idx}`}
                    ref={isActive ? activeLineRef : undefined}
                    type="button"
                    className={`lyric-line ${depthClass}`}
                    style={
                      {
                        '--lyric-blur': `${blurPx.toFixed(2)}px`,
                        transitionDelay: `${cascadeDelayMs}ms`,
                      } as React.CSSProperties
                    }
                    onClick={() => {
                      manualScrollUntilRef.current = 0;
                      onSeek(Math.max(0, line.time - lyricOffsetMs / 1000));
                    }}
                  >
                    {showRoma && line.roma && (
                      <span className="lyric-roma" data-testid="lyric-roma-line">
                        {line.roma}
                      </span>
                    )}
                    <span
                      className={isActive ? 'lyric-active-sweep' : undefined}
                      style={
                        isActive
                          ? ({ '--sweep-pct': `${linePct.toFixed(1)}%` } as React.CSSProperties)
                          : undefined
                      }
                    >
                      {line.text}
                    </span>
                    {showTrans && line.trans && (
                      <span className="lyric-trans" data-testid="lyric-trans-line">
                        {line.trans}
                      </span>
                    )}
                  </button>
                );
              })
            ) : plainFallbackLines.length > 0 ? (
              plainFallbackLines.map((text, idx) => (
                <div
                  key={idx}
                  className={`lyric-line ${idx === 0 ? 'active' : 'near'}`}
                  style={{ transform: 'none' }}
                >
                  {text}
                </div>
              ))
            ) : (
              <div className="lyric-empty">{t('player.noLyrics')}</div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
