import { useEffect, useState } from 'react';
import {
  ArrowLeft,
  Download,
  FolderPlus,
  Heart,
  ListEnd,
  ListPlus,
  Loader2,
  Music,
  Play,
  Shuffle,
} from 'lucide-react';
import {
  api,
  bestQuality,
  canDownloadTrack,
  formatTime,
  qualityLabel,
  safeRemoteImageUrl,
  type AppMode,
  type CollectionDetail,
  type CollectionSummary,
  type Track,
} from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from '../components/LiquidGlass';
import { useSharedArtwork } from '../motion/sharedArtworkStore';

interface CollectionDetailViewProps {
  collection: CollectionSummary;
  heroSharedKey: string;
  mode: AppMode;
  currentTrackId: string | null;
  savedIds: Set<string>;
  liquidGlassEnabled: boolean;
  onBack: () => void;
  onPlay: (track: Track, queue: Track[]) => void;
  onShufflePlay?: (tracks: Track[]) => void;
  onPlayNext?: (track: Track) => void;
  onAddToQueue?: (track: Track) => void;
  onAddToPlaylist?: (tracks: Track[]) => void;
  onDownload: (tracks: Track[]) => void;
  onToggleSave: (track: Track) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function CollectionDetailView({
  collection,
  heroSharedKey,
  mode,
  currentTrackId,
  savedIds,
  liquidGlassEnabled,
  onBack,
  onPlay,
  onShufflePlay,
  onPlayNext,
  onAddToQueue,
  onAddToPlaylist,
  onDownload,
  onToggleSave,
  t,
}: CollectionDetailViewProps) {
  const [reloadSeq, setReloadSeq] = useState(0);
  const collectionKey = `${collection.source}:${collection.kind}:${collection.id}:${reloadSeq}`;
  const [loaded, setLoaded] = useState<{
    key: string;
    detail: CollectionDetail | null;
    failed: boolean;
  } | null>(null);
  const { registerAnchor, hiddenKeys } = useSharedArtwork();

  useEffect(() => {
    let cancelled = false;
    api
      .streamingCollectionDetail(collection.source, collection.kind, collection.id)
      .then((res) => {
        if (!cancelled) setLoaded({ key: collectionKey, detail: res, failed: false });
      })
      .catch(() => {
        if (!cancelled) {
          setLoaded({ key: collectionKey, detail: null, failed: true });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [collection, collectionKey]);

  const loading = loaded?.key !== collectionKey;
  const failed = loaded?.key === collectionKey && loaded.failed;
  const detail = loaded?.key === collectionKey ? loaded.detail : null;
  const summary = detail?.summary ?? collection;
  const tracks = detail?.tracks ?? [];
  const downloadableTracks = tracks.filter((tr) => canDownloadTrack(tr, mode));
  const hidden = hiddenKeys.has(heroSharedKey);
  const safeHeroCover = safeRemoteImageUrl(summary.coverUrl);

  return (
    <section
      aria-label={summary.title}
      className="collection-detail-view"
      data-testid="collection-detail-view"
    >
      <div className="collection-detail-top">
        <button type="button" className="btn-secondary" onClick={onBack}>
          <ArrowLeft size={15} strokeWidth={2} />
          <span>{t('collection.back')}</span>
        </button>
      </div>

      <LiquidGlassSurface
        enabled={liquidGlassEnabled}
        variant="card"
        interactive={false}
        className="collection-hero"
      >
        <div className="collection-hero-shadow">
          <div
            ref={(el) => registerAnchor(heroSharedKey, el)}
            className="collection-hero-art"
            style={{ opacity: hidden ? 0 : 1 }}
          >
            {safeHeroCover ? (
              <img src={safeHeroCover} alt={summary.title} referrerPolicy="no-referrer" />
            ) : (
              <div className="collection-card-placeholder">
                <Music size={48} strokeWidth={1.3} />
              </div>
            )}
          </div>
        </div>

        <div className="collection-hero-info">
          <span className="featured-kicker">{summary.subtitle}</span>
          <h1 className="collection-hero-title">{summary.title}</h1>
          {detail?.description && <p className="collection-hero-desc">{detail.description}</p>}
          <div className="collection-hero-actions">
            <button
              type="button"
              className="btn-primary"
              disabled={tracks.length === 0}
              onClick={() => tracks[0] && onPlay(tracks[0], tracks)}
            >
              <Play size={15} strokeWidth={2} fill="currentColor" />
              <span>{t('collection.playAll')}</span>
            </button>
            {onShufflePlay && (
              <button
                type="button"
                className="btn-secondary"
                disabled={tracks.length === 0}
                onClick={() => onShufflePlay(tracks)}
              >
                <Shuffle size={14} strokeWidth={1.85} />
                <span>{t('player.shuffle')}</span>
              </button>
            )}
            {onAddToPlaylist && tracks.length > 0 && (
              <button
                type="button"
                className="btn-secondary"
                onClick={() => onAddToPlaylist(tracks)}
              >
                <FolderPlus size={15} strokeWidth={1.85} />
                <span>{t('track.addToPlaylist')}</span>
              </button>
            )}
            {downloadableTracks.length > 0 && (
              <button
                type="button"
                className="btn-secondary"
                onClick={() => onDownload(downloadableTracks)}
              >
                <Download size={15} strokeWidth={1.9} />
                <span>{t('collection.downloadAll')}</span>
              </button>
            )}
          </div>
        </div>
      </LiquidGlassSurface>

      {loading ? (
        <div className="empty-stage">
          <Loader2 size={24} strokeWidth={1.8} className="spin-icon" />
          <p>{t('collection.loading')}</p>
        </div>
      ) : failed || tracks.length === 0 ? (
        <div className="empty-stage">
          <p>{failed ? t('discover.empty') : t('search.empty')}</p>
          <button
            type="button"
            className="btn-secondary"
            onClick={() => setReloadSeq((n) => n + 1)}
          >
            {t('player.retry')}
          </button>
        </div>
      ) : (
        <div className="track-list" role="list">
          {tracks.map((track) => {
            const isCurrent = track.id === currentTrackId;
            const isSaved = savedIds.has(track.id);
            const q = bestQuality(track);
            const safePic = safeRemoteImageUrl(track.picUrl);
            const allowDownload = canDownloadTrack(track, mode);
            return (
              <div
                key={track.id}
                role="listitem"
                className={`track-row no-check${isCurrent ? ' playing' : ''}`}
                onDoubleClick={() => onPlay(track, tracks)}
              >
                <div className="track-cover">
                  {safePic ? (
                    <img
                      src={safePic}
                      alt={track.name}
                      loading="lazy"
                      referrerPolicy="no-referrer"
                    />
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
                </div>

                <div className="track-duration tabular">
                  {track.interval || formatTime(track.durationSecs)}
                </div>

                <div className="track-actions">
                  <button
                    type="button"
                    className={`icon-btn${isCurrent ? ' active' : ''}`}
                    onClick={() => onPlay(track, tracks)}
                    title={t('track.play')}
                    aria-label={t('track.play')}
                  >
                    <Play size={15} strokeWidth={1.9} fill="currentColor" />
                  </button>
                  {onPlayNext && (
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => onPlayNext(track)}
                      title={t('track.playNext')}
                      aria-label={t('track.playNext')}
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
                    >
                      <FolderPlus size={15} strokeWidth={1.75} />
                    </button>
                  )}
                  {allowDownload && (
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => onDownload([track])}
                      title={t('track.download')}
                      aria-label={t('track.download')}
                    >
                      <Download size={15} strokeWidth={1.8} />
                    </button>
                  )}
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
