import { useEffect, useMemo, useState } from 'react';
import {
  Disc3,
  FolderPlus,
  Heart,
  ListEnd,
  ListPlus,
  Loader2,
  LogIn,
  LogOut,
  Music,
  Play,
  RefreshCw,
  Sparkles,
  UserCheck,
} from 'lucide-react';
import {
  api,
  bestQuality,
  formatTime,
  qualityLabel,
  safeRemoteImageUrl,
  type CollectionSummary,
  type StreamingAccountStatus,
  type StreamingLibraryOverview,
  type StreamingPlatform,
  type Track,
} from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from '../components/LiquidGlass';
import { useSharedArtwork } from '../motion/sharedArtworkStore';

interface StreamingLibraryViewProps {
  accounts: StreamingAccountStatus[];
  currentTrackId: string | null;
  savedIds: Set<string>;
  liquidGlassEnabled: boolean;
  onOpenLogin: (platform: StreamingPlatform) => void;
  onLogout: (platform: StreamingPlatform) => Promise<void>;
  onOpenCollection: (collection: CollectionSummary, sharedKey: string) => void;
  onPlay: (track: Track, queue: Track[]) => void;
  onPlayNext?: (track: Track) => void;
  onAddToQueue?: (track: Track) => void;
  onAddToPlaylist?: (tracks: Track[]) => void;
  onToggleSave: (track: Track) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function StreamingLibraryView({
  accounts,
  currentTrackId,
  savedIds,
  liquidGlassEnabled,
  onOpenLogin,
  onLogout,
  onOpenCollection,
  onPlay,
  onPlayNext,
  onAddToQueue,
  onAddToPlaylist,
  onToggleSave,
  t,
}: StreamingLibraryViewProps) {
  const [reloadSeq, setReloadSeq] = useState(0);
  const [loggingOut, setLoggingOut] = useState<StreamingPlatform | null>(null);
  const [playlistPlatform, setPlaylistPlatform] = useState<string>('all');
  const [dailyExpanded, setDailyExpanded] = useState(false);
  const [loaded, setLoaded] = useState<{
    key: string;
    overview: StreamingLibraryOverview | null;
    failed: boolean;
  } | null>(null);
  const { registerAnchor, hiddenKeys } = useSharedArtwork();

  const accountsSig = useMemo(
    () => accounts.map((a) => `${a.platform}:${a.loggedIn ? a.updatedAt : 0}`).join('|'),
    [accounts],
  );
  const anyLoggedIn = useMemo(() => accounts.some((a) => a.loggedIn), [accounts]);
  const requestKey = `${accountsSig}#${reloadSeq}`;

  useEffect(() => {
    if (!anyLoggedIn) return;
    let cancelled = false;
    api
      .streamingLibrary()
      .then((data) => {
        if (!cancelled) {
          setLoaded({ key: requestKey, overview: data, failed: false });
        }
      })
      .catch(() => {
        if (!cancelled) {
          setLoaded({ key: requestKey, overview: null, failed: true });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [anyLoggedIn, requestKey]);

  const isCurrent = loaded?.key === requestKey;
  const loading = anyLoggedIn && !isCurrent;
  const failed = anyLoggedIn && isCurrent && loaded.failed;
  const overview = anyLoggedIn && isCurrent ? loaded.overview : null;
  const playlists = useMemo(() => overview?.playlists ?? [], [overview]);
  const dailySongs = useMemo(() => overview?.dailySongs ?? [], [overview]);

  const playlistPlatforms = useMemo(() => {
    const seen = new Set<string>();
    const list: string[] = [];
    for (const pl of playlists) {
      if (pl.source && !seen.has(pl.source)) {
        seen.add(pl.source);
        list.push(pl.source);
      }
    }
    return list;
  }, [playlists]);

  const activePlaylistPlatform =
    playlistPlatform !== 'all' && playlistPlatforms.includes(playlistPlatform)
      ? playlistPlatform
      : 'all';

  const visiblePlaylists = useMemo(
    () =>
      activePlaylistPlatform === 'all'
        ? playlists
        : playlists.filter((pl) => pl.source === activePlaylistPlatform),
    [activePlaylistPlatform, playlists],
  );

  const visibleDailySongs = dailyExpanded ? dailySongs : dailySongs.slice(0, 15);

  const handleLogout = async (platform: StreamingPlatform) => {
    if (loggingOut) return;
    setLoggingOut(platform);
    try {
      await onLogout(platform);
    } finally {
      setLoggingOut(null);
    }
  };

  return (
    <section aria-label={t('streaming.libraryTitle')} data-testid="streaming-library-view">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t('streaming.libraryTitle')}</h1>
          <p className="page-subtitle">{t('streaming.librarySubtitle')}</p>
        </div>
        {anyLoggedIn && (
          <button
            type="button"
            className="btn-secondary"
            disabled={loading}
            onClick={() => setReloadSeq((n) => n + 1)}
          >
            <RefreshCw size={14} strokeWidth={1.9} className={loading ? 'spin-icon' : undefined} />
            {t('streaming.refresh')}
          </button>
        )}
      </div>

      {/* 3 Official Platform Account Cards: NetEase / QQ Music / YouTube Music */}
      <div className="discover-block">
        <div className="discover-section-head">
          <UserCheck size={16} strokeWidth={1.9} />
          <h2>{t('streaming.accountsTitle')}</h2>
        </div>
        <div className="streaming-account-grid">
          {accounts.map((acc) => {
            const label = t(`streaming.platform.${acc.platform}` as TranslationKey);
            const safeAvatar = safeRemoteImageUrl(acc.avatarUrl);
            return (
              <LiquidGlassSurface
                key={acc.platform}
                enabled={liquidGlassEnabled}
                variant="card"
                interactive={false}
                className={`streaming-account-card streaming-account-${acc.platform}${
                  acc.loggedIn ? ' connected' : ''
                }`}
                data-testid={`streaming-account-${acc.platform}`}
              >
                <div className="streaming-account-head">
                  <div className="streaming-account-avatar">
                    {acc.loggedIn && safeAvatar ? (
                      <img
                        src={safeAvatar}
                        alt={acc.nickname || label}
                        referrerPolicy="no-referrer"
                      />
                    ) : (
                      <span className={`platform-dot platform-dot-${acc.platform}`} />
                    )}
                  </div>
                  <div className="streaming-account-meta">
                    <div className="streaming-account-platform">
                      <span>{label}</span>
                      {acc.platform === 'ytm' && (
                        <span className="ext-badge experimental-badge">
                          {t('streaming.experimental')}
                        </span>
                      )}
                    </div>
                    <div className="streaming-account-user">
                      {acc.loggedIn
                        ? acc.nickname || acc.userId
                        : t('streaming.disconnected')}
                    </div>
                    {acc.loggedIn && acc.extraLabel && (
                      <div className="streaming-account-extra">{acc.extraLabel}</div>
                    )}
                  </div>
                </div>

                <div className="streaming-account-footer">
                  <span className={`streaming-status-pill${acc.loggedIn ? ' ok' : ''}`}>
                    {acc.loggedIn ? t('streaming.connected') : t('streaming.disconnected')}
                  </span>

                  {acc.loggedIn ? (
                    <button
                      type="button"
                      className="btn-ghost streaming-account-btn"
                      disabled={loggingOut === acc.platform}
                      onClick={() => void handleLogout(acc.platform)}
                      data-testid={`streaming-logout-${acc.platform}`}
                    >
                      <LogOut size={13} strokeWidth={1.9} />
                      <span>{t('streaming.signOut')}</span>
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="btn-primary streaming-account-btn"
                      onClick={() => onOpenLogin(acc.platform)}
                      data-testid={`streaming-login-${acc.platform}`}
                    >
                      <LogIn size={13} strokeWidth={1.9} />
                      <span>{t('streaming.signIn')}</span>
                    </button>
                  )}
                </div>
              </LiquidGlassSurface>
            );
          })}
        </div>
      </div>

      {!anyLoggedIn ? (
        <div className="empty-stage">
          <Disc3 size={34} strokeWidth={1.4} />
          <p>{t('streaming.emptyLibrary')}</p>
        </div>
      ) : loading ? (
        <div className="empty-stage">
          <Loader2 size={28} strokeWidth={1.8} className="spin-icon" />
          <p>{t('discover.loading')}</p>
        </div>
      ) : failed || (playlists.length === 0 && dailySongs.length === 0) ? (
        <div className="empty-stage">
          <Disc3 size={34} strokeWidth={1.4} />
          <p>{failed ? t('discover.empty') : t('streaming.emptyLibraryLoaded')}</p>
          <button
            type="button"
            className="btn-secondary"
            onClick={() => setReloadSeq((n) => n + 1)}
          >
            {t('player.retry')}
          </button>
        </div>
      ) : (
        <div className="discover-sections">
          {dailySongs.length > 0 && (
            <div className="discover-block">
              <div className="discover-section-head">
                <Sparkles size={16} strokeWidth={1.9} />
                <h2>{t('streaming.dailyRecommend')}</h2>
              </div>
              <div className="track-list" role="list">
                {visibleDailySongs.map((track) => {
                  const isPlaying = currentTrackId === track.id;
                  const isSaved = savedIds.has(track.id);
                  const best = bestQuality(track);
                  const safePic = safeRemoteImageUrl(track.picUrl);
                  return (
                    <div
                      key={track.id}
                      role="listitem"
                      className={`track-row no-check${isPlaying ? ' playing' : ''}`}
                      onDoubleClick={() => onPlay(track, dailySongs)}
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
                          onClick={() => onPlay(track, dailySongs)}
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
              {dailySongs.length > 15 && (
                <div className="streaming-expand-row">
                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={() => setDailyExpanded((v) => !v)}
                    data-testid="daily-songs-expand-btn"
                  >
                    {dailyExpanded
                      ? t('streaming.showLessSongs')
                      : t('streaming.showMoreSongs', { n: dailySongs.length })}
                  </button>
                </div>
              )}
            </div>
          )}

          {playlists.length > 0 && (
            <div className="discover-block">
              <div className="discover-section-head discover-section-head-split">
                <div className="discover-section-head">
                  <Disc3 size={16} strokeWidth={1.9} />
                  <h2>{t('streaming.myPlaylists')}</h2>
                </div>
                {playlistPlatforms.length > 1 && (
                  <div
                    className="pill-group"
                    role="tablist"
                    aria-label={t('streaming.platformFilterLabel')}
                    data-testid="library-playlist-platform-filters"
                  >
                    <button
                      type="button"
                      role="tab"
                      aria-selected={activePlaylistPlatform === 'all'}
                      className={`filter-pill${activePlaylistPlatform === 'all' ? ' active' : ''}`}
                      onClick={() => setPlaylistPlatform('all')}
                    >
                      {t('search.allPlatforms')}
                    </button>
                    {playlistPlatforms.map((plat) => (
                      <button
                        key={plat}
                        type="button"
                        role="tab"
                        aria-selected={activePlaylistPlatform === plat}
                        className={`filter-pill${activePlaylistPlatform === plat ? ' active' : ''}`}
                        onClick={() => setPlaylistPlatform(plat)}
                      >
                        {t(`search.platform.${plat}` as TranslationKey)}
                      </button>
                    ))}
                  </div>
                )}
              </div>
              <div className="collection-grid">
                {visiblePlaylists.map((item) => {
                  const sharedKey = `library-${item.source}-${item.id}`;
                  const hidden = hiddenKeys.has(sharedKey);
                  const safeCover = safeRemoteImageUrl(item.coverUrl);
                  return (
                    <button
                      key={sharedKey}
                      type="button"
                      className="collection-card"
                      onClick={() => onOpenCollection(item, sharedKey)}
                    >
                      <div className="collection-card-shadow">
                        <div
                          ref={(el) => registerAnchor(sharedKey, el)}
                          className="collection-card-art"
                          style={{ opacity: hidden ? 0 : 1 }}
                        >
                          {safeCover ? (
                            <img
                              src={safeCover}
                              alt={item.title}
                              loading="lazy"
                              referrerPolicy="no-referrer"
                            />
                          ) : (
                            <div className="collection-card-placeholder">
                              <Music size={30} strokeWidth={1.4} />
                            </div>
                          )}
                          <span className="collection-play-badge">
                            {t(`search.platform.${item.source}` as TranslationKey)}
                          </span>
                        </div>
                      </div>
                      <div className="collection-card-title" title={item.title}>
                        {item.title}
                      </div>
                      <div className="collection-card-sub" title={item.subtitle}>
                        {item.subtitle}
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>
          )}
        </div>
      )}
    </section>
  );
}
