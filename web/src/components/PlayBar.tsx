import {
  Download,
  Heart,
  ListMusic,
  Maximize2,
  MessageSquareQuote,
  Music,
  Repeat,
  Repeat1,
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
import { ScrubBar } from './ScrubBar';

interface PlayBarProps {
  mode: AppMode;
  player: PlayerSnapshot;
  progress: number;
  duration: number;
  isSaved: boolean;
  playQuality: Quality;
  downloadQuality: Quality;
  liquidGlassEnabled: boolean;
  reduceMotion: boolean;
  onTogglePlay: () => void;
  onPrev: () => void;
  onNext: () => void;
  onSeek: (secs: number) => void;
  onVolume: (vol: number) => void;
  onChangePlayQuality: (q: Quality) => void;
  onChangeDownloadQuality: (q: Quality) => void;
  onToggleSave: (track: Track) => void;
  onDownload: (track: Track) => void;
  onOpenDetail: () => void;
  queueOpen: boolean;
  onToggleQueue: () => void;
  onChangePlayMode: (mode: PlayMode) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function PlayBar({
  mode,
  player,
  progress,
  duration,
  isSaved,
  playQuality,
  downloadQuality,
  liquidGlassEnabled,
  reduceMotion,
  onTogglePlay,
  onPrev,
  onNext,
  onSeek,
  onVolume,
  onChangePlayQuality,
  onChangeDownloadQuality,
  onToggleSave,
  onDownload,
  onOpenDetail,
  queueOpen,
  onToggleQueue,
  onChangePlayMode,
  t,
}: PlayBarProps) {
  const { registerAnchor, hiddenKeys } = useSharedArtwork();
  const track = player.track;
  if (!track) return null;

  const remaining = Math.max(0, duration - progress);
  const badgeText = qualityLabel(player.resolvedQuality ?? playQuality);
  const coverHidden = hiddenKeys.has('mini-player-artwork');
  const allowDownload = canDownloadTrack(track, mode);
  const isShuffle = player.playMode === 'shuffle';
  const isSingleLoop = player.playMode === 'singleloop';
  const isRepeatActive = player.playMode === 'listloop' || isSingleLoop;

  const handleToggleShuffle = () => {
    onChangePlayMode(isShuffle ? 'listloop' : 'shuffle');
  };

  const handleCycleRepeat = () => {
    onChangePlayMode(player.playMode === 'listloop' ? 'singleloop' : 'listloop');
  };

  return (
    <div className="playbar-wrap">
      <LiquidGlassSurface
        enabled={liquidGlassEnabled}
        variant="bar"
        className="playbar"
        data-testid="playbar"
      >
        {/* Left: Transport controls with Shuffle, Prev, Play/Pause, Next, Repeat */}
        <div className="playbar-transport">
          <button
            type="button"
            className={`transport-btn mode-btn${isShuffle ? ' active' : ''}`}
            onClick={handleToggleShuffle}
            aria-label={t('player.shuffle')}
            aria-pressed={isShuffle}
            title={t('player.mode.shuffle')}
            data-testid="playbar-shuffle-btn"
          >
            <Shuffle size={14} strokeWidth={1.85} />
          </button>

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
            isResolving={player.status === 'resolving'}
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

          <button
            type="button"
            className={`transport-btn mode-btn${isRepeatActive ? ' active' : ''}`}
            onClick={handleCycleRepeat}
            aria-label={
              isSingleLoop ? t('player.mode.singleloop') : t('player.mode.listloop')
            }
            aria-pressed={isRepeatActive}
            title={
              isSingleLoop ? t('player.mode.singleloop') : t('player.mode.listloop')
            }
            data-testid="playbar-repeat-btn"
            data-mode={player.playMode}
          >
            {isSingleLoop ? (
              <Repeat1 size={14} strokeWidth={1.9} />
            ) : (
              <Repeat size={14} strokeWidth={1.85} />
            )}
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
            <div className="playbar-lcd-sub">
              {player.status === 'resolving'
                ? t('player.resolving', { source: player.resolvingSource || '…' })
                : `${track.singer}${track.albumName ? ` — ${track.albumName}` : ''}`}
            </div>
          </div>

          <div className="playbar-lcd-times tabular">
            <span>{formatTime(progress)}</span>
            <span className="playbar-lcd-sep">/</span>
            <span>-{formatTime(remaining)}</span>
          </div>
        </button>

        {/* Right: Quality + Volume + Save + Download + Lyrics toggle */}
        <div className="playbar-right">
          <QualityPopover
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
            className={`icon-btn queue-trigger-btn${queueOpen ? ' active' : ''}`}
            style={{ width: 30, height: 30 }}
            onClick={onToggleQueue}
            title={t('player.queue')}
            aria-label={t('player.queue')}
            aria-expanded={queueOpen}
            data-testid="playbar-queue-btn"
          >
            <ListMusic size={15} strokeWidth={1.8} />
            {player.queueLen > 0 && (
              <span className="queue-badge tabular" data-testid="playbar-queue-badge">
                {player.queueLen > 99 ? '99+' : player.queueLen}
              </span>
            )}
          </button>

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
          />
        </div>
      </LiquidGlassSurface>
    </div>
  );
}
