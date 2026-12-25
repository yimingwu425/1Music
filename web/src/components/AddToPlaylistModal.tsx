import { useEffect, useState, type FormEvent } from 'react';
import { FolderPlus, ListMusic, Music, Plus, X } from 'lucide-react';
import { safeRemoteImageUrl, type Track, type UserPlaylistSummary } from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from './LiquidGlass';

export interface AddToPlaylistModalProps {
  tracks: Track[];
  playlists: UserPlaylistSummary[];
  liquidGlassEnabled: boolean;
  onClose: () => void;
  onAddToExisting: (playlistId: string, tracks: Track[]) => Promise<void>;
  onCreateAndAdd: (name: string, tracks: Track[]) => Promise<void>;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function AddToPlaylistModal({
  tracks,
  playlists,
  liquidGlassEnabled,
  onClose,
  onAddToExisting,
  onCreateAndAdd,
  t,
}: AddToPlaylistModalProps) {
  const [newName, setNewName] = useState('');
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [onClose]);

  const handleCreate = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = newName.trim();
    if (!trimmed || busy) return;
    setBusy(true);
    try {
      await onCreateAndAdd(trimmed, tracks);
      onClose();
    } finally {
      setBusy(false);
    }
  };

  const handlePick = async (playlistId: string) => {
    if (busy) return;
    setBusy(true);
    try {
      await onAddToExisting(playlistId, tracks);
      onClose();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      className="streaming-modal-backdrop"
      onClick={onClose}
      data-testid="add-to-playlist-backdrop"
    >
      <LiquidGlassSurface
        enabled={liquidGlassEnabled}
        variant="card"
        interactive={false}
        role="dialog"
        aria-modal="true"
        aria-label={t('playlistModal.title')}
        className="streaming-modal-card workbench-modal-card"
        onClick={(e) => e.stopPropagation()}
        data-testid="add-to-playlist-modal"
      >
        <div className="streaming-modal-head">
          <div className="streaming-modal-title-row">
            <FolderPlus size={18} strokeWidth={1.75} />
            <h2>{t('playlistModal.title')}</h2>
            <span className="queue-count-pill tabular">
              {t('playlists.trackCount', { n: tracks.length })}
            </span>
          </div>
          <button
            type="button"
            className="icon-btn"
            style={{ width: 28, height: 28 }}
            onClick={onClose}
            aria-label={t('common.close')}
          >
            <X size={16} strokeWidth={1.85} />
          </button>
        </div>

        <form className="playlist-modal-create-row" onSubmit={(e) => void handleCreate(e)}>
          <input
            type="text"
            className="text-input"
            style={{ flex: 1 }}
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            placeholder={t('playlistModal.newPlaceholder')}
            autoFocus
            data-testid="playlist-modal-new-input"
          />
          <button
            type="submit"
            className="btn-primary"
            style={{ height: 36, padding: '0 14px' }}
            disabled={busy || !newName.trim()}
            data-testid="playlist-modal-create-btn"
          >
            <Plus size={14} strokeWidth={2} />
            <span>{t('playlistModal.createAndAdd')}</span>
          </button>
        </form>

        {playlists.length === 0 ? (
          <p className="playlist-modal-empty">{t('playlistModal.empty')}</p>
        ) : (
          <div className="playlist-modal-list" role="list">
            {playlists.map((pl) => {
              const cover = safeRemoteImageUrl(pl.coverUrl);
              return (
                <button
                  key={pl.id}
                  type="button"
                  role="listitem"
                  className="playlist-modal-item"
                  disabled={busy}
                  onClick={() => void handlePick(pl.id)}
                  data-testid={`playlist-pick-${pl.id}`}
                >
                  <div className="queue-item-cover">
                    {cover ? (
                      <img src={cover} alt={pl.name} loading="lazy" referrerPolicy="no-referrer" />
                    ) : (
                      <ListMusic size={15} strokeWidth={1.65} />
                    )}
                  </div>
                  <div className="queue-item-meta">
                    <div className="queue-item-title">{pl.name}</div>
                    <div className="queue-item-sub tabular">
                      {t('playlists.trackCount', { n: pl.trackCount })}
                    </div>
                  </div>
                  <Music size={14} strokeWidth={1.65} style={{ color: 'var(--muted-quiet)' }} />
                </button>
              );
            })}
          </div>
        )}
      </LiquidGlassSurface>
    </div>
  );
}
