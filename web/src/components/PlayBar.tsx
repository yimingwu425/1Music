import { useState } from 'react';
import {
  AlertCircle,
  Download,
  Heart,
  Maximize2,
  MessageSquareQuote,
  Music,
  Repeat,
  Repeat1,
  RotateCcw,
  Shuffle,
  SkipBack,
  SkipForward,
  Volume2,
  VolumeX,
} from 'lucide-react';
import {
  canDownloadTrack,
  formatTime,
  qualityLabel,
  type AppMode,
  type PlayMode,
  type PlayerSnapshot,
  type Quality,
  type Track,
} from '../api/client';
import type { TranslationKey } from '../i18n';
import { useSharedArtwork } from '../motion/sharedArtworkStore';
import { LiquidGlassSurface } from './LiquidGlass';
import { PlayPauseMorphButton } from './PlayPauseMorphButton';
import { QualityPopover } from './QualityPopover';
import { QueuePopover } from './QueuePopover';
import { ScrubBar } from './ScrubBar';

function nextPlayMode(mode: PlayMode): PlayMode {
  if (mode === 'listloop') return 'singleloop';
  if (mode === 'singleloop') return 'shuffle';
  return 'listloop';
}

interface PlayBarProps {
  mode: AppMode;
  player: PlayerSnapshot;
  buffering?: boolean;
  queue: Track[];
  progress: number;
  duration: number;
  isSaved: boolean;
  playQuality: Quality;
  downloadQuality: Quality;
  liquidGlassEnabled: boolean;
  reduceMotion: boolean;
  onTogglePlay: () => void;
  onRetry: () => void;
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
  onOpenDetail: () => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function PlayBar({
  mode,
  player,
  buffering = false,
  queue,
  progress,
  duration,
  isSaved,
  playQuality,
  downloadQuality,
  liquidGlassEnabled,
  reduceMotion,
  onTogglePlay,
  onRetry,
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
  onOpenDetail,
  t,
}: PlayBarProps) {
  const { registerAnchor, hiddenKeys } = useSharedArtwork();
  const [previewProgress, setPreviewProgress] = useState<number | null>(null);
  const track = player.track;
  if (!track) return null;

  const shownProgress = previewProgress ?? progress;
  const remaining = Math.max(0, duration - shownProgress);
  const badgeText = qualityLabel(player.resolvedQuality ?? playQuality);
  const coverHidden = hiddenKeys.has('mini-player-artwork');
  const allowDownload = canDownloadTrack(track, mode);
  const isFailed = player.status === 'failed';
  const playModeLabel = t(`player.playMode.${player.playMode}` as TranslationKey);

  return (
    <div className="playbar-wrap">
      <LiquidGlassSurface
        enabled={liquidGlassEnabled}
        variant="bar"
        className={`playbar${isFailed ? ' failed' : ''}`}
        data-testid="playbar"
      >
        {/* Left: Pure single-row transport controls with MeloX morph play/pause */}
        <div className="playbar-transport">
          <button
            type="button"
            className="transport-btn"
            onClick={onPrev}
            aria-label="Previous"
          >
            <SkipBack size={16} strokeWidth={1.7} fill="currentColor" />
          </button>

          <PlayPauseMorphButton
            isPlaying={player.status === 'playing'}
            isResolving={player.status === 'resolving' || buffering}
            reduceMotion={reduceMotion}
            size="bar"
            className="transport-btn primary"
            onClick={onTogglePlay}
            testId="playbar-play-btn"
          />

          <button
            type="button"
            className="transport-btn"
            onClick={onNext}
            aria-label="Next"
          >
            <SkipForward size={16} strokeWidth={1.7} fill="currentColor" />
          </button>
        </div>

        {/* Center: Frameless track info floating directly on the liquid glass pill */}
        <button
          type="button"
          className="playbar-track-open"
          onClick={(e) => {
            e.currentTarget.blur();
            onOpenDetail();
          }}
          title={t('player.openDetail')}
          data-testid="playbar-open-detail"
        >
          <div
            ref={(el) => registerAnchor('mini-player-artwork', el)}
            className="playbar-cover"
            style={{ opacity: coverHidden ? 0 : 1 }}
          >
            {track.picUrl ? (
              <img src={track.picUrl} alt={track.name} referrerPolicy="no-referrer" />
            ) : (
              <Music size={15} strokeWidth={1.6} />
            )}
            <span className="playbar-cover-overlay" aria-hidden="true">
              <Maximize2 size={13} strokeWidth={2} />
            </span>
          </div>

          <div className="playbar-lcd-info">
            <div className="playbar-lcd-title">{track.name}</div>
            <div className={`playbar-lcd-sub${isFailed ? ' failed' : ''}`}>
              {isFailed ? (
                <span className="playbar-failed-inline">
                  <AlertCircle size={12} strokeWidth={2} />
                  <span>{t('player.failedHint')}</span>
                </span>
              ) : player.status === 'resolving' ? (
                t('player.resolving', { source: player.resolvingSource || '…' })
              ) : buffering ? (
                t('player.buffering')
              ) : (
                `${track.singer}${track.albumName ? ` — ${track.albumName}` : ''}`
              )}
            </div>
          </div>

          <div className="playbar-lcd-times tabular">
            <span>{formatTime(shownProgress)}</span>
            <span className="playbar-lcd-sep">/</span>
            <span>-{formatTime(remaining)}</span>
          </div>
        </button>

        {/* Right: Retry (if failed) + Quality + Volume + PlayMode + Queue + Save + Download + Lyrics */}
        <div className="playbar-right">
          {isFailed && (
            <button
              type="button"
              className="playbar-retry-pill"
              onClick={onRetry}
              title={t('player.retry')}
              data-testid="playbar-retry-btn"
            >
              <RotateCcw size={12} strokeWidth={2.1} />
              <span>{t('player.retry')}</span>
            </button>
          )}

          <QualityPopover
            mode={mode}
            playQuality={playQuality}
            downloadQuality={downloadQuality}
            badgeText={badgeText}
            variant="bar"
            onChangePlayQuality={onChangePlayQuality}
            onChangeDownloadQuality={onChangeDownloadQuality}
            t={t}
          />

          <div className="playbar-vol">
            <button
              type="button"
              className="icon-btn"
              style={{ width: 28, height: 28 }}
              onClick={() => onVolume(player.volume > 0 ? 0 : 0.85)}
              aria-label="Toggle mute"
            >
              {player.volume <= 0.01 ? (
                <VolumeX size={14} strokeWidth={1.8} />
              ) : (
                <Volume2 size={14} strokeWidth={1.8} />
              )}
            </button>
            <ScrubBar
              value={player.volume}
              max={1}
              variant="volume"
              ariaLabel="Volume"
              onChange={onVolume}
            />
          </div>

          <button
            type="button"
            className={`icon-btn${player.playMode !== 'listloop' ? ' active' : ''}`}
            style={{ width: 30, height: 30 }}
            onClick={() => onChangePlayMode(nextPlayMode(player.playMode))}
            title={playModeLabel}
            aria-label={playModeLabel}
            data-testid="playbar-mode-btn"
          >
            {player.playMode === 'singleloop' ? (
              <Repeat1 size={15} strokeWidth={1.85} />
            ) : player.playMode === 'shuffle' ? (
              <Shuffle size={15} strokeWidth={1.85} />
            ) : (
              <Repeat size={15} strokeWidth={1.85} />
            )}
          </button>

          <QueuePopover
            queue={queue}
            currentTrackId={track.id}
            queueIndex={player.queueIndex}
            variant="bar"
            onSelectTrack={onSelectQueueTrack}
            t={t}
          />

          <button
            type="button"
            className={`icon-btn${isSaved ? ' active' : ''}`}
            style={{ width: 30, height: 30 }}
            onClick={() => onToggleSave(track)}
            title={isSaved ? t('track.unsave') : t('track.save')}
          >
            <Heart size={15} strokeWidth={1.8} fill={isSaved ? 'currentColor' : 'none'} />
          </button>

          {allowDownload && (
            <button
              type="button"
              className="icon-btn"
              style={{ width: 30, height: 30 }}
              onClick={() => onDownload(track)}
              title={t('track.download')}
            >
              <Download size={15} strokeWidth={1.8} />
            </button>
          )}

          <button
            type="button"
            className="icon-btn"
            style={{ width: 30, height: 30 }}
            onClick={onOpenDetail}
            title={t('player.openDetail')}
          >
            <MessageSquareQuote size={15} strokeWidth={1.8} />
          </button>
        </div>

        {/* Flush hairline scrub bar integrated cleanly along the bottom edge of the pill */}
        <div className="playbar-bottom-scrub">
          <ScrubBar
            value={progress}
            max={duration}
            variant="bar"
            ariaLabel="Seek"
            onChange={onSeek}
            onPreview={setPreviewProgress}
            onDragChange={onScrubbingChange}
          />
        </div>
      </LiquidGlassSurface>
    </div>
  );
}
