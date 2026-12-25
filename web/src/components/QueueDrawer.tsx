import { useEffect, useState, type DragEvent, type FormEvent, type KeyboardEvent } from 'react';
import {
  ArrowDown,
  ArrowUp,
  BookmarkPlus,
  Check,
  GripVertical,
  ListMusic,
  Music,
  Play,
  Trash2,
  X,
} from 'lucide-react';
import { formatTime, safeRemoteImageUrl, type Track } from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from './LiquidGlass';

export interface QueueDrawerProps {
  open: boolean;
  tracks: Track[];
  queueIndex: number;
  currentTrack: Track | null;
  isPlaying: boolean;
  liquidGlassEnabled: boolean;
  reduceMotion: boolean;
  onClose: () => void;
  onJump: (index: number) => void;
  onReorder: (fromIndex: number, toIndex: number) => void;
  onRemove: (index: number) => void;
  onClear: () => void;
  onSaveAsPlaylist?: (name: string, tracks: Track[]) => Promise<boolean> | void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function QueueDrawer({
  open,
  tracks,
  queueIndex,
  currentTrack,
  isPlaying,
  liquidGlassEnabled,
  reduceMotion,
  onClose,
  onJump,
  onReorder,
  onRemove,
  onClear,
  onSaveAsPlaylist,
  t,
}: QueueDrawerProps) {
  const [dragFromIndex, setDragFromIndex] = useState<number | null>(null);
  const [dragOverIndex, setDragOverIndex] = useState<number | null>(null);
  const [savingPlaylist, setSavingPlaylist] = useState(false);
  const [playlistName, setPlaylistName] = useState('');

  // Capture-phase Escape handler ensures QueueDrawer closes BEFORE PlayDetailView when stacked
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: globalThis.KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        if (savingPlaylist) {
          setSavingPlaylist(false);
        } else {
          onClose();
        }
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [open, onClose, savingPlaylist]);

  if (!open) return null;

  // Only treat queue[queueIndex] as "Now Playing" when the player actually has an active track
  const hasValidCurrent =
    currentTrack !== null &&
    tracks.length > 0 &&
    queueIndex >= 0 &&
    queueIndex < tracks.length;
  const nowPlayingTrack = hasValidCurrent ? tracks[queueIndex] : currentTrack;

  const upNextEntries = tracks
    .map((track, idx) => ({ track, idx }))
    .filter(({ idx }) => (hasValidCurrent ? idx > queueIndex : true));

  const earlierEntries = hasValidCurrent
    ? tracks.map((track, idx) => ({ track, idx })).filter(({ idx }) => idx < queueIndex)
    : [];

  const canClear = tracks.length > (hasValidCurrent ? 1 : 0);

  const handleDragStart = (e: DragEvent<HTMLDivElement>, idx: number) => {
    setDragFromIndex(idx);
    e.dataTransfer.effectAllowed = 'move';
    e.dataTransfer.setData('text/plain', String(idx));
  };

  const handleDragOver = (e: DragEvent<HTMLDivElement>, idx: number) => {
    e.preventDefault();
    e.dataTransfer.dropEffect = 'move';
    if (dragOverIndex !== idx) {
      setDragOverIndex(idx);
    }
  };

  const handleDrop = (e: DragEvent<HTMLDivElement>, targetIdx: number) => {
    e.preventDefault();
    const raw = e.dataTransfer.getData('text/plain');
    const sourceIdx = dragFromIndex ?? (raw !== '' ? Number(raw) : NaN);
    setDragFromIndex(null);
    setDragOverIndex(null);
    if (Number.isInteger(sourceIdx) && sourceIdx !== targetIdx) {
      onReorder(sourceIdx, targetIdx);
    }
  };

  const handleDragEnd = () => {
    setDragFromIndex(null);
    setDragOverIndex(null);
  };

  const handleRowKeyDown = (
    e: KeyboardEvent<HTMLDivElement>,
    idx: number,
    minIdx: number,
    maxIdx: number,
  ) => {
    if (e.altKey && e.key === 'ArrowUp' && idx > minIdx) {
      e.preventDefault();
      onReorder(idx, idx - 1);
    } else if (e.altKey && e.key === 'ArrowDown' && idx < maxIdx) {
      e.preventDefault();
      onReorder(idx, idx + 1);
    } else if (e.key === 'Enter' || e.key === ' ') {
      if ((e.target as HTMLElement)?.tagName === 'BUTTON') return;
      e.preventDefault();
      onJump(idx);
    }
  };

