import { useEffect, useRef, useState } from 'react';
import { Check, ChevronDown } from 'lucide-react';
import { qualityLabel, type AppMode, type Quality } from '../api/client';
import type { TranslationKey } from '../i18n';

const QUALITY_OPTIONS: Quality[] = ['flac24bit', 'flac', '320k', '128k'];

export interface QualityPopoverProps {
  mode?: AppMode;
  playQuality: Quality;
  downloadQuality: Quality;
  badgeText: string;
  title?: string;
  variant: 'bar' | 'detail';
  onChangePlayQuality: (q: Quality) => void;
  onChangeDownloadQuality: (q: Quality) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function QualityPopover({
  mode = 'local',
  playQuality,
  downloadQuality,
  badgeText,
  title,
  variant,
  onChangePlayQuality,
  onChangeDownloadQuality,
  t,
}: QualityPopoverProps) {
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
    <div className={`quality-popover-wrap ${variant}`} ref={wrapRef}>
      <button
        type="button"
        className={variant === 'detail' ? 'detail-lossless-pill interactive' : 'playbar-quality-pill'}
        onClick={() => setOpen((v) => !v)}
        aria-haspopup="menu"
        aria-expanded={open}
        title={title ?? t('player.qualityTitle')}
        data-testid={`quality-trigger-${variant}`}
      >
        <span>{badgeText}</span>
        <ChevronDown size={10} strokeWidth={2.4} style={{ opacity: 0.7 }} />
      </button>

      {open && (
        <div
          className={`quality-popover-menu ${variant}`}
          role="menu"
          data-testid={`quality-menu-${variant}`}
        >
          <div className="quality-popover-section">
            <div className="quality-popover-heading">{t('player.playQualityLabel')}</div>
            <div className="quality-popover-grid">
              {QUALITY_OPTIONS.map((q) => {
                const active = playQuality === q;
                return (
                  <button
                    key={`play-${q}`}
                    type="button"
                    role="menuitemradio"
                    aria-checked={active}
                    className={`quality-opt-btn${active ? ' active' : ''}`}
                    onClick={() => {
                      onChangePlayQuality(q);
                      setOpen(false);
                    }}
                    data-testid={`play-quality-opt-${q}`}
                  >
                    <span>{qualityLabel(q)}</span>
                    {active && <Check size={11} strokeWidth={2.8} />}
                  </button>
                );
              })}
            </div>
          </div>

          {mode !== 'streaming' && (
            <>
              <div className="quality-popover-divider" />

              <div className="quality-popover-section">
                <div className="quality-popover-heading">{t('player.downloadQualityLabel')}</div>
                <div className="quality-popover-grid">
                  {QUALITY_OPTIONS.map((q) => {
                    const active = downloadQuality === q;
                    return (
                      <button
                        key={`dl-${q}`}
                        type="button"
                        role="menuitemradio"
                        aria-checked={active}
                        className={`quality-opt-btn${active ? ' active' : ''}`}
                        onClick={() => {
                          onChangeDownloadQuality(q);
                          setOpen(false);
                        }}
                        data-testid={`dl-quality-opt-${q}`}
                      >
                        <span>{qualityLabel(q)}</span>
                        {active && <Check size={11} strokeWidth={2.8} />}
                      </button>
                    );
                  })}
                </div>
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
}
