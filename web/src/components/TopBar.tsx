import { Moon, RefreshCw, Sun, UserCheck } from 'lucide-react';
import type { AppMode, Appearance, SourceSyncSnapshot } from '../api/client';
import type { TranslationKey } from '../i18n';

interface TopBarProps {
  mode: AppMode;
  sources: SourceSyncSnapshot;
  connectedAccounts: number;
  appearance: Appearance;
  onResync: () => void;
  onOpenLibrary: () => void;
  onToggleTheme: () => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function TopBar({
  mode,
  sources,
  connectedAccounts,
  appearance,
  onResync,
  onOpenLibrary,
  onToggleTheme,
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

  return (
    <header className="topbar" data-tauri-drag-region>
      <div className="topbar-right">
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