  const handleSubmitSavePlaylist = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = playlistName.trim();
    if (!trimmed || !onSaveAsPlaylist || tracks.length === 0) return;
    const ok = await onSaveAsPlaylist(trimmed, tracks);
    if (ok !== false) {
      setPlaylistName('');
      setSavingPlaylist(false);
    }
  };

  const renderQueueRow = (
    track: Track,
    idx: number,
    minReorderIdx: number,
    maxReorderIdx: number,
    canReorder: boolean,
  ) => {
    const safePic = safeRemoteImageUrl(track.picUrl);
    const isDragging = dragFromIndex === idx;
    const isDragOver = dragOverIndex === idx && dragFromIndex !== null && dragFromIndex !== idx;

    return (
      <div
        key={`${track.id}-${idx}`}
        role="listitem"
        tabIndex={0}
        draggable={canReorder}
        onDragStart={canReorder ? (e) => handleDragStart(e, idx) : undefined}
        onDragOver={canReorder ? (e) => handleDragOver(e, idx) : undefined}
        onDragLeave={() => {
          if (dragOverIndex === idx) setDragOverIndex(null);
        }}
        onDrop={canReorder ? (e) => handleDrop(e, idx) : undefined}
        onDragEnd={canReorder ? handleDragEnd : undefined}
        onKeyDown={(e) => handleRowKeyDown(e, idx, minReorderIdx, maxReorderIdx)}
        onClick={() => onJump(idx)}
        className={`queue-item${isDragging ? ' dragging' : ''}${isDragOver ? ' drag-over' : ''}`}
        data-testid={`queue-item-${idx}`}
      >
        {canReorder && (
          <span className="queue-drag-handle" aria-hidden="true">
            <GripVertical size={14} strokeWidth={1.75} />
          </span>
        )}

        <div className="queue-item-cover">
          {safePic ? (
            <img src={safePic} alt={track.name} loading="lazy" referrerPolicy="no-referrer" />
          ) : (
            <Music size={14} strokeWidth={1.65} />
          )}
        </div>

        <div className="queue-item-meta">
          <div className="queue-item-title" title={track.name}>
            {track.name}
          </div>
          <div className="queue-item-sub" title={track.singer}>
            {track.singer}
          </div>
        </div>

        <span className="queue-item-duration tabular">
          {track.interval || formatTime(track.durationSecs)}
        </span>

        <div className="queue-item-actions" onClick={(e) => e.stopPropagation()}>
          {canReorder && (
            <>
              <button
                type="button"
                className="icon-btn queue-action-btn"
                disabled={idx <= minReorderIdx}
                onClick={() => onReorder(idx, idx - 1)}
                title={t('queue.moveUp')}
                aria-label={t('queue.moveUp')}
                data-testid={`queue-move-up-${idx}`}
              >
                <ArrowUp size={13} strokeWidth={1.8} />
              </button>
              <button
                type="button"
                className="icon-btn queue-action-btn"
                disabled={idx >= maxReorderIdx}
                onClick={() => onReorder(idx, idx + 1)}
                title={t('queue.moveDown')}
                aria-label={t('queue.moveDown')}
                data-testid={`queue-move-down-${idx}`}
              >
                <ArrowDown size={13} strokeWidth={1.8} />
              </button>
            </>
          )}
          <button
            type="button"
            className="icon-btn queue-action-btn danger"
            onClick={() => onRemove(idx)}
            title={t('queue.remove')}
            aria-label={t('queue.remove')}
            data-testid={`queue-remove-${idx}`}
          >
            <X size={13} strokeWidth={1.85} />
          </button>
        </div>
      </div>
    );
  };

  const nowPlayingPic = safeRemoteImageUrl(nowPlayingTrack?.picUrl);
  const upNextMinIdx = upNextEntries.length > 0 ? upNextEntries[0].idx : 0;
  const upNextMaxIdx =
    upNextEntries.length > 0 ? upNextEntries[upNextEntries.length - 1].idx : 0;

  return (
    <div
      className={`queue-drawer-layer${reduceMotion ? ' reduce-motion' : ''}`}
      data-testid="queue-drawer-layer"
    >
      <div
        className="queue-drawer-backdrop"
        onClick={(e) => {
          e.stopPropagation();
          onClose();
        }}
        data-testid="queue-drawer-backdrop"
      />

      <LiquidGlassSurface
        enabled={liquidGlassEnabled}
        variant="card"
        interactive={false}
        role="dialog"
        aria-modal="true"
        aria-label={t('queue.title')}
        className={`queue-drawer${reduceMotion ? ' reduce-motion' : ''}`}
        data-testid="queue-drawer"
      >
        <div className="queue-drawer-header">
          <div className="queue-drawer-title-group">
            <ListMusic size={17} strokeWidth={1.75} />
            <h2 className="queue-drawer-title">{t('queue.title')}</h2>
            {tracks.length > 0 && (
              <span className="queue-count-pill tabular">
                {t('queue.trackCount', { n: tracks.length })}
              </span>
            )}
          </div>

          <div className="queue-drawer-header-actions">
            {onSaveAsPlaylist && tracks.length > 0 && (
              <button
                type="button"
                className={`btn-ghost queue-clear-btn${savingPlaylist ? ' active' : ''}`}
                onClick={() => setSavingPlaylist((v) => !v)}
                title={t('queue.saveAsPlaylist')}
                data-testid="queue-save-playlist-btn"
              >
                <BookmarkPlus size={13} strokeWidth={1.8} />
                <span>{t('queue.saveAsPlaylist')}</span>
              </button>
            )}
            <button
              type="button"
              className="btn-ghost queue-clear-btn"
              disabled={!canClear}
              onClick={onClear}
              data-testid="queue-clear-btn"
            >
              <Trash2 size={13} strokeWidth={1.8} />
              <span>{t('queue.clearUpNext')}</span>
            </button>
            <button
              type="button"
              className="icon-btn"
              style={{ width: 28, height: 28 }}
              onClick={onClose}
              title={t('common.close')}
              aria-label={t('common.close')}
              data-testid="queue-close-btn"
            >
              <X size={16} strokeWidth={1.85} />
            </button>
          </div>
        </div>

        {savingPlaylist && onSaveAsPlaylist && (
          <form className="queue-save-form" onSubmit={(e) => void handleSubmitSavePlaylist(e)}>
            <input
              type="text"
              className="text-input queue-save-input"
              value={playlistName}
              onChange={(e) => setPlaylistName(e.target.value)}
              placeholder={t('playlists.createPlaceholder')}
              autoFocus
              data-testid="queue-save-playlist-input"
            />
            <button
              type="submit"
              className="btn-primary queue-save-confirm"
              disabled={!playlistName.trim()}
              data-testid="queue-save-playlist-confirm"
            >
              <Check size={13} strokeWidth={2} />
              <span>{t('playlists.createConfirm')}</span>
            </button>
          </form>
        )}

        <div className="queue-drawer-body">
          {tracks.length === 0 && !nowPlayingTrack ? (
            <div className="queue-empty-state" data-testid="queue-empty">
              <ListMusic size={30} strokeWidth={1.4} />
              <p>{t('queue.empty')}</p>
            </div>
          ) : (
            <>
              {nowPlayingTrack && (
                <div className="queue-section">
                  <div className="queue-section-label">{t('queue.nowPlaying')}</div>
                  <div
                    className={`queue-now-playing${isPlaying ? ' playing' : ''}`}
                    data-testid="queue-now-playing"
                  >
                    <div className="queue-item-cover">
                      {nowPlayingPic ? (
                        <img
                          src={nowPlayingPic}
                          alt={nowPlayingTrack.name}
                          referrerPolicy="no-referrer"
                        />
                      ) : (
                        <Music size={15} strokeWidth={1.65} />
                      )}
                    </div>
                    <div className="queue-item-meta">
                      <div className="queue-item-title" title={nowPlayingTrack.name}>
                        {nowPlayingTrack.name}
                      </div>
                      <div className="queue-item-sub" title={nowPlayingTrack.singer}>
                        {nowPlayingTrack.singer}
                      </div>
                    </div>
                    <span className="queue-item-duration tabular">
                      {nowPlayingTrack.interval || formatTime(nowPlayingTrack.durationSecs)}
                    </span>
                  </div>
                </div>
              )}

              <div className="queue-section">
                <div className="queue-section-label">
                  <span>{t('queue.upNext')}</span>
                  {upNextEntries.length > 0 && (
                    <span className="queue-section-count tabular">{upNextEntries.length}</span>
                  )}
                  {!nowPlayingTrack && upNextEntries.length > 0 && (
                    <button
                      type="button"
                      className="btn-ghost queue-play-first-btn"
                      onClick={() => onJump(upNextEntries[0].idx)}
                      data-testid="queue-play-first-btn"
                    >
                      <Play size={12} strokeWidth={1.85} />
                      <span>{t('track.play')}</span>
                    </button>
                  )}
                </div>

                {upNextEntries.length === 0 ? (
                  <p className="queue-up-next-empty">{t('queue.upNextEmpty')}</p>
                ) : (
                  <div className="queue-list" role="list" data-testid="queue-up-next-list">
                    {upNextEntries.map(({ track, idx }) =>
                      renderQueueRow(track, idx, upNextMinIdx, upNextMaxIdx, true),
                    )}
                  </div>
                )}
              </div>

              {earlierEntries.length > 0 && (
                <div className="queue-section">
                  <div className="queue-section-label">
                    <span>{t('queue.earlier')}</span>
                    <span className="queue-section-count tabular">{earlierEntries.length}</span>
                  </div>
                  <div className="queue-list" role="list" data-testid="queue-earlier-list">
                    {earlierEntries.map(({ track, idx }) =>
                      renderQueueRow(track, idx, 0, earlierEntries.length - 1, true),
                    )}
                  </div>
                </div>
              )}
            </>
          )}
        </div>
      </LiquidGlassSurface>
    </div>
  );
}
