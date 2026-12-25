import { useRef, useState, type ChangeEvent, type FormEvent } from 'react';
import {
  ChevronRight,
  FileCode2,
  FlaskConical,
  FolderOpen,
  KeyRound,
  LogIn,
  LogOut,
  PackagePlus,
  RefreshCw,
  Terminal,
  Trash2,
  Upload,
} from 'lucide-react';
import {
  ApiError,
  api,
  qualityLabel,
  type AppMode,
  type AppSettings,
  type Appearance,
  type PluginSummary,
  type Quality,
  type ResolverConfig,
  type ResolverKind,
  type ResolverTestResult,
  type SourceScriptSummary,
  type SourceSyncSnapshot,
  type StreamingAccountStatus,
  type StreamingPlatform,
} from '../api/client';
import type { Language, TranslationKey } from '../i18n';
import { PLAYER_TRANSITION_TIERS } from '../motion/spring';

export interface SettingsViewProps {
  settings: AppSettings;
  sources: SourceSyncSnapshot;
  sourceList: SourceScriptSummary[];
  resolvers: ResolverConfig[];
  plugins: PluginSummary[];
  streamingAccounts: StreamingAccountStatus[];
  openApiUrl: string;
  openApiToken?: string | null;
  onUpdateSettings: (patch: Partial<AppSettings>, notify?: boolean) => Promise<boolean | void>;
  onChangePlayQuality: (quality: Quality) => Promise<void>;
  onSwitchMode: (mode: AppMode) => Promise<void>;
  onOpenStreamingLogin: (platform: StreamingPlatform) => void;
  onLogoutStreaming: (platform: StreamingPlatform) => Promise<void>;
  onResyncSources: () => Promise<void>;
  onImportLxScript: (filename: string, script: string) => Promise<void>;
  onToggleLxScript: (id: string, enabled: boolean) => Promise<void>;
  onDeleteLxScript: (id: string) => Promise<void>;
  onSaveResolver: (cfg: ResolverConfig) => Promise<boolean | void>;
  onInstallPlugin: (archiveBase64: string) => Promise<void>;
  onTogglePlugin: (id: string, enabled: boolean) => Promise<void>;
  onUninstallPlugin: (id: string) => Promise<void>;
  onSetPluginCredential: (id: string, token: string | null) => Promise<boolean | void>;
  onNotifyInfo?: (msg: string) => void;
  onNotifyError: (msg: string) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

const APPEARANCES: Appearance[] = ['system', 'light', 'dark'];
const QUALITIES: Quality[] = ['flac24bit', 'flac', '320k', '128k'];
const LANGUAGES: Array<{ id: Language; label: string }> = [
  { id: 'zh-CN', label: '中文' },
  { id: 'en', label: 'English' },
];
const RESOLVER_KINDS: ResolverKind[] = ['meting', 'chksz', 'unm'];

function defaultResolver(kind: ResolverKind): ResolverConfig {
  return {
    kind,
    enabled: false,
    endpoint: kind === 'chksz' ? 'https://api.chksz.com' : '',
    credential: '',
    unmServers: kind === 'unm' ? 'kuwo,kugou,qq,migu' : '',
  };
}

function bytesToBase64(bytes: Uint8Array): string {
  const chunkSize = 0x8000;
  const parts: string[] = [];
  for (let i = 0; i < bytes.length; i += chunkSize) {
    parts.push(String.fromCharCode(...bytes.subarray(i, i + chunkSize)));
  }
  return btoa(parts.join(''));
}

export function SettingsView({
  settings,
  sources,
  sourceList,
  resolvers,
  plugins,
  streamingAccounts,
  openApiUrl,
  openApiToken,
  onUpdateSettings,
  onChangePlayQuality,
  onSwitchMode,
  onOpenStreamingLogin,
  onLogoutStreaming,
  onResyncSources,
  onImportLxScript,
  onToggleLxScript,
  onDeleteLxScript,
  onSaveResolver,
  onInstallPlugin,
  onTogglePlugin,
  onUninstallPlugin,
  onSetPluginCredential,
  onNotifyInfo,
  onNotifyError,
  t,
}: SettingsViewProps) {
  const [draft, setDraft] = useState<{ base: string; value: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const [pickingFolder, setPickingFolder] = useState(false);
  const [folderPickerAvailable, setFolderPickerAvailable] = useState(true);
  const [uploading, setUploading] = useState(false);
  const [tokenCopied, setTokenCopied] = useState(false);
  const [loggingOutPlatform, setLoggingOutPlatform] = useState<StreamingPlatform | null>(null);

  // Third-party resolver local drafts & test state
  const [resolverDrafts, setResolverDrafts] = useState<Partial<Record<ResolverKind, ResolverConfig>>>(
    {},
  );
  const [testSongId, setTestSongId] = useState('22676167');
  const [testingKind, setTestingKind] = useState<ResolverKind | null>(null);
  const [testResults, setTestResults] = useState<Partial<Record<ResolverKind, ResolverTestResult>>>(
    {},
  );

  // Plugin credentials & diagnostics state
  const [pluginTokens, setPluginTokens] = useState<Record<string, string>>({});
  const [diagPluginId, setDiagPluginId] = useState<string | null>(null);
  const [diagLines, setDiagLines] = useState<string[]>([]);
  const diagSeqRef = useRef(0);

  const lxFileInputRef = useRef<HTMLInputElement | null>(null);
  const pluginFileInputRef = useRef<HTMLInputElement | null>(null);

  const handleLogoutStreaming = async (platform: StreamingPlatform) => {
    if (loggingOutPlatform) return;
    setLoggingOutPlatform(platform);
    try {
      await onLogoutStreaming(platform);
    } finally {
      setLoggingOutPlatform(null);
    }
  };

  const downloadDir =
    draft && draft.base === settings.downloadDir ? draft.value : settings.downloadDir;

  const getPersistedResolver = (kind: ResolverKind): ResolverConfig =>
    resolvers.find((r) => r.kind === kind) ?? defaultResolver(kind);

  const getResolverConfig = (kind: ResolverKind): ResolverConfig =>
    resolverDrafts[kind] ?? getPersistedResolver(kind);

  const isResolverDirty = (kind: ResolverKind): boolean => {
    const d = resolverDrafts[kind];
    if (!d) return false;
    const base = getPersistedResolver(kind);
    return (
      d.enabled !== base.enabled ||
      d.endpoint !== base.endpoint ||
      d.credential !== base.credential ||
      d.unmServers !== base.unmServers
    );
  };

  const patchResolverDraft = (kind: ResolverKind, patch: Partial<ResolverConfig>) => {
    const cur = getResolverConfig(kind);
    setResolverDrafts((prev) => ({
      ...prev,
      [kind]: { ...cur, ...patch, kind },
    }));
  };

  const handleSaveResolver = async (cfg: ResolverConfig) => {
    const ok = await onSaveResolver(cfg);
    if (ok !== false) {
      setResolverDrafts((prev) => {
        const next = { ...prev };
        delete next[cfg.kind];
        return next;
      });
    }
  };

  const handleToggleResolver = async (kind: ResolverKind) => {
    const cur = getResolverConfig(kind);
    const nextCfg: ResolverConfig = { ...cur, enabled: !cur.enabled, kind };
    patchResolverDraft(kind, { enabled: nextCfg.enabled });
    // Persist toggle immediately when disabling or when an endpoint is already configured
    if (!nextCfg.enabled || nextCfg.endpoint.trim()) {
      await handleSaveResolver(nextCfg);
    }
  };

  const handleSaveDir = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = downloadDir.trim();
    if (!trimmed) return;
    setSaving(true);
    try {
      const ok = await onUpdateSettings({ downloadDir: trimmed }, true);
      if (ok !== false) {
        setDraft(null);
      }
    } finally {
      setSaving(false);
    }
  };

  const handlePickFolder = async () => {
    if (pickingFolder || saving) return;
    setPickingFolder(true);
    try {
      const res = await api.pickDesktopFolder();
      if (res.path && res.path.trim()) {
        const chosen = res.path.trim();
        setDraft({ base: settings.downloadDir, value: chosen });
        const ok = await onUpdateSettings({ downloadDir: chosen }, true);
        if (ok !== false) {
          setDraft(null);
        }
      }
    } catch (err) {
      if (err instanceof ApiError && (err.status === 400 || err.status === 501)) {
        setFolderPickerAvailable(false);
        if (onNotifyInfo) {
          onNotifyInfo(t('settings.chooseFolderUnavailable'));
        }
      } else {
        onNotifyError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      setPickingFolder(false);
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

  const handleTestResolver = async (kind: ResolverKind) => {
    const cfg = getResolverConfig(kind);
    setTestingKind(kind);
    try {
      const res = await api.testResolver(cfg, testSongId, settings.playQuality);
      setTestResults((prev) => ({ ...prev, [kind]: res }));
    } catch (err) {
      onNotifyError(String(err));
    } finally {
      setTestingKind(null);
    }
  };

  const handleLxFileSelected = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file || uploading) return;
    if (file.size > 2 * 1024 * 1024) {
      onNotifyError(t('settings.lxFileTooLarge'));
      return;
    }
    setUploading(true);
    try {
      const text = await file.text();
      await onImportLxScript(file.name, text);
    } catch (err) {
      onNotifyError(String(err));
    } finally {
      setUploading(false);
    }
  };

  const handlePluginFileSelected = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file || uploading) return;
    if (file.size > 4 * 1024 * 1024) {
      onNotifyError(t('settings.pluginFileTooLarge'));
      return;
    }
    setUploading(true);
    try {
      const buf = await file.arrayBuffer();
      await onInstallPlugin(bytesToBase64(new Uint8Array(buf)));
    } catch (err) {
      onNotifyError(String(err));
    } finally {
      setUploading(false);
    }
  };

