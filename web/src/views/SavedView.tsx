import { useMemo, useState } from 'react';
import {
  Download,
  FolderPlus,
  Heart,
  ListEnd,
  ListPlus,
  Music,
  Play,
  Shuffle,
} from 'lucide-react';
import {
  bestQuality,
  canDownloadTrack,
  formatTime,
  qualityLabel,
  type AppMode,
  type Track,
} from '../api/client';
import type { TranslationKey } from '../i18n';

export interface SavedViewProps {
  mode: AppMode;
  saved: Track[];
  currentTrackId: string | null;
  onPlay: (track: Track, queue: Track[]) => void;
  onShufflePlay?: (tracks: Track[]) => void;
  onPlayNext?: (track: Track) => void;
  onAddToQueue?: (track: Track) => void;
  onAddToPlaylist?: (tracks: Track[]) => void;
  onDownload: (track: Track) => void;
  onDownloadAll: (tracks: Track[]) => void;
  onUnsave: (track: Track) => void;
  onGoSearch: () => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function SavedView({
  mode,
  saved,
  currentTrackId,
  onPlay,
  onShufflePlay,
  onPlayNext,
  onAddToQueue,
  onAddToPlaylist,
  onDownload,
  onDownloadAll,
  onUnsave,
  onGoSearch,
  t,
}: SavedViewProps) {
  const [filter, setFilter] = useState('');

  const filtered = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return saved;
    return saved.filter(
      (track) =>
        track.name.toLowerCase().includes(q) ||
        track.singer.toLowerCase().includes(q) ||
        track.albumName.toLowerCase().includes(q),
    );
  }, [saved, filter]);

  const downloadable = useMemo(
    () => filtered.filter((track) => canDownloadTrack(track, mode)),
    [filtered, mode],
  );

  return (
    <section aria-label={t('saved.title')}>
      <div className="page-header">
        <h1 className="page-title">{t('saved.title')}</h1>

        {saved.length > 0 && (
          <div className="saved-header-actions">
            <button
              type="button"
              className="btn-primary"
              style={{ height: 36, padding: '0 16px' }}
              disabled={filtered.length === 0}
              onClick={() => filtered[0] && onPlay(filtered[0], filtered)}
              data-testid="saved-play-all"
            >
              <Play size={14} strokeWidth={2} fill="currentColor" />
              <span>{t('collection.playAll')}</span>
            </button>
            {onShufflePlay && (
              <button
                type="button"
                className="btn-secondary"
                disabled={filtered.length === 0}
                onClick={() => onShufflePlay(filtered)}
                data-testid="saved-shuffle-all"
              >
                <Shuffle size={14} strokeWidth={1.85} />
                <span>{t('player.shuffle')}</span>
              </button>
            )}
            <input
              type="text"
              className="text-input saved-filter-input"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder={t('saved.filterPlaceholder')}
              data-testid="saved-filter-input"
            />
            {mode === 'local' && (
              <button
                type="button"
                className="btn-secondary"
                disabled={downloadable.length === 0}
                onClick={() => onDownloadAll(downloadable)}
                data-testid="saved-download-all"
              >
                <Download size={14} strokeWidth={1.85} />
                {t('saved.downloadAll')}
              </button>
            )}
          </div>
        )}
      </div>

      {saved.length === 0 ? (
        <div className="empty-stage" data-testid="saved-empty">
          <Heart size={36} strokeWidth={1.4} />
          <h2 className="empty-stage-title">{t('saved.emptyTitle')}</h2>
          <button
            type="button"
            className="btn-primary"
            onClick={onGoSearch}
            data-testid="saved-empty-cta"
          >
            {t('saved.emptyCta')}
          </button>
        </div>
      ) : filtered.length === 0 ? (
        <div className="empty-stage">
          <Music size={34} strokeWidth={1.4} />
          <h2 className="empty-stage-title">{t('search.empty')}</h2>
        </div>
      ) : (
        <div className="track-list" role="list">
          {filtered.map((track) => {
            const isPlaying = currentTrackId === track.id;
            const best = bestQuality(track);
            const allowDownload = canDownloadTrack(track, mode);

            return (
              <div
                key={track.id}
                role="listitem"
                className={`track-row no-check${isPlaying ? ' playing' : ''}`}
                onDoubleClick={() => onPlay(track, filtered)}
                data-testid="saved-track-row"
              >
                <div className="track-cover">
                  {track.picUrl ? (
                    <img
                      src={track.picUrl}
                      alt={track.name}
                      loading="lazy"
                      referrerPolicy="no-referrer"
                    />
                  ) : (
                    <Music size={18} strokeWidth={1.6} />
                  )}
                </div>

                <div className="track-title-col">
                  <div className="track-name" title={track.name}>
                    {track.name}
                    <span className="platform-chip">
                      {t(`search.platform.${track.source}` as TranslationKey)}
                    </span>
                  </div>
                  <div className="track-singer" title={track.singer}>
                    {track.singer}
                  </div>
                </div>

                <div className="track-album" title={track.albumName}>
                  {track.albumName || '—'}
                </div>

                <div>
                  <span className="quality-tag">{qualityLabel(best)}</span>
                </div>

                <div className="track-duration tabular">
                  {track.interval || formatTime(track.durationSecs)}
                </div>

                <div className="track-actions">
                  <button
                    type="button"
                    className={`icon-btn${isPlaying ? ' active' : ''}`}
                    onClick={() => onPlay(track, filtered)}
                    title={t('track.play')}
                    aria-label={t('track.play')}
                    data-testid="track-play-btn"
                  >
                    <Play size={15} strokeWidth={1.9} />
                  </button>
                  {onPlayNext && (
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => onPlayNext(track)}
                      title={t('track.playNext')}
                      aria-label={t('track.playNext')}
                      data-testid="track-play-next-btn"
                    >
                      <ListPlus size={15} strokeWidth={1.8} />
                    </button>
                  )}
                  {onAddToQueue && (
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => onAddToQueue(track)}
                      title={t('track.addToQueue')}
                      aria-label={t('track.addToQueue')}
                      data-testid="track-add-queue-btn"
                    >
                      <ListEnd size={15} strokeWidth={1.8} />
                    </button>
                  )}
                  {onAddToPlaylist && (
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => onAddToPlaylist([track])}
                      title={t('track.addToPlaylist')}
                      aria-label={t('track.addToPlaylist')}
                      data-testid="track-add-playlist-btn"
                    >
                      <FolderPlus size={15} strokeWidth={1.75} />
                    </button>
                  )}
                  {allowDownload && (
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => onDownload(track)}
                      title={t('track.download')}
                      aria-label={t('track.download')}
                      data-testid="track-download-btn"
                    >
                      <Download size={15} strokeWidth={1.75} />
                    </button>
                  )}
                  <button
                    type="button"
                    className="icon-btn active"
                    onClick={() => onUnsave(track)}
                    title={t('track.unsave')}
                    aria-label={t('track.unsave')}
                    data-testid="track-save-btn"
                  >
                    <Heart size={15} strokeWidth={1.75} fill="currentColor" />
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
