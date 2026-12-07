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
  Heart,
  Music,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  Volume1,
  Volume2,
} from 'lucide-react';
import {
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
import { FlowingLightCanvas } from '../components/FlowingLightCanvas';
import { PlaybackErrorBanner } from '../components/PlaybackErrorBanner';
import { PlayPauseMorphButton } from '../components/PlayPauseMorphButton';
import { QualityPopover } from '../components/QualityPopover';
import { QueuePopover } from '../components/QueuePopover';
import { ScrubBar } from '../components/ScrubBar';
import { useSharedArtwork } from '../motion/sharedArtworkStore';
import { SpringDriver, playerSettleSpring } from '../motion/spring';

function nextPlayMode(mode: PlayMode): PlayMode {
  if (mode === 'listloop') return 'singleloop';
  if (mode === 'singleloop') return 'shuffle';
  return 'listloop';
}

interface ParsedLyricLine {
  time: number;
  endTime: number;
  text: string;
  trans?: string;
}

const TIMESTAMP_RE = /\[(\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?\]/g;
const WORD_TAG_RE = /<\d+,\d+(?:,\d+)?>/g;

function parseLrcRaw(raw: string): Array<{ time: number; text: string }> {
  if (!raw) return [];
  const entries: Array<{ time: number; text: string }> = [];
  for (const rawLine of raw.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;
    TIMESTAMP_RE.lastIndex = 0;
    const times: number[] = [];
    let match: RegExpExecArray | null;
    while ((match = TIMESTAMP_RE.exec(line)) !== null) {
      const min = Number(match[1]);
      const sec = Number(match[2]);
      const fracStr = match[3] ?? '';
      let frac = 0;
      if (fracStr.length === 1) frac = Number(fracStr) / 10;
      else if (fracStr.length === 2) frac = Number(fracStr) / 100;
      else if (fracStr.length === 3) frac = Number(fracStr) / 1000;
      times.push(min * 60 + sec + frac);
    }
    if (times.length === 0) continue;
    const text = line.replace(TIMESTAMP_RE, '').replace(WORD_TAG_RE, '').trim();
    if (!text) continue;
    for (const time of times) {
      entries.push({ time, text });
    }
  }
  entries.sort((a, b) => a.time - b.time);
  return entries;
}

function mergeLyrics(lyric: string, tlyric: string): ParsedLyricLine[] {
  const main = parseLrcRaw(lyric);
  if (main.length === 0) return [];
  const trans = parseLrcRaw(tlyric);

  return main.map((line, i) => {
    const nextTime = main[i + 1]?.time ?? line.time + 5.5;
    const endTime = Math.max(line.time + 0.6, Math.min(nextTime, line.time + 12));
    if (trans.length === 0) {
      return { ...line, endTime };
    }
    let bestMatch: { time: number; text: string } | null = null;
    let bestDiff = 0.55;
    for (const candidate of trans) {
      const diff = Math.abs(candidate.time - line.time);
      if (diff < bestDiff) {
        bestDiff = diff;
        bestMatch = candidate;
      }
    }
    return bestMatch ? { ...line, endTime, trans: bestMatch.text } : { ...line, endTime };
  });
}

export interface PlayDetailViewProps {
  mode: AppMode;
  player: PlayerSnapshot;
  buffering?: boolean;
  queue: Track[];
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
  onTransitionProgress?: (p: number) => void;
  onClose: () => void;
  onTogglePlay: () => void;
  onPrev: () => void;
  onNext: () => void;
  onSeek: (secs: number) => void;
  onScrubbingChange?: (dragging: boolean) => void;
  onVolume: (vol: number) => void;
  onChangePlayMode: (mode: PlayMode) => void;
  onSelectQueueTrack: (track: Track) => void;
  onChangePlayQuality: (q: Quality) => void;
  onChangeDownloadQuality: (q: Quality) => void;
  onToggleSave: (track: Track) => void;
  onDownload: (track: Track) => void;
  onRetry: () => void;
  onResync: () => void;
  onOpenLogin: (platform: StreamingPlatform) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function PlayDetailView({
  mode,
  player,
  buffering = false,
  queue,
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
  onTransitionProgress,
  onClose,
  onTogglePlay,
  onPrev,
  onNext,
  onSeek,
  onScrubbingChange,
  onVolume,
  onChangePlayMode,
  onSelectQueueTrack,
  onChangePlayQuality,
  onChangeDownloadQuality,
  onToggleSave,
  onDownload,
  onRetry,
  onResync,
  onOpenLogin,
  t,
}: PlayDetailViewProps) {
  const track = player.track;
  const activeLineRef = useRef<HTMLButtonElement | null>(null);
  const overlayRef = useRef<HTMLDivElement | null>(null);
  const dragStartYRef = useRef<number | null>(null);
  const dragStartProgressRef = useRef(1);
  const activePointerIdRef = useRef<number | null>(null);
  const progressRef = useRef(0);
  const closingRef = useRef(false);
  const prevActiveIndexRef = useRef(-1);
  const manualScrollUntilRef = useRef(0);
  const [scrollDir, setScrollDir] = useState<1 | -1>(1);
  const [previewProgress, setPreviewProgress] = useState<number | null>(null);
  const { registerAnchor, hiddenKeys, flyArtwork } = useSharedArtwork();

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

  // Smooth spring close on Escape (bubble on document runs after modal/popover capture handlers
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
    () => mergeLyrics(player.lyric.lyric || player.lyric.lxlyric, player.lyric.tlyric),
    [player.lyric.lyric, player.lyric.lxlyric, player.lyric.tlyric],
  );

  const plainFallbackLines = useMemo(() => {
    if (lines.length > 0 || !player.lyric.lyric.trim()) return [];
    return player.lyric.lyric
      .split(/\r?\n/)
      .map((s) => s.replace(/^\[[^\]]+\]/g, '').trim())
      .filter(Boolean);
  }, [lines.length, player.lyric.lyric]);

  const shownProgress = previewProgress ?? progress;

  const activeIndex = useMemo(() => {
    if (lines.length === 0) return -1;
    let idx = 0;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].time <= shownProgress + 0.15) {
        idx = i;
      } else {
        break;
      }
    }
    return idx;
  }, [lines, shownProgress]);

  useEffect(() => {
    prevActiveIndexRef.current = -1;
    manualScrollUntilRef.current = 0;
  }, [track?.id]);

  useEffect(() => {
    if (activeIndex >= 0 && prevActiveIndexRef.current >= 0 && activeIndex !== prevActiveIndexRef.current) {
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
  const playModeLabel = t(`player.playMode.${player.playMode}` as TranslationKey);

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
              className={`detail-transport-btn detail-transport-sub${
                player.playMode !== 'listloop' ? ' active' : ''
              }`}
              onClick={() => onChangePlayMode(nextPlayMode(player.playMode))}
              title={playModeLabel}
              aria-label={playModeLabel}
              data-testid="detail-mode-btn"
            >
              {player.playMode === 'singleloop' ? (
                <Repeat1 size={19} strokeWidth={1.85} />
              ) : player.playMode === 'shuffle' ? (
                <Shuffle size={19} strokeWidth={1.85} />
              ) : (
                <Repeat size={19} strokeWidth={1.85} />
              )}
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

            <QueuePopover
              queue={queue}
              currentTrackId={track.id}
              queueIndex={player.queueIndex}
              variant="detail"
              onSelectTrack={onSelectQueueTrack}
              t={t}
            />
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
        </div>

        {/* Apple Music / MeloX Cascade Staggered Optical-Depth Lyrics */}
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
              const cascadeIndex = scrollDir > 0 ? Math.max(0, signedDist + 1) : Math.max(0, -signedDist + 1);
              const cascadeDelayMs = reduceMotion ? 0 : Math.min(180, cascadeIndex * 28);
              // Active line sweep glow progress
              const linePct = isActive
                ? Math.max(
                    0,
                    Math.min(100, ((shownProgress - line.time) / Math.max(0.4, line.endTime - line.time)) * 100),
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
                    onSeek(line.time);
                  }}
                >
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
                  {line.trans && <span className="lyric-trans">{line.trans}</span>}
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
  );
}
