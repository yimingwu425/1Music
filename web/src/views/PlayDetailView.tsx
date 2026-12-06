import { useEffect, useMemo, useRef } from 'react';
import {
  ChevronDown,
  Download,
  Heart,
  Loader2,
  Music,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  Volume1,
  Volume2,
} from 'lucide-react';
import {
  formatTime,
  qualityLabel,
  type PlayerSnapshot,
  type Quality,
  type Track,
} from '../api/client';
import type { Language, TranslationKey } from '../i18n';
import { PlaybackErrorBanner } from '../components/PlaybackErrorBanner';
import { QualityPopover } from '../components/QualityPopover';
import { ScrubBar } from '../components/ScrubBar';

interface ParsedLyricLine {
  time: number;
  text: string;
  trans?: string;
}

const TIMESTAMP_RE = /\[(\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?\]/g;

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
    const text = line.replace(TIMESTAMP_RE, '').trim();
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
  if (trans.length === 0) return main;

  return main.map((line) => {
    let bestMatch: { time: number; text: string } | null = null;
    let bestDiff = 0.55;
    for (const candidate of trans) {
      const diff = Math.abs(candidate.time - line.time);
      if (diff < bestDiff) {
        bestDiff = diff;
        bestMatch = candidate;
      }
    }
    return bestMatch ? { ...line, trans: bestMatch.text } : line;
  });
}

export interface PlayDetailViewProps {
  player: PlayerSnapshot;
  progress: number;
  duration: number;
  isSaved: boolean;
  language: Language;
  playQuality: Quality;
  downloadQuality: Quality;
  onClose: () => void;
  onTogglePlay: () => void;
  onPrev: () => void;
  onNext: () => void;
  onSeek: (secs: number) => void;
  onVolume: (vol: number) => void;
  onChangePlayQuality: (q: Quality) => void;
  onChangeDownloadQuality: (q: Quality) => void;
  onToggleSave: (track: Track) => void;
  onDownload: (track: Track) => void;
  onRetry: () => void;
  onResync: () => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function PlayDetailView({
  player,
  progress,
  duration,
  isSaved,
  language,
  playQuality,
  downloadQuality,
  onClose,
  onTogglePlay,
  onPrev,
  onNext,
  onSeek,
  onVolume,
  onChangePlayQuality,
  onChangeDownloadQuality,
  onToggleSave,
  onDownload,
  onRetry,
  onResync,
  t,
}: PlayDetailViewProps) {
  const track = player.track;
  const activeLineRef = useRef<HTMLButtonElement | null>(null);

  const lines = useMemo(
    () => mergeLyrics(player.lyric.lyric, player.lyric.tlyric),
    [player.lyric.lyric, player.lyric.tlyric],
  );

  const plainFallbackLines = useMemo(() => {
    if (lines.length > 0 || !player.lyric.lyric.trim()) return [];
    return player.lyric.lyric
      .split(/\r?\n/)
      .map((s) => s.replace(/^\[[^\]]+\]/g, '').trim())
      .filter(Boolean);
  }, [lines.length, player.lyric.lyric]);

