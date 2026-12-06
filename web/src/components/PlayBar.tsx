import {
  Download,
  Heart,
  Loader2,
  Maximize2,
  MessageSquareQuote,
  Music,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  Volume2,
  VolumeX,
} from 'lucide-react';
import { formatTime, qualityLabel, type PlayerSnapshot, type Quality, type Track } from '../api/client';
import type { TranslationKey } from '../i18n';
import { QualityPopover } from './QualityPopover';
import { ScrubBar } from './ScrubBar';

interface PlayBarProps {
  player: PlayerSnapshot;
  progress: number;
  duration: number;
  isSaved: boolean;
  playQuality: Quality;
  downloadQuality: Quality;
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
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function PlayBar({
  player,
  progress,
  duration,
  isSaved,
  playQuality,
  downloadQuality,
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
  t,
}: PlayBarProps) {
  const track = player.track;
  if (!track) return null;

  const remaining = Math.max(0, duration - progress);
  const badgeText = qualityLabel(player.resolvedQuality ?? playQuality);

  return (
    <div className="playbar-wrap">
      <div className="playbar" data-testid="playbar">
        {/* Left: Pure single-row transport controls */}
        <div className="playbar-transport">
          <button
            type="button"
            className="transport-btn"
            onClick={onPrev}
            aria-label="Previous"
          >
            <SkipBack size={16} strokeWidth={1.7} fill="currentColor" />
          </button>

          <button
            type="button"
            className="transport-btn primary"
            onClick={onTogglePlay}
            aria-label={player.status === 'playing' ? 'Pause' : 'Play'}
            data-testid="playbar-play-btn"
          >
            {player.status === 'resolving' ? (
              <Loader2 size={18} strokeWidth={2.2} className="spin-icon" />
            ) : player.status === 'playing' ? (
              <Pause size={19} strokeWidth={1.7} fill="currentColor" />
            ) : (
              <Play size={19} strokeWidth={1.7} fill="currentColor" style={{ marginLeft: 1.5 }} />
            )}
          </button>

          <button
            type="button"
            className="transport-btn"
            onClick={onNext}
            aria-label="Next"
          >
            <SkipForward size={16} strokeWidth={1.7} fill="currentColor" />
          </button>
        </div>

        {/* Center: Frameless track info floating directly on the glass pill */}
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
          <div className="playbar-cover">
            {track.picUrl ? (
              <img src={track.picUrl} alt={track.name} />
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

          <button
            type="button"
            className="icon-btn"
            style={{ width: 30, height: 30 }}
            onClick={() => onDownload(track)}
            title={t('track.download')}
          >
            <Download size={15} strokeWidth={1.8} />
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
      </div>
    </div>
  );
}
