import { useEffect, useRef, useState, type ChangeEvent, type FormEvent } from 'react';
import {
  ArrowDown,
  ArrowLeft,
  ArrowUp,
  Check,
  Download,
  Edit3,
  FileDown,
  Heart,
  ListEnd,
  ListMusic,
  ListPlus,
  Loader2,
  Music,
  Play,
  Plus,
  Shuffle,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import {
  api,
  bestQuality,
  canDownloadTrack,
  formatTime,
  qualityLabel,
  safeRemoteImageUrl,
  type AppMode,
  type Track,
  type UserPlaylistDetail,
  type UserPlaylistSummary,
} from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from '../components/LiquidGlass';

export interface PlaylistsViewProps {
  mode: AppMode;
  playlists: UserPlaylistSummary[];
  currentTrackId: string | null;
  savedIds: Set<string>;
  liquidGlassEnabled: boolean;
  onCreatePlaylist: (name: string) => Promise<UserPlaylistDetail | null>;
  onRenamePlaylist: (id: string, name: string) => Promise<UserPlaylistDetail | null>;
  onDeletePlaylist: (id: string) => Promise<boolean>;
  onReorderTrack: (
    id: string,
    fromIndex: number,
    toIndex: number,
  ) => Promise<UserPlaylistDetail | null>;
  onRemoveTrack: (id: string, index: number) => Promise<UserPlaylistDetail | null>;
  onExportPlaylist: (id: string, format: 'm3u8' | 'json') => Promise<void>;
  onImportPlaylist: (filename: string, content: string) => Promise<UserPlaylistDetail | null>;
  onPlay: (track: Track, queue: Track[]) => void;
  onShufflePlay: (tracks: Track[]) => void;
  onPlayNext: (track: Track) => void;
  onAddToQueue: (tracks: Track[]) => void;
  onDownload: (tracks: Track[]) => void;
  onToggleSave: (track: Track) => void;
  onGoSearch: () => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function PlaylistsView({
  mode,
  playlists,
  currentTrackId,
  savedIds,
  liquidGlassEnabled,
  onCreatePlaylist,
  onRenamePlaylist,
  onDeletePlaylist,
  onReorderTrack,
  onRemoveTrack,
  onExportPlaylist,
  onImportPlaylist,
  onPlay,
  onShufflePlay,
  onPlayNext,
  onAddToQueue,
  onDownload,
  onToggleSave,
  onGoSearch,
  t,
}: PlaylistsViewProps) {
  const [creating, setCreating] = useState(false);
  const [newName, setNewName] = useState('');
  const [activeId, setActiveId] = useState<string | null>(null);
  const [detail, setDetail] = useState<UserPlaylistDetail | null>(null);
  const [renaming, setRenaming] = useState(false);
  const [renameText, setRenameText] = useState('');
  const fileInputRef = useRef<HTMLInputElement>(null);

  const activePlaylistStamp = playlists.find((p) => p.id === activeId)?.updatedAt ?? 0;

  useEffect(() => {
    if (!activeId) return;
    let cancelled = false;
    api
      .getPlaylist(activeId)
      .then((res) => {
        if (!cancelled) {
          setDetail(res);
          setRenameText(res.summary.name);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setActiveId(null);
          setDetail(null);
          setRenaming(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [activeId, activePlaylistStamp]);

  const activeDetail = activeId && detail?.summary.id === activeId ? detail : null;
  const detailLoading = Boolean(activeId && !activeDetail);

  const handleCreateSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = newName.trim();
    if (!trimmed) return;
    const created = await onCreatePlaylist(trimmed);
    if (created) {
      setNewName('');
      setCreating(false);
      setDetail(created);
      setRenaming(false);
      setActiveId(created.summary.id);
    }
  };

  const handleImportFile = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    const content = await file.text();
    const imported = await onImportPlaylist(file.name, content);
    if (imported) {
      setDetail(imported);
      setRenaming(false);
      setActiveId(imported.summary.id);
    }
  };

  const handleRenameSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!activeDetail) return;
    const trimmed = renameText.trim();
    if (!trimmed) return;
    const updated = await onRenamePlaylist(activeDetail.summary.id, trimmed);
    if (updated) {
      setDetail(updated);
      setRenaming(false);
    }
  };

  const handleDeleteActive = async () => {
    if (!activeDetail) return;
    const ok = await onDeletePlaylist(activeDetail.summary.id);
    if (ok) {
      setActiveId(null);
      setDetail(null);
      setRenaming(false);
    }
  };

  if (activeId) {
    const tracks = activeDetail?.tracks ?? [];
    const summary = activeDetail?.summary;
    const cover = safeRemoteImageUrl(summary?.coverUrl);
    const downloadable = tracks.filter((tr) => canDownloadTrack(tr, mode));

    return (
      <section
        aria-label={summary?.name ?? t('playlists.title')}
        className="collection-detail-view"
        data-testid="playlist-detail-view"
      >
        <div className="collection-detail-top playlist-detail-top">
          <button
            type="button"
            className="btn-secondary"
            onClick={() => {
              setActiveId(null);
              setRenaming(false);
            }}
            data-testid="playlist-back-btn"
          >
            <ArrowLeft size={15} strokeWidth={1.9} />
            <span>{t('playlists.back')}</span>
          </button>

          {summary && (
            <div className="playlist-top-utilities">
              <button
                type="button"
                className="btn-ghost"
                onClick={() => void onExportPlaylist(summary.id, 'm3u8')}
                data-testid="playlist-export-m3u8"
              >
                <FileDown size={14} strokeWidth={1.8} />
                <span>{t('playlists.exportM3u8')}</span>
              </button>
              <button
                type="button"
                className="btn-ghost"
                onClick={() => void onExportPlaylist(summary.id, 'json')}
                data-testid="playlist-export-json"
              >
                <FileDown size={14} strokeWidth={1.8} />
                <span>{t('playlists.exportJson')}</span>
              </button>
              <button
                type="button"
                className="btn-ghost restrained-danger"
                onClick={() => void handleDeleteActive()}
                data-testid="playlist-delete-btn"
              >
                <Trash2 size={14} strokeWidth={1.8} />
                <span>{t('playlists.deleteBtn')}</span>
              </button>
            </div>
          )}
        </div>

        {detailLoading && !detail ? (
          <div className="empty-stage">
            <Loader2 size={24} strokeWidth={1.8} className="spin-icon" />
          </div>
        ) : summary ? (
          <>
            <LiquidGlassSurface
              enabled={liquidGlassEnabled}
              variant="card"
              interactive={false}
              className="collection-hero"
            >
              <div className="collection-hero-shadow">
                <div className="collection-hero-art">
                  {cover ? (
                    <img src={cover} alt={summary.name} referrerPolicy="no-referrer" />
                  ) : (
                    <div className="collection-card-placeholder">
                      <ListMusic size={48} strokeWidth={1.3} />
                    </div>
                  )}
                </div>
              </div>

              <div className="collection-hero-info">
                <span className="featured-kicker tabular">
                  {t('playlists.trackCount', { n: summary.trackCount })}
                  {summary.totalDurationSecs > 0
                    ? ` · ${formatTime(summary.totalDurationSecs)}`
                    : ''}
                </span>

                {renaming ? (
                  <form
                    className="playlist-rename-form"
                    onSubmit={(e) => void handleRenameSubmit(e)}
                  >
                    <input
                      type="text"
                      className="text-input"
                      value={renameText}
                      onChange={(e) => setRenameText(e.target.value)}
                      autoFocus
                      data-testid="playlist-rename-input"
                    />
                    <button
                      type="submit"
                      className="btn-primary"
                      style={{ height: 34, padding: '0 14px' }}
                      disabled={!renameText.trim()}
                      data-testid="playlist-rename-save"
                    >
                      <Check size={14} strokeWidth={2} />
                      <span>{t('playlists.renameSave')}</span>
                    </button>
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => {
                        setRenaming(false);
                        setRenameText(summary.name);
                      }}
                      aria-label={t('common.cancel')}
                    >
                      <X size={15} strokeWidth={1.85} />
                    </button>
                  </form>
                ) : (
                  <div className="playlist-title-row">
                    <h1 className="collection-hero-title">{summary.name}</h1>
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => {
                        setRenameText(summary.name);
                        setRenaming(true);
                      }}
                      title={t('playlists.rename')}
                      aria-label={t('playlists.rename')}
                      data-testid="playlist-rename-btn"
                    >
                      <Edit3 size={15} strokeWidth={1.8} />
                    </button>
                  </div>
                )}

                <div className="collection-hero-actions">
                  <button
                    type="button"
                    className="btn-primary"
                    disabled={tracks.length === 0}
                    onClick={() => tracks[0] && onPlay(tracks[0], tracks)}
                    data-testid="playlist-play-all"
                  >
                    <Play size={15} strokeWidth={2} fill="currentColor" />
                    <span>{t('playlists.playAll')}</span>
                  </button>
                  <button
                    type="button"
                    className="btn-secondary"
                    disabled={tracks.length === 0}
                    onClick={() => onShufflePlay(tracks)}
                    data-testid="playlist-shuffle-all"
                  >
                    <Shuffle size={14} strokeWidth={1.85} />
                    <span>{t('playlists.shuffleAll')}</span>
                  </button>
                  <button
                    type="button"
                    className="btn-secondary"
                    disabled={tracks.length === 0}
                    onClick={() => onAddToQueue(tracks)}
                    data-testid="playlist-enqueue-all"
                  >
                    <ListEnd size={15} strokeWidth={1.85} />
                    <span>{t('playlists.enqueueAll')}</span>
                  </button>
                  {downloadable.length > 0 && (
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() => onDownload(downloadable)}
                      data-testid="playlist-download-all"
                    >
                      <Download size={14} strokeWidth={1.85} />
                      <span>{t('playlists.downloadAll')}</span>
                    </button>
                  )}
                </div>
              </div>
            </LiquidGlassSurface>

            {tracks.length === 0 ? (
              <div className="empty-stage">
                <Music size={34} strokeWidth={1.4} />
                <h2 className="empty-stage-title">{t('playlists.emptyTracks')}</h2>
                <button type="button" className="btn-primary" onClick={onGoSearch}>
                  {t('playlists.emptyTracksCta')}
                </button>
              </div>
            ) : (
              <div className="track-list" role="list">
                {tracks.map((track, idx) => {
                  const isCurrent = track.id === currentTrackId;
                  const isSaved = savedIds.has(track.id);
                  const q = bestQuality(track);
                  const safePic = safeRemoteImageUrl(track.picUrl);
                  const allowDownload = canDownloadTrack(track, mode);

                  return (
                    <div
                      key={`${track.id}-${idx}`}
                      role="listitem"
                      className={`track-row no-check${isCurrent ? ' playing' : ''}`}
                      onDoubleClick={() => onPlay(track, tracks)}
                      data-testid="playlist-track-row"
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
                          <Play size={15} strokeWidth={1.9} />
                        </button>
                        <button
                          type="button"
                          className="icon-btn"
                          onClick={() => onPlayNext(track)}
                          title={t('track.playNext')}
                          aria-label={t('track.playNext')}
                        >
                          <ListPlus size={15} strokeWidth={1.8} />
                        </button>
                        {allowDownload && (
                          <button
                            type="button"
                            className="icon-btn"
                            onClick={() => onDownload([track])}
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
                        <button
                          type="button"
                          className="icon-btn"
                          disabled={idx === 0}
                          onClick={() =>
                            void onReorderTrack(summary.id, idx, idx - 1).then(
                              (res) => res && setDetail(res),
                            )
                          }
                          title={t('queue.moveUp')}
                          aria-label={t('queue.moveUp')}
                        >
                          <ArrowUp size={14} strokeWidth={1.8} />
                        </button>
                        <button
                          type="button"
                          className="icon-btn"
                          disabled={idx >= tracks.length - 1}
                          onClick={() =>
                            void onReorderTrack(summary.id, idx, idx + 1).then(
                              (res) => res && setDetail(res),
                            )
                          }
                          title={t('queue.moveDown')}
                          aria-label={t('queue.moveDown')}
                        >
                          <ArrowDown size={14} strokeWidth={1.8} />
                        </button>
                        <button
                          type="button"
                          className="icon-btn restrained-danger"
                          onClick={() =>
                            void onRemoveTrack(summary.id, idx).then(
                              (res) => res && setDetail(res),
                            )
                          }
                          title={t('playlists.removeTrack')}
                          aria-label={t('playlists.removeTrack')}
                        >
                          <X size={15} strokeWidth={1.85} />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </>
        ) : null}
      </section>
    );
  }

  return (
    <section aria-label={t('playlists.title')} data-testid="playlists-view">
      <div className="page-header">
        <h1 className="page-title">{t('playlists.title')}</h1>

        <div className="saved-header-actions">
          <input
            ref={fileInputRef}
            type="file"
            accept=".m3u,.m3u8,.json"
            hidden
            onChange={(e) => void handleImportFile(e)}
            data-testid="playlists-import-input"
          />
          <button
            type="button"
            className="btn-secondary"
            onClick={() => fileInputRef.current?.click()}
            data-testid="playlists-import-btn"
          >
            <Upload size={14} strokeWidth={1.85} />
            <span>{t('playlists.importBtn')}</span>
          </button>
          <button
            type="button"
            className="btn-primary"
            style={{ height: 36, padding: '0 16px' }}
            onClick={() => setCreating((v) => !v)}
            data-testid="playlists-new-btn"
          >
            <Plus size={15} strokeWidth={2} />
            <span>{t('playlists.newBtn')}</span>
          </button>
        </div>
      </div>

      {creating && (
        <form
          className="playlist-inline-create"
          onSubmit={(e) => void handleCreateSubmit(e)}
          data-testid="playlist-create-form"
        >
          <input
            type="text"
            className="text-input"
            style={{ flex: 1, maxWidth: 340 }}
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            placeholder={t('playlists.createPlaceholder')}
            autoFocus
            data-testid="playlist-create-input"
          />
          <button
            type="submit"
            className="btn-primary"
            style={{ height: 36, padding: '0 16px' }}
            disabled={!newName.trim()}
            data-testid="playlist-create-confirm"
          >
            {t('playlists.createConfirm')}
          </button>
          <button
            type="button"
            className="btn-ghost"
            onClick={() => {
              setCreating(false);
              setNewName('');
            }}
          >
            {t('common.cancel')}
          </button>
        </form>
      )}

      {playlists.length === 0 ? (
        <div className="empty-stage" data-testid="playlists-empty">
          <ListMusic size={36} strokeWidth={1.4} />
          <h2 className="empty-stage-title">{t('playlists.emptyTitle')}</h2>
          {!creating && (
            <button
              type="button"
              className="btn-primary"
              onClick={() => setCreating(true)}
              data-testid="playlists-empty-cta"
            >
              {t('playlists.emptyCta')}
            </button>
          )}
        </div>
      ) : (
        <div className="collection-grid" role="list" data-testid="playlists-grid">
          {playlists.map((pl) => {
            const safeCover = safeRemoteImageUrl(pl.coverUrl);
            return (
              <button
                key={pl.id}
                type="button"
                role="listitem"
                className="collection-card"
                onClick={() => setActiveId(pl.id)}
                data-testid={`playlist-card-${pl.id}`}
              >
                <div className="collection-card-shadow">
                  <div className="collection-card-art">
                    {safeCover ? (
                      <img
                        src={safeCover}
                        alt={pl.name}
                        loading="lazy"
                        referrerPolicy="no-referrer"
                      />
                    ) : (
                      <div className="collection-card-placeholder">
                        <ListMusic size={30} strokeWidth={1.4} />
                      </div>
                    )}
                    <span className="collection-play-badge tabular">
                      {t('playlists.trackCount', { n: pl.trackCount })}
                    </span>
                  </div>
                </div>
                <div className="collection-card-title" title={pl.name}>
                  {pl.name}
                </div>
                <div className="collection-card-sub tabular">
                  {pl.totalDurationSecs > 0
                    ? formatTime(pl.totalDurationSecs)
                    : t('playlists.trackCount', { n: pl.trackCount })}
                </div>
              </button>
            );
          })}
        </div>
      )}
    </section>
  );
}