  const activeIndex = useMemo(() => {
    if (lines.length === 0) return -1;
    let idx = 0;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].time <= progress + 0.15) {
        idx = i;
      } else {
        break;
      }
    }
    return idx;
  }, [lines, progress]);

  useEffect(() => {
    if (activeIndex < 0) return;
    activeLineRef.current?.scrollIntoView({
      behavior: 'smooth',
      block: 'center',
    });
  }, [activeIndex, track?.id]);

  if (!track) return null;

  const displayQuality = player.resolvedQuality ?? playQuality;
  const remaining = Math.max(0, duration - progress);
  const losslessBadge =
    displayQuality === 'flac24bit'
      ? 'HI-RES LOSSLESS'
      : displayQuality === 'flac'
        ? 'LOSSLESS · FLAC'
        : `${qualityLabel(displayQuality)} · ${t(`search.platform.${track.source}` as TranslationKey)}`;

  return (
    <div
      className="play-detail-overlay"
      role="dialog"
      aria-modal="true"
      aria-label={track.name}
      data-testid="play-detail-overlay"
    >
      {track.picUrl && (
        <>
          <div
            className="play-detail-bg play-detail-bg-a"
            style={{ backgroundImage: `url(${track.picUrl})` }}
            aria-hidden="true"
          />
          <div
            className="play-detail-bg play-detail-bg-b"
            style={{ backgroundImage: `url(${track.picUrl})` }}
            aria-hidden="true"
          />
        </>
      )}
      <div className="play-detail-veil" aria-hidden="true" />

      <button
        type="button"
        className="play-detail-close"
        onClick={onClose}
        title={t('player.closeDetail')}
        aria-label={t('player.closeDetail')}
        data-testid="play-detail-close"
      >
        <ChevronDown size={20} strokeWidth={2} />
      </button>

      {player.status === 'failed' && player.failure && (
        <div className="play-detail-error-slot">
          <PlaybackErrorBanner
            failure={player.failure}
            track={track}
            language={language}
            onRetry={onRetry}
            onResync={onResync}
            onDownload={onDownload}
            t={t}
          />
        </div>
      )}

      <div className="play-detail-content">
        <div className="detail-left-column">
          <div className={`detail-artwork${player.status !== 'playing' ? ' paused' : ''}`}>
            {track.picUrl ? (
              <img src={track.picUrl} alt={track.name} />
            ) : (
              <Music size={64} strokeWidth={1.25} style={{ opacity: 0.4 }} />
            )}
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
              <button
                type="button"
                className="detail-pill-icon"
                onClick={() => onDownload(track)}
                title={t('track.download')}
                aria-label={t('track.download')}
              >
                <Download size={16} strokeWidth={1.9} />
              </button>
            </div>
          </div>

          <div className="detail-scrubber">
            <ScrubBar
              value={progress}
              max={duration}
              variant="detail"
              ariaLabel="Seek"
              onChange={onSeek}
            />
            <div className="detail-time-row tabular">
              <span>{formatTime(progress)}</span>
              <QualityPopover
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
              className="detail-transport-btn"
              onClick={onPrev}
              aria-label="Previous"
            >
              <SkipBack size={26} strokeWidth={1.6} fill="currentColor" />
            </button>

            <button
              type="button"
              className="detail-transport-btn primary"
              onClick={onTogglePlay}
              aria-label={player.status === 'playing' ? 'Pause' : 'Play'}
            >
              {player.status === 'resolving' ? (
                <Loader2 size={32} strokeWidth={2} className="spin-icon" />
              ) : player.status === 'playing' ? (
                <Pause size={36} strokeWidth={1.5} fill="currentColor" />
              ) : (
                <Play size={36} strokeWidth={1.5} fill="currentColor" style={{ marginLeft: 3 }} />
              )}
            </button>

            <button
              type="button"
              className="detail-transport-btn"
              onClick={onNext}
              aria-label="Next"
            >
              <SkipForward size={26} strokeWidth={1.6} fill="currentColor" />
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
        </div>

        <div className="lyric-scroll" data-testid="lyric-scroll">
          {lines.length > 0 ? (
            lines.map((line, idx) => {
              const dist = Math.abs(idx - activeIndex);
              const depthClass =
                dist === 0
                  ? 'active'
                  : dist === 1
                    ? 'near'
                    : dist === 2
                      ? 'mid'
                      : 'far';
              return (
                <button
                  key={`${line.time}-${idx}`}
                  ref={dist === 0 ? activeLineRef : undefined}
                  type="button"
                  className={`lyric-line ${depthClass}`}
                  onClick={() => onSeek(line.time)}
                >
                  <span>{line.text}</span>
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