  const handleOpenDiagnostics = async (pluginId: string) => {
    if (diagPluginId === pluginId) {
      diagSeqRef.current += 1;
      setDiagPluginId(null);
      return;
    }
    const seq = ++diagSeqRef.current;
    try {
      const res = await api.pluginDiagnostics(pluginId);
      if (seq !== diagSeqRef.current) return;
      setDiagLines(res.lines);
      setDiagPluginId(pluginId);
    } catch (err) {
      if (seq === diagSeqRef.current) {
        onNotifyError(String(err));
      }
    }
  };

  return (
    <section aria-label={t('settings.title')}>
      <div className="page-header">
        <h1 className="page-title">{t('settings.title')}</h1>
      </div>

      {/* Section 1: Clean Core Settings */}
      <h2 className="settings-section-title">{t('settings.sectionGeneral')}</h2>
      <div className="settings-list">
        <div className="setting-row">
          <div>
            <span className="setting-label">{t('settings.appMode')}</span>
            <p className="setting-subhint">
              {settings.appMode === 'streaming' ? t('mode.streamingDesc') : t('mode.localDesc')}
            </p>
          </div>
          <div className="segmented" role="group" aria-label={t('settings.appMode')}>
            <button
              type="button"
              className={`seg-btn${settings.appMode === 'local' ? ' active' : ''}`}
              aria-pressed={settings.appMode === 'local'}
              onClick={() => void onSwitchMode('local')}
            >
              {t('mode.local')}
            </button>
            <button
              type="button"
              className={`seg-btn${settings.appMode === 'streaming' ? ' active' : ''}`}
              aria-pressed={settings.appMode === 'streaming'}
              onClick={() => void onSwitchMode('streaming')}
            >
              {t('mode.streaming')}
            </button>
          </div>
        </div>

        {/* Official Streaming Platform Accounts */}
        <div className="setting-row setting-row-block">
          <div className="setting-label" style={{ marginBottom: 6 }}>
            {t('settings.sectionStreamingAccounts')}
          </div>
          <div className="settings-account-list">
            {streamingAccounts.map((acc) => {
              const label = t(`streaming.platform.${acc.platform}` as TranslationKey);
              return (
                <div key={acc.platform} className="settings-account-row">
                  <div className="settings-account-info">
                    <span className={`platform-dot platform-dot-${acc.platform}`} />
                    <span className="settings-account-name">{label}</span>
                    {acc.platform === 'ytm' && (
                      <span className="ext-badge experimental-badge">
                        {t('streaming.experimental')}
                      </span>
                    )}
                    <span className="settings-account-status">
                      {acc.loggedIn
                        ? `${acc.nickname || acc.userId}${acc.extraLabel ? ` · ${acc.extraLabel}` : ''}`
                        : t('streaming.disconnected')}
                    </span>
                  </div>
                  {acc.loggedIn ? (
                    <button
                      type="button"
                      className="btn-ghost"
                      disabled={loggingOutPlatform === acc.platform}
                      onClick={() => void handleLogoutStreaming(acc.platform)}
                    >
                      <LogOut size={13} strokeWidth={1.9} />
                      {t('streaming.signOut')}
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() => onOpenStreamingLogin(acc.platform)}
                    >
                      <LogIn size={13} strokeWidth={1.9} />
                      {t('streaming.signIn')}
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        </div>

        {/* Download Directory with Desktop Folder Picker */}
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
                setDraft(
                  next === settings.downloadDir
                    ? null
                    : { base: settings.downloadDir, value: next },
                );
              }}
              data-testid="settings-download-dir"
            />
            {folderPickerAvailable && (
              <button
                type="button"
                className="btn-secondary"
                disabled={pickingFolder || saving}
                onClick={() => void handlePickFolder()}
                data-testid="settings-pick-folder"
              >
                <FolderOpen size={14} strokeWidth={1.85} />
                <span>{t('settings.chooseFolder')}</span>
              </button>
            )}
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
                onClick={() => void onChangePlayQuality(q)}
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
            {APPEARANCES.map((app) => (
              <button
                key={app}
                type="button"
                className={`seg-btn${settings.appearance === app ? ' active' : ''}`}
                aria-pressed={settings.appearance === app}
                onClick={() => void onUpdateSettings({ appearance: app }, true)}
                data-testid={`appearance-${app}`}
              >
                {t(`settings.appearance.${app}` as TranslationKey)}
              </button>
            ))}
          </div>
        </div>
      </div>

      {/* Collapsible Advanced & Extension Sections */}
      <h2 className="settings-section-title" style={{ marginTop: 36 }}>
        {t('settings.sectionAdvanced')}
      </h2>

      <div className="settings-advanced-stack">
        {/* Advanced 1: Motion & Visual Tuning */}
        <details className="settings-advanced-group" data-testid="advanced-group-motion">
          <summary className="settings-advanced-summary">
            <ChevronRight size={15} strokeWidth={2.2} className="settings-advanced-chevron" />
            <span className="settings-advanced-title">{t('settings.sectionMotion')}</span>
          </summary>
          <div className="settings-advanced-body">
            <div className="setting-row setting-row-split">
              <span className="setting-label">{t('settings.liquidGlass')}</span>
              <button
                type="button"
                role="switch"
                className={`toggle-pill${settings.liquidGlassEnabled ? ' on' : ''}`}
                aria-checked={settings.liquidGlassEnabled}
                onClick={() =>
                  void onUpdateSettings({ liquidGlassEnabled: !settings.liquidGlassEnabled }, true)
                }
              >
                <span className="toggle-knob" />
              </button>
            </div>

            <div className="setting-row setting-row-split">
              <span className="setting-label">{t('settings.flowingLight')}</span>
              <button
                type="button"
                role="switch"
                className={`toggle-pill${settings.flowingLightEnabled ? ' on' : ''}`}
                aria-checked={settings.flowingLightEnabled}
                onClick={() =>
                  void onUpdateSettings(
                    { flowingLightEnabled: !settings.flowingLightEnabled },
                    true,
                  )
                }
              >
                <span className="toggle-knob" />
              </button>
            </div>

            <div className="setting-row setting-row-split">
              <span className="setting-label">{t('settings.reduceMotion')}</span>
              <button
                type="button"
                role="switch"
                className={`toggle-pill${settings.reduceMotion ? ' on' : ''}`}
                aria-checked={settings.reduceMotion}
                onClick={() =>
                  void onUpdateSettings({ reduceMotion: !settings.reduceMotion }, true)
                }
              >
                <span className="toggle-knob" />
              </button>
            </div>

            <div className="setting-row">
              <span className="setting-label">{t('settings.playerTransitionMs')}</span>
              <div className="segmented" role="group">
                {PLAYER_TRANSITION_TIERS.map((ms) => (
                  <button
                    key={ms}
                    type="button"
                    className={`seg-btn tabular${settings.playerTransitionMs === ms ? ' active' : ''}`}
                    aria-pressed={settings.playerTransitionMs === ms}
                    onClick={() => void onUpdateSettings({ playerTransitionMs: ms }, true)}
                  >
                    {ms}ms
                  </button>
                ))}
              </div>
            </div>
          </div>
        </details>

        {/* Advanced 2: Third-Party HTTP Resolvers (Meting / CHKSZ / UNM) */}
        <details className="settings-advanced-group" data-testid="advanced-group-resolvers">
          <summary className="settings-advanced-summary">
            <ChevronRight size={15} strokeWidth={2.2} className="settings-advanced-chevron" />
            <span className="settings-advanced-title">{t('settings.sectionResolvers')}</span>
            {settings.thirdPartyResolversEnabled && (
              <span className="ext-badge">ON</span>
            )}
          </summary>
          <div className="settings-advanced-body">
            <div className="setting-row setting-row-split">
              <div>
                <span className="setting-label">{t('settings.resolversEnable')}</span>
                <p className="setting-hint">{t('settings.resolversHint')}</p>
              </div>
              <button
                type="button"
                role="switch"
                className={`toggle-pill${settings.thirdPartyResolversEnabled ? ' on' : ''}`}
                aria-checked={settings.thirdPartyResolversEnabled}
                onClick={() =>
                  void onUpdateSettings(
                    { thirdPartyResolversEnabled: !settings.thirdPartyResolversEnabled },
                    true,
                  )
                }
                data-testid="resolvers-master-toggle"
              >
                <span className="toggle-knob" />
              </button>
            </div>

            <div className="setting-row setting-row-split">
              <div>
                <span className="setting-label">{t('settings.resolversMembershipOnly')}</span>
                <p className="setting-hint">{t('settings.resolversMembershipOnlyHint')}</p>
              </div>
              <button
                type="button"
                role="switch"
                className={`toggle-pill${settings.thirdPartyMembershipOnly ? ' on' : ''}`}
                aria-checked={settings.thirdPartyMembershipOnly}
                onClick={() =>
                  void onUpdateSettings(
                    { thirdPartyMembershipOnly: !settings.thirdPartyMembershipOnly },
                    true,
                  )
                }
                data-testid="resolvers-membership-toggle"
              >
                <span className="toggle-knob" />
              </button>
            </div>

            <div className="setting-row">
              <span className="setting-label">{t('settings.resolverTestId')}</span>
              <input
                type="text"
                className="text-input"
                style={{ maxWidth: 220 }}
                value={testSongId}
                onChange={(e) => setTestSongId(e.target.value)}
                placeholder="22676167"
              />
            </div>

            <div className="resolver-grid">
              {RESOLVER_KINDS.map((kind) => {
                const cfg = getResolverConfig(kind);
                const dirty = isResolverDirty(kind);
                const testRes = testResults[kind];
                return (
                  <div key={kind} className="extension-card" data-testid={`resolver-card-${kind}`}>
                    <div className="extension-card-head">
                      <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                        <strong className="extension-card-title">{kind.toUpperCase()}</strong>
                        {dirty && (
                          <span className="ext-badge unsaved-badge">
                            {t('settings.resolverUnsaved')}
                          </span>
                        )}
                      </div>
                      <button
                        type="button"
                        role="switch"
                        className={`toggle-pill${cfg.enabled ? ' on' : ''}`}
                        aria-checked={cfg.enabled}
                        aria-label={kind.toUpperCase()}
                        onClick={() => void handleToggleResolver(kind)}
                      >
                        <span className="toggle-knob" />
                      </button>
                    </div>

                    <label className="ext-field">
                      <span>{t('settings.resolverEndpoint')}</span>
                      <input
                        type="url"
                        className="text-input"
                        placeholder={
                          kind === 'meting'
                            ? 'https://host/api.php'
                            : kind === 'chksz'
                              ? 'https://api.chksz.com'
                              : 'https://host/match'
                        }
                        value={cfg.endpoint}
                        onChange={(e) => patchResolverDraft(kind, { endpoint: e.target.value })}
                      />
                    </label>

                    <label className="ext-field">
                      <span>{t('settings.resolverCredential')}</span>
                      <input
                        type="password"
                        className="text-input"
                        value={cfg.credential}
                        onChange={(e) => patchResolverDraft(kind, { credential: e.target.value })}
                      />
                    </label>

                    {kind === 'unm' && (
                      <label className="ext-field">
                        <span>{t('settings.resolverUnmServers')}</span>
                        <input
                          type="text"
                          className="text-input"
                          value={cfg.unmServers}
                          onChange={(e) => patchResolverDraft(kind, { unmServers: e.target.value })}
                        />
                      </label>
                    )}

                    <div className="ext-card-actions">
                      <button
                        type="button"
                        className="btn-primary"
                        onClick={() => void handleSaveResolver(cfg)}
                      >
                        {t('settings.resolverSaveBtn')}
                      </button>
                      <button
                        type="button"
                        className="btn-secondary"
                        disabled={testingKind === kind || !cfg.endpoint.trim()}
                        onClick={() => void handleTestResolver(kind)}
                      >
                        <FlaskConical size={13} strokeWidth={1.9} />
                        <span>{t('settings.resolverTestBtn')}</span>
                      </button>
                    </div>

                    {testRes && (
                      <div className={`resolver-test-box${testRes.ok ? ' ok' : ' fail'}`}>
                        <div className="resolver-test-meta tabular">
                          <span>{testRes.ok ? 'OK' : 'FAIL'}</span>
                          {testRes.httpStatus && <span>HTTP {testRes.httpStatus}</span>}
                          {testRes.contentType && <span>{testRes.contentType}</span>}
                          <span>{testRes.elapsedMs}ms</span>
                        </div>
                        {testRes.url && <pre className="resolver-test-pre">{testRes.url}</pre>}
                        {testRes.requestError && (
                          <pre className="resolver-test-pre">{testRes.requestError}</pre>
                        )}
                        {testRes.responseBody && (
                          <pre className="resolver-test-pre">{testRes.responseBody}</pre>
                        )}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        </details>

        {/* Advanced 3: LX Music Custom Source Scripts */}
        <details className="settings-advanced-group" data-testid="advanced-group-lx">
          <summary className="settings-advanced-summary">
            <ChevronRight size={15} strokeWidth={2.2} className="settings-advanced-chevron" />
            <span className="settings-advanced-title">{t('settings.sectionLxSources')}</span>
            <span className="ext-badge tabular">
              {sources.healthySources}/{sources.totalScripts}
            </span>
          </summary>
          <div className="settings-advanced-body">
            <div className="settings-section-actions">
              <input
                ref={lxFileInputRef}
                type="file"
                accept=".js,text/javascript,application/javascript"
                style={{ display: 'none' }}
                onChange={(e) => void handleLxFileSelected(e)}
              />
              <button
                type="button"
                className="btn-secondary"
                disabled={uploading}
                onClick={() => lxFileInputRef.current?.click()}
                data-testid="lx-import-btn"
              >
                <Upload size={14} strokeWidth={1.9} />
                <span>{t('settings.lxImportBtn')}</span>
              </button>
              <button
                type="button"
                className="btn-secondary"
                onClick={() => void onResyncSources()}
              >
                <RefreshCw size={14} strokeWidth={1.9} />
                <span>{t('player.resync')}</span>
              </button>
            </div>

            {sourceList.length === 0 ? (
              <div className="extension-empty">{t('settings.lxEmpty')}</div>
            ) : (
              <div className="extension-list">
                {sourceList.map((src) => (
                  <div key={src.id} className="extension-row">
                    <FileCode2 size={16} strokeWidth={1.8} style={{ flexShrink: 0, opacity: 0.7 }} />
                    <div className="extension-row-main">
                      <div className="extension-row-title">
                        <span>{src.name}</span>
                        {src.version && <span className="ext-badge">v{src.version}</span>}
                        <span className="ext-badge">
                          {src.origin === 'imported'
                            ? t('settings.lxOriginImported')
                            : t('settings.lxOriginSynced')}
                        </span>
                        <span className="ext-badge tabular">{Math.round(src.avgScore)} pts</span>
                      </div>
                      <div className="extension-row-sub">
                        {src.declaredPlatforms.join(', ') || src.initError || src.syncRepo}
                      </div>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      className={`toggle-pill${src.enabled ? ' on' : ''}`}
                      aria-checked={src.enabled}
                      aria-label={src.name}
                      onClick={() => void onToggleLxScript(src.id, !src.enabled)}
                    >
                      <span className="toggle-knob" />
                    </button>
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => void onDeleteLxScript(src.id)}
                      title={t('downloads.action.remove')}
                      aria-label={t('downloads.action.remove')}
                    >
                      <Trash2 size={14} strokeWidth={1.8} />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </details>

        {/* Advanced 4: Native .melox-plugin Isolated Sandbox Plugins */}
        <details className="settings-advanced-group" data-testid="advanced-group-plugins">
          <summary className="settings-advanced-summary">
            <ChevronRight size={15} strokeWidth={2.2} className="settings-advanced-chevron" />
            <span className="settings-advanced-title">{t('settings.sectionPlugins')}</span>
            <span className="ext-badge tabular">{plugins.length}</span>
          </summary>
          <div className="settings-advanced-body">
            <div className="settings-section-actions">
              <input
                ref={pluginFileInputRef}
                type="file"
                accept=".melox-plugin,.zip,application/zip"
                style={{ display: 'none' }}
                onChange={(e) => void handlePluginFileSelected(e)}
              />
              <button
                type="button"
                className="btn-primary"
                disabled={uploading}
                onClick={() => pluginFileInputRef.current?.click()}
                data-testid="plugin-install-btn"
              >
                <PackagePlus size={14} strokeWidth={1.9} />
                <span>{t('settings.pluginInstallBtn')}</span>
              </button>
            </div>

            {plugins.length === 0 ? (
              <div className="extension-empty">{t('settings.pluginEmpty')}</div>
            ) : (
              <div className="extension-list">
                {plugins.map((pl) => (
                  <div key={pl.id} className="extension-card">
                    <div className="extension-card-head">
                      <div>
                        <strong className="extension-card-title">
                          {pl.name} <span className="ext-badge">v{pl.version}</span>
                          {pl.hasCredential && (
                            <span className="ext-badge">
                              {t('settings.pluginTokenSavedBadge')}
                            </span>
                          )}
                          {pl.status === 'failed' && (
                            <span className="ext-badge error-badge">
                              {t('settings.pluginFailedBadge')}
                            </span>
                          )}
                        </strong>
                        <div className="extension-row-sub">
                          {pl.id} · {pl.capabilities.join(', ')}
                        </div>
                      </div>
                      <div className="ext-card-actions">
                        <button
                          type="button"
                          role="switch"
                          className={`toggle-pill${pl.enabled ? ' on' : ''}`}
                          aria-checked={pl.enabled}
                          aria-label={pl.name}
                          onClick={() => void onTogglePlugin(pl.id, !pl.enabled)}
                        >
                          <span className="toggle-knob" />
                        </button>
                        <button
                          type="button"
                          className="icon-btn"
                          onClick={() => void handleOpenDiagnostics(pl.id)}
                          title={t('settings.pluginDiagnostics')}
                          aria-label={t('settings.pluginDiagnostics')}
                        >
                          <Terminal size={14} strokeWidth={1.8} />
                        </button>
                        <button
                          type="button"
                          className="icon-btn"
                          onClick={() => void onUninstallPlugin(pl.id)}
                          title={t('downloads.action.remove')}
                          aria-label={t('downloads.action.remove')}
                        >
                          <Trash2 size={14} strokeWidth={1.8} />
                        </button>
                      </div>
                    </div>

                    {pl.status === 'failed' && pl.error && (
                      <div className="download-error-msg" style={{ whiteSpace: 'normal' }}>
                        {pl.error}
                      </div>
                    )}

                    {pl.networkDomains.length > 0 && (
                      <div className="extension-row-sub">
                        {t('settings.pluginDomains', {
                          domains: pl.networkDomains.join(', '),
                        })}
                      </div>
                    )}

                    {pl.hasAuth && (
                      <div className="setting-inline" style={{ marginTop: 8 }}>
                        <KeyRound size={14} strokeWidth={1.8} style={{ opacity: 0.7 }} />
                        <input
                          type="password"
                          className="text-input"
                          placeholder={
                            pl.hasCredential
                              ? t('settings.pluginTokenSavedPlaceholder')
                              : t('settings.pluginCredentialPlaceholder')
                          }
                          value={pluginTokens[pl.id] ?? ''}
                          onChange={(e) =>
                            setPluginTokens((prev) => ({ ...prev, [pl.id]: e.target.value }))
                          }
                        />
                        <button
                          type="button"
                          className="btn-secondary"
                          disabled={!(pluginTokens[pl.id] ?? '').trim()}
                          onClick={() => {
                            const val = (pluginTokens[pl.id] ?? '').trim();
                            if (!val) return;
                            void onSetPluginCredential(pl.id, val).then((ok) => {
                              if (ok !== false) {
                                setPluginTokens((prev) => ({ ...prev, [pl.id]: '' }));
                              }
                            });
                          }}
                        >
                          {t('settings.pluginSaveToken')}
                        </button>
                        {pl.hasCredential && (
                          <button
                            type="button"
                            className="btn-secondary"
                            onClick={() => void onSetPluginCredential(pl.id, null)}
                          >
                            {t('downloads.action.remove')}
                          </button>
                        )}
                      </div>
                    )}

                    {diagPluginId === pl.id && (
                      <pre className="resolver-test-pre" style={{ marginTop: 8 }}>
                        {diagLines.length > 0 ? diagLines.join('\n') : t('settings.pluginNoLogs')}
                      </pre>
                    )}
                  </div>
                ))}
              </div>
            )}
          </div>
        </details>

        {/* Advanced 5: Open API & Sync Status */}
        <details className="settings-advanced-group" data-testid="advanced-group-openapi">
          <summary className="settings-advanced-summary">
            <ChevronRight size={15} strokeWidth={2.2} className="settings-advanced-chevron" />
            <span className="settings-advanced-title">{t('settings.sectionOpenApi')}</span>
          </summary>
          <div className="settings-advanced-body">
            <div className="settings-footer" style={{ marginTop: 0 }}>
              <div>
                {t('settings.footerSources', {
                  ready: sources.healthySources,
                  total: sources.totalScripts,
                })}
              </div>
              <div className="settings-footer-row">
                <span>{t('settings.footerOpenApi', { url: openApiUrl })}</span>
                {openApiToken && (
                  <button
                    type="button"
                    className="btn-secondary"
                    style={{ height: 28, padding: '0 10px', fontSize: 12 }}
                    onClick={() => void handleCopyToken()}
                    data-testid="copy-openapi-token"
                  >
                    {tokenCopied ? t('settings.tokenCopied') : t('settings.copyToken')}
                  </button>
                )}
              </div>
            </div>
          </div>
        </details>
      </div>
    </section>
  );
}
