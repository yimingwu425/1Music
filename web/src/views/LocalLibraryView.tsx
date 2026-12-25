import { useEffect, useMemo, useState } from 'react';
import {
  ArrowLeft,
  AudioWaveform,
  Disc3,
  FolderPlus,
  HardDrive,
  Heart,
  ListEnd,
  ListPlus,
  Loader2,
  Music,
  Play,
  RefreshCw,
  Shuffle,
  User,
} from 'lucide-react';
import { bestQuality, formatTime, qualityLabel, type Track } from '../api/client';
import type { TranslationKey } from '../i18n';

type LocalSubTab = 'tracks' | 'artists' | 'albums';
type LocalSortKey = 'recent' | 'title' | 'artist' | 'duration';

function formatTotalDuration(totalSecs: number): string {
  if (!Number.isFinite(totalSecs) || totalSecs <= 0) return '00:00';
  const rounded = Math.floor(totalSecs);
  const hours = Math.floor(rounded / 3600);
  const mins = Math.floor((rounded % 3600) / 60);
  const secs = rounded % 60;
  if (hours > 0) {
    return `${hours}:${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
  }
  return formatTime(rounded);
}

export interface LocalLibraryViewProps {
  tracks: Track[];
  scanning: boolean;
  currentTrackId: string | null;
  savedIds: Set<string>;
  liquidGlassEnabled?: boolean;
  onRefresh: (forceScan: boolean) => void;
  onPlay: (track: Track, queue: Track[]) => void;
  onShufflePlay?: (tracks: Track[]) => void;
  onPlayNext?: (track: Track) => void;
  onAddToQueue?: (track: Track) => void;
  onAddToPlaylist?: (tracks: Track[]) => void;
  onInspectAudio?: (track: Track) => void;
  onToggleSave: (track: Track) => void;
  onGoSearch: () => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function LocalLibraryView({
  tracks,
  scanning,
  currentTrackId,
  savedIds,
  onRefresh,
  onPlay,
  onShufflePlay,
  onPlayNext,
  onAddToQueue,
  onAddToPlaylist,
  onInspectAudio,
  onToggleSave,
  onGoSearch,
  t,
}: LocalLibraryViewProps) {
  const [filter, setFilter] = useState('');
  const [subTab, setSubTab] = useState<LocalSubTab>('tracks');
  const [sortBy, setSortBy] = useState<LocalSortKey>('recent');
  const [activeGroup, setActiveGroup] = useState<{
    kind: 'artist' | 'album';
    name: string;
  } | null>(null);

  useEffect(() => {
    onRefresh(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const stats = useMemo(() => {
    let lossless = 0;
    let totalDuration = 0;
    for (const tr of tracks) {
      const q = bestQuality(tr);
      if (q === 'flac24bit' || q === 'flac') lossless += 1;
      totalDuration += tr.durationSecs || 0;
    }
    return { total: tracks.length, lossless, totalDuration };
  }, [tracks]);

  const filtered = useMemo(() => {
    const q = filter.trim().toLowerCase();
    return tracks.filter((tr) => {
      if (activeGroup) {
        const key =
          activeGroup.kind === 'artist'
            ? tr.singer || 'Unknown'
            : tr.albumName || 'Unknown';
        if (key !== activeGroup.name) return false;
      }
      if (!q) return true;
      return (
        tr.name.toLowerCase().includes(q) ||
        tr.singer.toLowerCase().includes(q) ||
        tr.albumName.toLowerCase().includes(q)
      );
    });
  }, [tracks, filter, activeGroup]);

  const visible = useMemo(() => {
    if (sortBy === 'recent') return filtered;
    const copy = [...filtered];
    if (sortBy === 'title') {
      copy.sort((a, b) => a.name.localeCompare(b.name));
    } else if (sortBy === 'artist') {
      copy.sort((a, b) => a.singer.localeCompare(b.singer) || a.name.localeCompare(b.name));
    } else if (sortBy === 'duration') {
      copy.sort((a, b) => (b.durationSecs || 0) - (a.durationSecs || 0));
    }
    return copy;
  }, [filtered, sortBy]);

  const groups = useMemo(() => {
    if (subTab === 'tracks' || activeGroup) return [];
    const kind: 'artist' | 'album' = subTab === 'artists' ? 'artist' : 'album';
    const map = new Map<
      string,
      { name: string; count: number; durationSecs: number; coverUrl: string | null }
    >();
    for (const tr of filtered) {
      const key = (kind === 'artist' ? tr.singer : tr.albumName) || 'Unknown';
      const existing = map.get(key);
      if (existing) {
        existing.count += 1;
        existing.durationSecs += tr.durationSecs || 0;
        if (!existing.coverUrl && tr.picUrl) existing.coverUrl = tr.picUrl;
      } else {
        map.set(key, {
          name: key,
          count: 1,
          durationSecs: tr.durationSecs || 0,
          coverUrl: tr.picUrl ?? null,
        });
      }
    }
    return Array.from(map.values()).sort(
      (a, b) => b.count - a.count || a.name.localeCompare(b.name),
    );
  }, [subTab, activeGroup, filtered]);

  return (
    <section aria-label={t('local.title')} data-testid="local-library-view">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t('local.title')}</h1>
          <p className="page-subtitle">{t('local.subtitle')}</p>
        </div>

        <div className="saved-header-actions">
          {tracks.length > 0 && (
            <>
              <button
                type="button"
                className="btn-primary"
                style={{ height: 36, padding: '0 16px' }}
                disabled={visible.length === 0}
                onClick={() => visible[0] && onPlay(visible[0], visible)}
                data-testid="local-play-all"
              >
                <Play size={14} strokeWidth={2} fill="currentColor" />
                <span>{t('local.playAll')}</span>
              </button>
              {onShufflePlay && (
                <button
                  type="button"
                  className="btn-secondary"
                  disabled={visible.length === 0}
                  onClick={() => onShufflePlay(visible)}
                  data-testid="local-shuffle-all"
                >
                  <Shuffle size={14} strokeWidth={1.85} />
                  <span>{t('local.shuffleAll')}</span>
                </button>
              )}
            </>
          )}
          <input
            type="search"
            className="text-input saved-filter-input"
            placeholder={t('local.filterPlaceholder')}
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            data-testid="local-filter-input"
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

      {tracks.length > 0 && (
        <>
          <div className="kpi-strip" data-testid="local-kpi-strip">
            <div>
              <div className="kpi-value tabular" data-testid="local-kpi-tracks">
                {stats.total}
              </div>
              <div className="kpi-label">{t('local.kpiTracks')}</div>
            </div>
            <div>
              <div className="kpi-value tabular" data-testid="local-kpi-lossless">
                {stats.lossless}
              </div>
              <div className="kpi-label">{t('local.kpiLossless')}</div>
            </div>
            <div>
              <div className="kpi-value tabular" data-testid="local-kpi-duration">
                {formatTotalDuration(stats.totalDuration)}
              </div>
              <div className="kpi-label">{t('local.kpiDuration')}</div>
            </div>
          </div>

          <div className="search-toolbar local-workbench-toolbar" style={{ marginTop: 0 }}>
            <div className="local-workbench-left">
              <div className="pill-group" role="tablist" aria-label="Local library browse modes">
                {(['tracks', 'artists', 'albums'] as const).map((modeKey) => {
                  const labelKey: TranslationKey =
                    modeKey === 'tracks'
                      ? 'local.tabTracks'
                      : modeKey === 'artists'
                        ? 'local.tabArtists'
                        : 'local.tabAlbums';
                  const isActive = subTab === modeKey && !activeGroup;
                  return (
                    <button
                      key={modeKey}
                      type="button"
                      role="tab"
                      aria-selected={isActive}
                      className={`filter-pill${isActive ? ' active' : ''}`}
                      onClick={() => {
                        setActiveGroup(null);
                        setSubTab(modeKey);
                      }}
                      data-testid={`local-tab-${modeKey}`}
                    >
                      {t(labelKey)}
                    </button>
                  );
                })}
              </div>

              {activeGroup && (
                <button
                  type="button"
                  className="btn-secondary local-group-back"
                  onClick={() => setActiveGroup(null)}
                  data-testid="local-group-back"
                >
                  <ArrowLeft size={13} strokeWidth={1.9} />
                  <span>
                    {t('local.allGroups')} · {activeGroup.name}
                  </span>
                </button>
              )}
            </div>

            {(subTab === 'tracks' || activeGroup !== null) && (
              <div className="pill-group" role="group" aria-label="Sort local tracks">
                {(['recent', 'title', 'artist', 'duration'] as const).map((key) => {
                  const labelKey: TranslationKey =
                    key === 'recent'
                      ? 'local.sortRecent'
                      : key === 'title'
                        ? 'local.sortTitle'
                        : key === 'artist'
                          ? 'local.sortArtist'
                          : 'local.sortDuration';
                  return (
                    <button
                      key={key}
                      type="button"
                      className={`filter-pill${sortBy === key ? ' active' : ''}`}
                      onClick={() => setSortBy(key)}
                      data-testid={`local-sort-${key}`}
                    >
                      {t(labelKey)}
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        </>
      )}

      {scanning && tracks.length === 0 ? (
        <div className="empty-stage" data-testid="local-scanning-state">
          <Loader2 size={28} strokeWidth={1.8} className="spin-icon" />
          <p>{t('local.scanning')}</p>
        </div>
      ) : visible.length === 0 ? (
        <div className="empty-stage" data-testid="local-empty-state">
          <HardDrive size={36} strokeWidth={1.4} />
          <h2 className="empty-stage-title">
            {tracks.length === 0 ? t('local.emptyTitle') : t('search.empty')}
          </h2>
          {tracks.length === 0 && (
            <button type="button" className="btn-primary" onClick={onGoSearch}>
              {t('local.emptyCta')}
            </button>
          )}
        </div>
      ) : subTab !== 'tracks' && !activeGroup ? (
        <div className="collection-grid" role="list" data-testid="local-groups-grid">
          {groups.map((grp) => (
            <button
              key={grp.name}
              type="button"
              role="listitem"
              className="collection-card"
              onClick={() =>
                setActiveGroup({
                  kind: subTab === 'artists' ? 'artist' : 'album',
                  name: grp.name,
                })
              }
              data-testid="local-group-card"
            >
              <div className="collection-card-shadow">
                <div className="collection-card-art">
                  {grp.coverUrl ? (
                    <img src={grp.coverUrl} alt={grp.name} loading="lazy" />
                  ) : (
                    <div className="collection-card-placeholder">
                      {subTab === 'artists' ? (
                        <User size={30} strokeWidth={1.4} />
                      ) : (
                        <Disc3 size={30} strokeWidth={1.4} />
                      )}
                    </div>
                  )}
                  <span className="collection-play-badge tabular">
                    {t('local.groupTracksCount', { n: grp.count })}
                  </span>
                </div>
              </div>
              <div className="collection-card-title" title={grp.name}>
                {grp.name}
              </div>
              <div className="collection-card-sub tabular">
                {formatTotalDuration(grp.durationSecs)}
              </div>
            </button>
          ))}
        </div>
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
                data-testid="local-track-row"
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
                    className={`icon-btn${isCurrent ? ' active' : ''}`}
                    onClick={() => onPlay(track, visible)}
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
                  {onInspectAudio && (
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => onInspectAudio(track)}
                      title={t('track.inspectAudio')}
                      aria-label={t('track.inspectAudio')}
                      data-testid="track-inspect-btn"
                    >
                      <AudioWaveform size={15} strokeWidth={1.8} />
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
