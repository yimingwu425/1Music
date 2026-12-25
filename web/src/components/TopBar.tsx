import { Keyboard, ListMusic, Moon, RefreshCw, Sun, Timer, UserCheck } from 'lucide-react';
import { formatTime, type AppMode, type Appearance, type SourceSyncSnapshot } from '../api/client';
import type { TranslationKey } from '../i18n';
import type { SleepTimerMode } from '../store/useAppStore';

interface TopBarProps {
  mode: AppMode;
  sources: SourceSyncSnapshot;
  connectedAccounts: number;
  appearance: Appearance;
  queueCount?: number;
  queueOpen?: boolean;
  sleepTimerMode?: SleepTimerMode;
  sleepTimerRemainingSecs?: number | null;
  onResync: () => void;
  onOpenLibrary: () => void;
  onToggleTheme: () => void;
  onToggleQueue?: () => void;
  onCancelSleepTimer?: () => void;
  onOpenShortcuts?: () => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function TopBar({
  mode,
  sources,
  connectedAccounts,
  appearance,
  queueCount = 0,
  queueOpen = false,
  sleepTimerMode = 'off',
  sleepTimerRemainingSecs = null,
  onResync,
  onOpenLibrary,
  onToggleTheme,
  onToggleQueue,
  onCancelSleepTimer,
  onOpenShortcuts,
  t,
}: TopBarProps) {
  const isBusy = sources.state === 'syncing' || sources.state === 'probing';
  const isDark =
    appearance === 'dark' ||
    (appearance === 'system' &&
      typeof window !== 'undefined' &&
      window.matchMedia('(prefers-color-scheme: dark)').matches);

  const pillLabel =
    sources.state === 'syncing'
      ? t('sources.syncing')
      : sources.state === 'probing'
        ? t('sources.probing')
        : sources.healthySources > 0
          ? t('sources.ready', { n: sources.healthySources })
          : sources.totalScripts > 0
            ? t('sources.loaded', { n: sources.totalScripts })
            : t('sources.none');

  const dotClass = isBusy
    ? 'status-dot spin'
    : sources.healthySources > 0 || sources.totalScripts > 0
      ? 'status-dot'
      : 'status-dot warn';

  const showSleepBadge = sleepTimerMode !== 'off';
  const sleepLabel =
    sleepTimerMode === 'eot'
      ? t('sleepTimer.endOfTrackShort')
      : formatTime(sleepTimerRemainingSecs ?? (typeof sleepTimerMode === 'number' ? sleepTimerMode * 60 : 0));

  return (
    <header className="topbar" data-tauri-drag-region>
      <div className="topbar-right">
        {showSleepBadge && onCancelSleepTimer && (
          <button
            type="button"
            className="source-pill sleep-active-pill"
            onClick={onCancelSleepTimer}
            title={t('sleepTimer.off')}
            data-testid="topbar-sleep-pill"
          >
            <Timer size={13} strokeWidth={1.85} />
            <span className="tabular">{sleepLabel}</span>
          </button>
        )}

        {mode === 'streaming' ? (
          <button
            type="button"
            className="source-pill"
            onClick={onOpenLibrary}
            title={t('streaming.accountsTitle')}
            data-testid="streaming-accounts-pill"
          >
            <span
              className={connectedAccounts > 0 ? 'status-dot' : 'status-dot warn'}
              aria-hidden="true"
            />
            <span className="tabular">
              {connectedAccounts > 0
                ? t('streaming.accountsConnected', { n: connectedAccounts })
                : t('streaming.disconnected')}
            </span>
            <UserCheck size={12} strokeWidth={1.85} />
          </button>
        ) : (
          <button
            type="button"
            className="source-pill"
            onClick={onResync}
            disabled={isBusy}
            title={t('sources.resyncTitle')}
            data-testid="source-health-pill"
          >
            <span className={dotClass} aria-hidden="true" />
            <span className="tabular">{pillLabel}</span>
            <RefreshCw size={12} strokeWidth={1.75} />
          </button>
        )}

        {onToggleQueue && (
          <button
            type="button"
            className={`icon-btn queue-trigger-btn${queueOpen ? ' active' : ''}`}
            onClick={onToggleQueue}
            title={t('queue.title')}
            aria-label={t('queue.title')}
            aria-expanded={queueOpen}
            data-testid="topbar-queue-btn"
          >
            <ListMusic size={17} strokeWidth={1.75} />
            {queueCount > 0 && (
              <span className="queue-badge tabular" data-testid="topbar-queue-badge">
                {queueCount}
              </span>
            )}
          </button>
        )}

        {onOpenShortcuts && (
          <button
            type="button"
            className="icon-btn"
            onClick={onOpenShortcuts}
            title={t('shortcuts.triggerTitle')}
            aria-label={t('shortcuts.title')}
            data-testid="shortcuts-trigger-btn"
          >
            <Keyboard size={17} strokeWidth={1.75} />
          </button>
        )}

        <button
          type="button"
          className="icon-btn"
          onClick={onToggleTheme}
          aria-label="Toggle theme"
          data-testid="theme-toggle-btn"
        >
          {isDark ? <Sun size={17} strokeWidth={1.75} /> : <Moon size={17} strokeWidth={1.75} />}
        </button>
      </div>
    </header>
  );
}
