import { useState, type FormEvent } from 'react';
import {
  qualityLabel,
  type AppSettings,
  type Appearance,
  type Quality,
  type SourceSyncSnapshot,
} from '../api/client';
import type { Language, TranslationKey } from '../i18n';

export interface SettingsViewProps {
  settings: AppSettings;
  sources: SourceSyncSnapshot;
  openApiUrl: string;
  openApiToken?: string | null;
  onUpdateSettings: (patch: Partial<AppSettings>, notify?: boolean) => Promise<void>;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

const APPEARANCES: Appearance[] = ['system', 'light', 'dark'];
const QUALITIES: Quality[] = ['flac24bit', 'flac', '320k', '128k'];
const LANGUAGES: Array<{ id: Language; label: string }> = [
  { id: 'zh-CN', label: '中文' },
  { id: 'en', label: 'English' },
];

export function SettingsView({
  settings,
  sources,
  openApiUrl,
  openApiToken,
  onUpdateSettings,
  t,
}: SettingsViewProps) {
  const [draft, setDraft] = useState<{ base: string; value: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const [tokenCopied, setTokenCopied] = useState(false);

  const downloadDir =
    draft && draft.base === settings.downloadDir ? draft.value : settings.downloadDir;

  const handleSaveDir = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = downloadDir.trim();
    if (!trimmed) return;
    setSaving(true);
    try {
      await onUpdateSettings({ downloadDir: trimmed }, true);
      setDraft(null);
    } finally {
      setSaving(false);
    }
  };

  const handleCopyToken = async () => {
    if (!openApiToken || !navigator.clipboard?.writeText) return;
    try {
      await navigator.clipboard.writeText(openApiToken);
      setTokenCopied(true);
      window.setTimeout(() => setTokenCopied(false), 2000);
    } catch {
      // ignore clipboard errors
    }
  };

  return (
    <section aria-label={t('settings.title')}>
      <div className="page-header">
        <h1 className="page-title">{t('settings.title')}</h1>
      </div>

      <div className="settings-list">
        <form className="setting-row" onSubmit={(e) => void handleSaveDir(e)}>
          <label className="setting-label" htmlFor="settings-download-dir">
            {t('settings.downloadDir')}
          </label>
          <div className="setting-inline">
            <input
              id="settings-download-dir"
              type="text"
              className="text-input"
              value={downloadDir}
              onChange={(e) => {
                const next = e.target.value;
                setDraft(next === settings.downloadDir ? null : { base: settings.downloadDir, value: next });
              }}
              data-testid="settings-download-dir"
            />
            <button
              type="submit"
              className="btn-primary"
              disabled={saving || !downloadDir.trim()}
              data-testid="settings-save-dir"
            >
              {t('settings.savePath')}
            </button>
          </div>
        </form>

        <div className="setting-row">
          <span className="setting-label">{t('settings.playQuality')}</span>
          <div className="segmented" role="group" aria-label={t('settings.playQuality')}>
            {QUALITIES.map((q) => (
              <button
                key={`pq-${q}`}
                type="button"
                className={`seg-btn${settings.playQuality === q ? ' active' : ''}`}
                aria-pressed={settings.playQuality === q}
                onClick={() => void onUpdateSettings({ playQuality: q }, true)}
                data-testid={`play-quality-${q}`}
              >
                {qualityLabel(q)}
              </button>
            ))}
          </div>
        </div>

        <div className="setting-row">
          <span className="setting-label">{t('settings.downloadQuality')}</span>
          <div className="segmented" role="group" aria-label={t('settings.downloadQuality')}>
            {QUALITIES.map((q) => (
              <button
                key={`dq-${q}`}
                type="button"
                className={`seg-btn${settings.downloadQuality === q ? ' active' : ''}`}
                aria-pressed={settings.downloadQuality === q}
                onClick={() => void onUpdateSettings({ downloadQuality: q }, true)}
                data-testid={`download-quality-${q}`}
              >
                {qualityLabel(q)}
              </button>
            ))}
          </div>
        </div>

        <div className="setting-row">
          <span className="setting-label">{t('settings.language')}</span>
          <div className="segmented" role="group" aria-label={t('settings.language')}>
            {LANGUAGES.map((lang) => (
              <button
                key={lang.id}
                type="button"
                className={`seg-btn${settings.language === lang.id ? ' active' : ''}`}
                aria-pressed={settings.language === lang.id}
                onClick={() => void onUpdateSettings({ language: lang.id }, true)}
                data-testid={`lang-${lang.id}`}
              >
                {lang.label}
              </button>
            ))}
          </div>
        </div>

        <div className="setting-row">
          <span className="setting-label">{t('settings.appearance')}</span>
          <div className="segmented" role="group" aria-label={t('settings.appearance')}>
            {APPEARANCES.map((mode) => (
              <button
                key={mode}
                type="button"
                className={`seg-btn${settings.appearance === mode ? ' active' : ''}`}
                aria-pressed={settings.appearance === mode}
                onClick={() => void onUpdateSettings({ appearance: mode }, true)}
                data-testid={`theme-${mode}`}
              >
                {t(`settings.appearance.${mode}` as TranslationKey)}
              </button>
            ))}
          </div>
        </div>
      </div>

      <footer className="settings-footer" data-testid="settings-footer">
        <span className="tabular">
          {t('settings.footerSources', {
            ready: sources.healthySources,
            total: sources.totalScripts,
          })}
        </span>
        <span>
          {t('settings.footerOpenApi', { url: openApiUrl })}
          {openApiToken && (
            <>
              {' · '}
              <button
                type="button"
                className="btn-ghost"
                onClick={() => void handleCopyToken()}
                data-testid="copy-openapi-token"
              >
                {tokenCopied ? t('settings.tokenCopied') : t('settings.copyToken')}
              </button>
            </>
          )}
        </span>
      </footer>
    </section>
  );
}
