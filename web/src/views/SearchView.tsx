import { useEffect, useMemo, useRef, useState, type FormEvent, type RefObject } from 'react';
import {
  Check,
  Clock,
  Download,
  FolderPlus,
  Heart,
  History,
  ListEnd,
  ListPlus,
  Loader2,
  Music,
  Play,
  Search,
  X,
} from 'lucide-react';
import {
  bestQuality,
  formatTime,
  qualityLabel,
  safeRemoteImageUrl,
  type PlayHistoryEntry,
  type Platform,
  type Track,
} from '../api/client';
import type { TranslationKey } from '../i18n';

const LOCAL_PLATFORMS: Array<Platform | 'all'> = ['all', 'kw', 'kg', 'tx', 'wy', 'mg'];
const STREAMING_PLATFORMS: Array<Platform | 'all'> = ['all', 'wy', 'tx', 'ytm'];

export interface SearchViewProps {
  query: string;
  platform: Platform | 'all';
  results: Track[];
  hasSearched: boolean;
  loading: boolean;
  error: string | null;
  currentTrackId: string | null;
  savedIds: Set<string>;
  hasPlugins?: boolean;
  isStreamingMode?: boolean;
  searchHistory?: string[];
  history?: PlayHistoryEntry[];
  inputRef?: RefObject<HTMLInputElement>;
  onQueryChange: (q: string) => void;
  onPlatformChange: (platform: Platform | 'all') => void;
  onSearch: (q?: string, nextPlatform?: Platform | 'all') => void;
  onRemoveSearchHistory?: (q: string) => void;
  onClearSearchHistory?: () => void;
  onClearHistory?: () => void;
  onPlay: (track: Track, queue: Track[]) => void;
  onPlayNext?: (track: Track) => void;
  onAddToQueue?: (track: Track) => void;
  onBatchQueue?: (tracks: Track[]) => void;
  onAddToPlaylist?: (tracks: Track[]) => void;
  onDownload: (track: Track) => void;
  onDownloadBatch: (tracks: Track[]) => void;
  onToggleSave: (track: Track) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function SearchView({
  query,
  platform,
  results,
  hasSearched,
  loading,
  error,
  currentTrackId,
  savedIds,
  hasPlugins = false,
  isStreamingMode = false,
  searchHistory = [],
  history = [],
  inputRef: externalRef,
  onQueryChange,
  onPlatformChange,
  onSearch,
  onRemoveSearchHistory,
  onClearSearchHistory,
  onClearHistory,
  onPlay,
  onPlayNext,
  onAddToQueue,
  onBatchQueue,
  onAddToPlaylist,
  onDownload,
  onDownloadBatch,
  onToggleSave,
  t,
}: SearchViewProps) {
  const PLATFORMS = useMemo(() => {
    if (isStreamingMode) return STREAMING_PLATFORMS;
    return hasPlugins ? [...LOCAL_PLATFORMS, 'plugin' as const] : LOCAL_PLATFORMS;
  }, [hasPlugins, isStreamingMode]);
  const internalRef = useRef<HTMLInputElement>(null);
  const inputRef = externalRef ?? internalRef;
  const [selection, setSelection] = useState<{ results: Track[]; ids: Set<string> }>(() => ({
    results,
    ids: new Set(),
  }));
  const selectedIds = useMemo(
    () => (selection.results === results ? selection.ids : new Set<string>()),
    [selection, results],
  );

  // Ctrl/Cmd+K focuses the search input
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        inputRef.current?.focus();
        inputRef.current?.select();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [inputRef]);

  const selectedTracks = useMemo(
    () => results.filter((track) => selectedIds.has(track.id)),
    [results, selectedIds],
  );

