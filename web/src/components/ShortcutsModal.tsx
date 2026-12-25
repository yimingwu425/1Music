import { useEffect } from 'react';
import { Keyboard, X } from 'lucide-react';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from './LiquidGlass';

export interface ShortcutsModalProps {
  liquidGlassEnabled: boolean;
  onClose: () => void;
  t: (key: TranslationKey) => string;
}

const SHORTCUT_ITEMS: Array<{ keys: string; labelKey: TranslationKey }> = [
  { keys: '⌘K / Ctrl+K', labelKey: 'shortcuts.focusSearch' },
  { keys: 'Space', labelKey: 'shortcuts.playPause' },
  { keys: '← / →', labelKey: 'shortcuts.seek' },
  { keys: '⇧← / ⇧→', labelKey: 'shortcuts.prevNext' },
  { keys: 'L', labelKey: 'shortcuts.toggleLyrics' },
  { keys: 'U', labelKey: 'shortcuts.toggleQueue' },
  { keys: 'S', labelKey: 'shortcuts.toggleShuffle' },
  { keys: 'R', labelKey: 'shortcuts.cycleRepeat' },
  { keys: 'M', labelKey: 'shortcuts.toggleMute' },
  { keys: 'F', labelKey: 'shortcuts.toggleSave' },
  { keys: '?', labelKey: 'shortcuts.showHelp' },
];

export function ShortcutsModal({ liquidGlassEnabled, onClose, t }: ShortcutsModalProps) {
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

  return (
    <div
      className="streaming-modal-backdrop"
      onClick={onClose}
      data-testid="shortcuts-modal-backdrop"
    >
      <LiquidGlassSurface
        enabled={liquidGlassEnabled}
        variant="card"
        interactive={false}
        role="dialog"
        aria-modal="true"
        aria-label={t('shortcuts.title')}
        className="streaming-modal-card workbench-modal-card"
        onClick={(e) => e.stopPropagation()}
        data-testid="shortcuts-modal"
      >
        <div className="streaming-modal-head">
          <div className="streaming-modal-title-row">
            <Keyboard size={18} strokeWidth={1.75} />
            <h2>{t('shortcuts.title')}</h2>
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

        <div className="shortcuts-list" role="list">
          {SHORTCUT_ITEMS.map((item) => (
            <div key={item.keys} role="listitem" className="shortcut-row">
              <span className="shortcut-desc">{t(item.labelKey)}</span>
              <kbd className="shortcut-kbd tabular">{item.keys}</kbd>
            </div>
          ))}
        </div>
      </LiquidGlassSurface>
    </div>
  );
}
