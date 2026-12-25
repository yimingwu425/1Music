import { useEffect, useMemo, useState } from 'react';
import { HardDrive, Heart, ListPlus, ListStart, Music, Play, RefreshCw } from 'lucide-react';
import { bestQuality, formatTime, qualityLabel, type Track } from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from '../components/LiquidGlass';

interface LocalLibraryViewProps {
  tracks: Track[];
  scanning: boolean;
  currentTrackId: string | null;
  savedIds: Set<string>;
  liquidGlassEnabled: boolean;
  onRefresh: (forceScan: boolean) => void;
  onPlay: (track: Track, queue: Track[]) => void;
  onPlayNext: (track: Track) => void;
  onAddToQueue: (track: Track) => void;
  onToggleSave: (track: Track) => void;
  onGoSearch: () => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function LocalLibraryView({
  tracks,
  scanning,
  currentTrackId,
  savedIds,
  liquidGlassEnabled,
  onRefresh,
  onPlay,
  onPlayNext,
  onAddToQueue,
  onToggleSave,
  onGoSearch,
  t,
}: LocalLibraryViewProps) {
  const [filter, setFilter] = useState('');

  useEffect(() => {
    onRefresh(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const visible = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return tracks;
    return tracks.filter(
      (tr) =>
        tr.name.toLowerCase().includes(q) ||
        tr.singer.toLowerCase().includes(q) ||
        tr.albumName.toLowerCase().includes(q),
    );
  }, [tracks, filter]);

  return (
    <section aria-label={t('local.title')} data-testid="local-library-view">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t('local.title')}</h1>
          <p className="page-subtitle">{t('local.subtitle')}</p>
        </div>

        <div className="saved-header-actions">
          <input
            type="search"
            className="text-input saved-filter-input"
            placeholder={t('local.filterPlaceholder')}
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
          />
          <button
            type="button"
            className="btn-secondary"
            disabled={scanning}
            onClick={() => onRefresh(true)}
            data-testid="local-rescan-btn"
          >
            <RefreshCw size={14} strokeWidth={1.9} className={scanning ? 'spin-icon' : ''} />
            <span>{scanning ? t('local.scanning') : t('local.rescan')}</span>
          </button>
        </div>
      </div>

      {visible.length === 0 ? (
        <LiquidGlassSurface enabled={liquidGlassEnabled} variant="card" className="empty-stage">
          <HardDrive size={36} strokeWidth={1.4} />
          <p className="empty-stage-title">
            {tracks.length === 0 ? t('local.emptyTitle') : t('search.empty')}
          </p>
          {tracks.length === 0 && (
            <button type="button" className="btn-primary" onClick={onGoSearch}>
              {t('local.emptyCta')}
            </button>
          )}
        </LiquidGlassSurface>
      ) : (
        <div className="track-list" role="list">
          {visible.map((track) => {
            const isCurrent = track.id === currentTrackId;
            const isSaved = savedIds.has(track.id);
            const q = bestQuality(track);
            const sizeLabel = track.qualities[0]?.size ?? '';
            return (
              <div
                key={track.id}
                role="listitem"
                className={`track-row no-check${isCurrent ? ' playing' : ''}`}
                onDoubleClick={() => onPlay(track, visible)}
              >
                <div className="track-cover">
                  {track.picUrl ? (
                    <img src={track.picUrl} alt={track.name} loading="lazy" />
                  ) : (
                    <Music size={16} strokeWidth={1.6} />
                  )}
                </div>

                <div className="track-title-col">
                  <div className="track-name" title={track.name}>
                    {track.name}
                  </div>
                  <div className="track-singer" title={track.singer}>
                    {track.singer}
                  </div>
                </div>

                <div className="track-album" title={track.albumName}>
                  {track.albumName || '—'}
                </div>

                <div className="track-badges">
                  <span className="quality-tag">{qualityLabel(q)}</span>
                  {sizeLabel && <span className="size-tag tabular">{sizeLabel}</span>}
                </div>

                <div className="track-duration tabular">
                  {track.interval || formatTime(track.durationSecs)}
                </div>

                <div className="track-actions">
                  <button
                    type="button"
                    className="icon-btn"
                    onClick={() => onPlay(track, visible)}
                    title={t('track.play')}
                    aria-label={t('track.play')}
                  >
                    <Play size={15} strokeWidth={1.9} fill="currentColor" />
                  </button>
                  <button
                    type="button"
                    className="icon-btn"
                    onClick={() => onPlayNext(track)}
                    title={t('track.playNext')}
                    aria-label={t('track.playNext')}
                    data-testid="track-play-next-btn"
                  >
                    <ListStart size={15} strokeWidth={1.75} />
                  </button>
                  <button
                    type="button"
                    className="icon-btn"
                    onClick={() => onAddToQueue(track)}
                    title={t('track.addToQueue')}
                    aria-label={t('track.addToQueue')}
                    data-testid="track-add-queue-btn"
                  >
                    <ListPlus size={15} strokeWidth={1.75} />
                  </button>
                  <button
                    type="button"
                    className={`icon-btn${isSaved ? ' active' : ''}`}
                    onClick={() => onToggleSave(track)}
                    title={isSaved ? t('track.unsave') : t('track.save')}
                    aria-label={isSaved ? t('track.unsave') : t('track.save')}
                  >
                    <Heart size={15} strokeWidth={1.8} fill={isSaved ? 'currentColor' : 'none'} />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