  const toggleSelect = (id: string) => {
    setSelection((prev) => {
      const base = prev.results === results ? prev.ids : new Set<string>();
      const next = new Set(base);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return { results, ids: next };
    });
  };

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (!query.trim()) return;
    onSearch(query, platform);
  };

  const handlePlatformClick = (next: Platform | 'all') => {
    onPlatformChange(next);
    if (query.trim()) {
      onSearch(query, next);
    }
  };

  const handleBatchDownload = () => {
    if (selectedTracks.length === 0) return;
    onDownloadBatch(selectedTracks);
    setSelection({ results, ids: new Set() });
  };

  const handleBatchQueue = () => {
    if (selectedTracks.length === 0 || !onBatchQueue) return;
    onBatchQueue(selectedTracks);
    setSelection({ results, ids: new Set() });
  };

  const handleBatchPlaylist = () => {
    if (selectedTracks.length === 0 || !onAddToPlaylist) return;
    onAddToPlaylist(selectedTracks);
    setSelection({ results, ids: new Set() });
  };

  const platformLabel = (p: Platform | 'all') =>
    p === 'all' ? t('search.allPlatforms') : t(`search.platform.${p}` as TranslationKey);

  const recentPlayedEntries = useMemo(() => history.slice(0, 8), [history]);
  const recentPlayedQueue = useMemo(
    () => recentPlayedEntries.map((entry) => entry.track),
    [recentPlayedEntries],
  );

  if (!hasSearched) {
    const hasFocalHistory = searchHistory.length > 0 || recentPlayedEntries.length > 0;
    return (
      <section
        className={`focal-stage${hasFocalHistory ? ' with-history' : ''}`}
        aria-label={t('nav.search')}
      >
        <h1 className="focal-title">
          {isStreamingMode ? t('search.streamingHeroTitle') : t('search.heroTitle')}
        </h1>
        <form className="search-capsule" onSubmit={handleSubmit}>
          <Search size={18} strokeWidth={1.8} style={{ color: 'var(--muted)', flexShrink: 0 }} />
          <input
            ref={inputRef}
            type="text"
            className="search-input"
            value={query}
            onChange={(e) => onQueryChange(e.target.value)}
            placeholder={t('search.placeholder')}
            autoFocus
            data-testid="search-input"
          />
          <button
            type="submit"
            className="btn-primary"
            disabled={loading || !query.trim()}
            data-testid="search-submit"
          >
            {loading && <Loader2 size={15} className="spin-icon" />}
            {loading ? t('search.searching') : t('search.button')}
          </button>
        </form>

        {searchHistory.length > 0 && (
          <div className="focal-history-block" data-testid="focal-recent-searches">
            <div className="focal-history-head">
              <div className="focal-history-title">
                <History size={14} strokeWidth={1.8} />
                <span>{t('search.recentSearches')}</span>
              </div>
              {onClearSearchHistory && (
                <button
                  type="button"
                  className="btn-ghost focal-clear-btn"
                  onClick={onClearSearchHistory}
                  data-testid="clear-search-history-btn"
                >
                  {t('search.clearRecentSearches')}
                </button>
              )}
            </div>
            <div className="focal-search-pills" role="list">
              {searchHistory.map((item) => (
                <div key={item} role="listitem" className="focal-search-pill">
                  <button
                    type="button"
                    className="focal-search-pill-text"
                    onClick={() => {
                      onQueryChange(item);
                      onSearch(item, platform);
                    }}
                    data-testid="recent-search-pill"
                  >
                    {item}
                  </button>
                  {onRemoveSearchHistory && (
                    <button
                      type="button"
                      className="focal-search-pill-remove"
                      onClick={() => onRemoveSearchHistory(item)}
                      title={t('search.removeSearchItem')}
                      aria-label={t('search.removeSearchItem')}
                    >
                      <X size={12} strokeWidth={1.9} />
                    </button>
                  )}
                </div>
              ))}
            </div>
          </div>
        )}

        {recentPlayedEntries.length > 0 && (
          <div className="focal-history-block focal-history-wide" data-testid="focal-recent-played">
            <div className="focal-history-head">
              <div className="focal-history-title">
                <Clock size={14} strokeWidth={1.8} />
                <span>{t('search.recentPlayed')}</span>
              </div>
              {onClearHistory && (
                <button
                  type="button"
                  className="btn-ghost focal-clear-btn"
                  onClick={onClearHistory}
                  data-testid="clear-play-history-btn"
                >
                  {t('search.clearRecentPlayed')}
                </button>
              )}
            </div>

            <div className="track-list" role="list">
              {recentPlayedEntries.map(({ track, playCount }) => {
                const isPlaying = currentTrackId === track.id;
                const isSaved = savedIds.has(track.id);
                const safePic = safeRemoteImageUrl(track.picUrl);
                const allowDownload =
                  !isStreamingMode && track.source !== 'ytm' && track.source !== 'local';

                return (
                  <div
                    key={track.id}
                    role="listitem"
                    className={`track-row no-check${isPlaying ? ' playing' : ''}`}
                    onDoubleClick={() => onPlay(track, recentPlayedQueue)}
                    data-testid="history-track-row"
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
                        <Music size={17} strokeWidth={1.6} />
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
                      <span className="quality-tag tabular">
                        {t('search.playCountBadge', { n: playCount })}
                      </span>
                    </div>

                    <div className="track-duration tabular">
                      {track.interval || formatTime(track.durationSecs)}
                    </div>

                    <div className="track-actions">
                      <button
                        type="button"
                        className={`icon-btn${isPlaying ? ' active' : ''}`}
                        onClick={() => onPlay(track, recentPlayedQueue)}
                        title={t('track.play')}
                        aria-label={t('track.play')}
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
                        >
                          <ListPlus size={15} strokeWidth={1.8} />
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
                          onClick={() => onDownload(track)}
                          title={t('track.download')}
                          aria-label={t('track.download')}
                        >
                          <Download size={15} strokeWidth={1.75} />
                        </button>
                      )}
                      <button
                        type="button"
                        className={`icon-btn${isSaved ? ' active' : ''}`}
                        onClick={() => onToggleSave(track)}
                        title={isSaved ? t('track.unsave') : t('track.save')}
                        aria-label={isSaved ? t('track.unsave') : t('track.save')}
                      >
                        <Heart
                          size={15}
                          strokeWidth={1.75}
                          fill={isSaved ? 'currentColor' : 'none'}
                        />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </section>
    );
  }

  return (
    <section aria-label={t('nav.search')}>
      <form className="search-capsule compact" onSubmit={handleSubmit}>
        <Search size={17} strokeWidth={1.8} style={{ color: 'var(--muted)', flexShrink: 0 }} />
        <input
          ref={inputRef}
          type="text"
          className="search-input"
          value={query}
          onChange={(e) => onQueryChange(e.target.value)}
          placeholder={t('search.placeholder')}
          data-testid="search-input"
        />
        <button
          type="submit"
          className="btn-primary"
          style={{ height: 34, padding: '0 16px' }}
          disabled={loading || !query.trim()}
          data-testid="search-submit"
        >
          {loading && <Loader2 size={14} className="spin-icon" />}
          {loading ? t('search.searching') : t('search.button')}
        </button>
      </form>

      <div className="search-toolbar">
        <div className="pill-group" role="tablist" aria-label="Platforms">
          {PLATFORMS.map((p) => (
            <button
              key={p}
              type="button"
              role="tab"
              aria-selected={platform === p}
              className={`filter-pill${platform === p ? ' active' : ''}`}
              onClick={() => handlePlatformClick(p)}
              data-testid={`platform-pill-${p}`}
            >
              {platformLabel(p)}
            </button>
          ))}
        </div>
      </div>

      {!isStreamingMode && selectedTracks.length > 0 && (
        <div className="batch-bar" data-testid="batch-bar">
          <span className="tabular" style={{ fontSize: 13, fontWeight: 600 }}>
            {t('search.selectedCount', { n: selectedTracks.length })}
          </span>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <button
              type="button"
              className="btn-ghost"
              onClick={() => setSelection({ results, ids: new Set() })}
            >
              {t('search.clearSelection')}
            </button>
            {onBatchQueue && (
              <button
                type="button"
                className="btn-secondary"
                style={{ height: 34, padding: '0 14px' }}
                onClick={handleBatchQueue}
                data-testid="batch-queue-btn"
              >
                <ListEnd size={14} strokeWidth={1.85} />
                <span>{t('search.batchQueue')}</span>
              </button>
            )}
            {onAddToPlaylist && (
              <button
                type="button"
                className="btn-secondary"
                style={{ height: 34, padding: '0 14px' }}
                onClick={handleBatchPlaylist}
                data-testid="batch-playlist-btn"
              >
                <FolderPlus size={14} strokeWidth={1.85} />
                <span>{t('search.batchPlaylist')}</span>
              </button>
            )}
            <button
              type="button"
              className="btn-primary"
              style={{ height: 34, padding: '0 16px' }}
              onClick={handleBatchDownload}
              data-testid="batch-download-btn"
            >
              <Download size={14} strokeWidth={1.85} />
              {t('search.batchDownload')}
            </button>
          </div>
        </div>
      )}

      {loading && results.length === 0 ? (
        <div className="empty-stage">
          <Loader2 size={28} strokeWidth={1.75} className="spin-icon" />
          <span>{t('search.searching')}</span>
        </div>
      ) : error && results.length === 0 ? (
        <div className="empty-stage">
          <h2 className="empty-stage-title">{t('search.empty')}</h2>
          <span style={{ fontSize: 13 }}>{error}</span>
        </div>
      ) : results.length === 0 ? (
        <div className="empty-stage">
          <Music size={34} strokeWidth={1.4} />
          <h2 className="empty-stage-title">{t('search.empty')}</h2>
        </div>
      ) : (
        <>
          {loading && (
            <div
              className="search-reloading-bar"
              role="status"
              aria-live="polite"
              data-testid="search-reloading"
            >
              <Loader2 size={14} strokeWidth={2} className="spin-icon" />
              <span>{t('search.searching')}</span>
            </div>
          )}
          <div className={`track-list${loading ? ' is-loading' : ''}`} role="list">
            {results.map((track) => {
              const isSelected = selectedIds.has(track.id);
              const isSaved = savedIds.has(track.id);
              const isPlaying = currentTrackId === track.id;
              const best = bestQuality(track);
              const allowDownload =
                !isStreamingMode && track.source !== 'ytm' && track.source !== 'local';

              return (
                <div
                  key={track.id}
                  role="listitem"
                  className={`track-row${isStreamingMode ? ' no-check' : ''}${
                    isPlaying ? ' playing' : ''
                  }`}
                  onDoubleClick={() => onPlay(track, results)}
                  data-testid="track-row"
                >
                  {!isStreamingMode && (
                    <button
                      type="button"
                      role="checkbox"
                      aria-checked={isSelected}
                      aria-label={track.name}
                      className={`track-check${isSelected ? ' checked' : ''}`}
                      onClick={() => toggleSelect(track.id)}
                      data-testid="track-check"
                    >
                      {isSelected && <Check size={12} strokeWidth={3} />}
                    </button>
                  )}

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
                      onClick={() => onPlay(track, results)}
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
                      className={`icon-btn${isSaved ? ' active' : ''}`}
                      onClick={() => onToggleSave(track)}
                      title={isSaved ? t('track.unsave') : t('track.save')}
                      aria-label={isSaved ? t('track.unsave') : t('track.save')}
                      data-testid="track-save-btn"
                    >
                      <Heart size={15} strokeWidth={1.75} fill={isSaved ? 'currentColor' : 'none'} />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        </>
      )}
    </section>
  );
}
