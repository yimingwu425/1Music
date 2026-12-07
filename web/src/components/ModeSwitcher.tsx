import { Disc3, HardDrive } from 'lucide-react';
import type { AppMode } from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from './LiquidGlass';

interface ModeSwitcherProps {
  mode: AppMode;
  liquidGlassEnabled: boolean;
  onChange: (mode: AppMode) => void;
  t: (key: TranslationKey) => string;
}

/**
 * Tactile Liquid Glass pill toggle switching between Local Mode and Streaming Mode
 * with a spring-sliding glass droplet indicator.
 */
export function ModeSwitcher({
  mode,
  liquidGlassEnabled,
  onChange,
  t,
}: ModeSwitcherProps) {
  return (
    <LiquidGlassSurface
      enabled={liquidGlassEnabled}
      variant="pill"
      className="mode-switcher"
      role="tablist"
      aria-label={t('mode.switchLabel')}
      data-testid="mode-switcher"
    >
      <span
        className={`mode-switcher-droplet${mode === 'streaming' ? ' right' : ''}`}
        aria-hidden="true"
      />
      <button
        type="button"
        role="tab"
        aria-selected={mode === 'local'}
        className={`mode-switcher-btn${mode === 'local' ? ' active' : ''}`}
        onClick={() => onChange('local')}
        title={t('mode.local')}
        data-testid="mode-local-btn"
      >
        <HardDrive size={13} strokeWidth={2} />
        <span>{t('mode.local')}</span>
      </button>
      <button
        type="button"
        role="tab"
        aria-selected={mode === 'streaming'}
        className={`mode-switcher-btn${mode === 'streaming' ? ' active' : ''}`}
        onClick={() => onChange('streaming')}
        title={t('mode.streaming')}
        data-testid="mode-streaming-btn"
      >
        <Disc3 size={13} strokeWidth={2} />
        <span>{t('mode.streaming')}</span>
      </button>
    </LiquidGlassSurface>
  );
}
