import { useEffect, useRef, useState } from 'react';
import { ListMusic, Music, Volume2, X } from 'lucide-react';
import { formatTime, safeRemoteImageUrl, type Track } from '../api/client';
import type { TranslationKey } from '../i18n';

export interface QueuePopoverProps {
  queue: Track[];
  currentTrackId: string | null;
  queueIndex: number;
  variant: 'bar' | 'detail';
  onSelectTrack: (track: Track) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function QueuePopover({
  queue,
  currentTrackId,
  queueIndex,
  variant,
  onSelectTrack,
  t,
}: QueuePopoverProps) {
  const [open, setOpen] = useState(false);
  const wrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        setOpen(false);
      }
    };
    window.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, [open]);

  return (
    <div className={`queue-popover-wrap ${variant}`} ref={wrapRef}>
      <button
        type="button"
        className={
          variant === 'detail'
            ? `detail-transport-btn detail-transport-sub${open ? ' active' : ''}`
            : `icon-btn${open ? ' active' : ''}`
        }
        style={variant === 'bar' ? { width: 30, height: 30 } : undefined}
        onClick={() => setOpen((v) => !v)}
        aria-haspopup="dialog"
        aria-expanded={open}
        title={t('player.queueTitle')}
        aria-label={t('player.queueTitle')}
        data-testid={`queue-trigger-${variant}`}
      >
        <ListMusic size={variant === 'detail' ? 19 : 15} strokeWidth={1.85} />
      </button>

      {open && (
        <div
          className={`queue-popover-menu ${variant}`}
          role="dialog"
          aria-label={t('player.queueTitle')}
          data-testid={`queue-menu-${variant}`}
        >
          <div className="queue-popover-head">
            <div className="queue-popover-title-row">
              <span className="queue-popover-title">{t('player.queueTitle')}</span>
              <span className="queue-popover-count tabular">
                {t('player.queueCount', { n: queue.length })}
              </span>
            </div>
            <button
              type="button"
              className="icon-btn queue-popover-close"
              onClick={() => setOpen(false)}
              aria-label={t('common.close')}
            >
              <X size={14} strokeWidth={2} />
            </button>
          </div>

          {queue.length === 0 ? (
            <div className="queue-popover-empty">{t('player.queueEmpty')}</div>
          ) : (
            <div className="queue-popover-list" role="list">
              {queue.map((track, idx) => {
                const isActive =
                  (idx === queueIndex && track.id === currentTrackId) ||
                  (queueIndex >= queue.length && track.id === currentTrackId);
                const cover = safeRemoteImageUrl(track.picUrl);
                return (
                  <button
                    key={`${track.id}-${idx}`}
                    type="button"
                    role="listitem"
                    className={`queue-popover-item${isActive ? ' active' : ''}`}
                    onClick={() => onSelectTrack(track)}
                    data-testid={`queue-item-${idx}`}
                  >
                    <div className="queue-item-cover">
                      {cover ? (
                        <img
                          src={cover}
                          alt={track.name}
                          loading="lazy"
                          referrerPolicy="no-referrer"
                        />
                      ) : (
                        <Music size={13} strokeWidth={1.7} />
                      )}
                      {isActive && (
                        <span className="queue-item-playing-badge" aria-hidden="true">
                          <Volume2 size={12} strokeWidth={2.2} />
                        </span>
                      )}
                    </div>
                    <div className="queue-item-meta">
                      <div className="queue-item-name" title={track.name}>
                        {track.name}
                      </div>
                      <div className="queue-item-singer" title={track.singer}>
                        {track.singer}
                      </div>
                    </div>
                    <span className="queue-item-dur tabular">
                      {track.interval || formatTime(track.durationSecs)}
                    </span>
                  </button>
                );
              })}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
