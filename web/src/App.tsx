import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  api,
  type AppMode,
  type CollectionSummary,
  type Platform,
  type StreamingAccountStatus,
  type StreamingPlatform,
  type Track,
} from './api/client';
import { LiquidGlassFilters } from './components/LiquidGlass';
import { PlayBar } from './components/PlayBar';
import { PlaybackErrorBanner } from './components/PlaybackErrorBanner';
import { QueueDrawer } from './components/QueueDrawer';
import { Sidebar } from './components/Sidebar';
import { StreamingLoginModal } from './components/StreamingLoginModal';
import { ToastStack } from './components/ToastStack';
import { TopBar } from './components/TopBar';
import { SharedArtworkProvider } from './motion/SharedArtworkContext';
import { audioReactiveEngine } from './motion/audioReactive';
import { useSharedArtwork } from './motion/sharedArtworkStore';
import { useOverScroll } from './motion/useOverScroll';
import { useAppStore } from './store/useAppStore';
import { CollectionDetailView } from './views/CollectionDetailView';
import { DiscoverView } from './views/DiscoverView';
import { DownloadView } from './views/DownloadView';
import { LocalLibraryView } from './views/LocalLibraryView';
import { PlayDetailView } from './views/PlayDetailView';
import { RankingsView } from './views/RankingsView';
import { SavedView } from './views/SavedView';
import { SearchView } from './views/SearchView';
import { SettingsView } from './views/SettingsView';
import { StreamingLibraryView } from './views/StreamingLibraryView';

function AppInner() {
  const store = useAppStore();
  const { flyArtwork } = useSharedArtwork();

  // Persistent search state preserved across tab switches
  const [searchQuery, setSearchQuery] = useState('');
  const [searchPlatform, setSearchPlatform] = useState<Platform | 'all'>('all');
  const [searchResults, setSearchResults] = useState<Track[]>([]);
  const [hasSearched, setHasSearched] = useState(false);
  const [searchLoading, setSearchLoading] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const searchSeqRef = useRef(0);
  const searchInputRef = useRef<HTMLInputElement>(null);

  // Official streaming account login modal (NetEase / QQ Music / YouTube Music)
  const [loginModalPlatform, setLoginModalPlatform] = useState<StreamingPlatform | null>(null);

  // Active streaming collection detail (playlist / chart) with FLIP return anchor
  const [activeCollection, setActiveCollection] = useState<{
    collection: CollectionSummary;
    fromKey: string;
    heroKey: string;
  } | null>(null);

  // Background App Shell recede stage (MeloXPlayerRecede: scale + sink + corner radius + black stage)
  const stageBackdropRef = useRef<HTMLDivElement | null>(null);
  const appShellRef = useRef<HTMLDivElement | null>(null);
  const shellScrimRef = useRef<HTMLDivElement | null>(null);

  const handleDetailTransitionProgress = useCallback(
    (p: number) => {
      const shell = appShellRef.current;
      const backdrop = stageBackdropRef.current;
      const scrim = shellScrimRef.current;
      if (!shell) return;
      if (p <= 0.001) {
        shell.style.transform = '';
        shell.style.borderRadius = '';
        if (backdrop) backdrop.style.background = '';
        if (scrim) scrim.style.opacity = '0';
        return;
      }
      const scaleX = 1 - (1 - 0.91) * p;
      const scaleY = 1 - (1 - 0.93) * p;
      const sinkY = 22 * p;
      const radius = 20 * p;
      shell.style.transform = `translate3d(0, ${sinkY.toFixed(2)}px, 0) scale(${scaleX.toFixed(4)}, ${scaleY.toFixed(4)})`;
      shell.style.borderRadius = `${radius.toFixed(1)}px`;
      if (backdrop) backdrop.style.background = '#000000';
      if (scrim) scrim.style.opacity = (0.26 * p).toFixed(3);
    },
    [],
  );

  // Parabolic iOS overscroll damping on the main content scroll container
  const { containerRef: scrollContainerRef, contentRef: scrollContentRef } = useOverScroll(
    !store.settings.reduceMotion,
  );

  const hasEnabledSearchPlugin = useMemo(
    () => store.plugins.some((p) => p.enabled && p.capabilities.includes('search')),
    [store.plugins],
  );

  const isStreamingMode = store.settings.appMode === 'streaming';
  const effectiveSearchPlatform: Platform | 'all' = useMemo(() => {
    if (isStreamingMode) {
      return searchPlatform === 'wy' || searchPlatform === 'tx' || searchPlatform === 'ytm'
        ? searchPlatform
        : 'all';
    }
    if (searchPlatform === 'ytm') return 'all';
    if (searchPlatform === 'plugin' && !hasEnabledSearchPlugin) return 'all';
    return searchPlatform;
  }, [hasEnabledSearchPlugin, isStreamingMode, searchPlatform]);

  const runSearch = useCallback(
    async (queryOverride?: string, platformOverride?: Platform | 'all') => {
      const q = (queryOverride ?? searchQuery).trim();
      const plat = platformOverride ?? effectiveSearchPlatform;
      if (!q) return;

      const seq = ++searchSeqRef.current;
      setHasSearched(true);
      setSearchLoading(true);
      setSearchError(null);
      try {
        const res = await api.search(q, plat, 1, 25, store.settings.appMode);
        if (seq !== searchSeqRef.current) return;
        setSearchResults(res.tracks);
      } catch (err) {
        if (seq !== searchSeqRef.current) return;
        setSearchResults([]);
        setSearchError(err instanceof Error ? err.message : String(err));
      } finally {
        if (seq === searchSeqRef.current) {
          setSearchLoading(false);
        }
      }
    },
    [searchQuery, effectiveSearchPlatform, store.settings.appMode],
  );

  const { tab, setTab, switchAppMode, pushToast, refreshStreamingAccounts, t } = store;

  const handleSwitchMode = useCallback(
    async (nextMode: AppMode) => {
      searchSeqRef.current += 1;
      setActiveCollection(null);
      setSearchPlatform('all');
      setSearchResults([]);
      setHasSearched(false);
      setSearchError(null);
      setSearchLoading(false);
      await switchAppMode(nextMode);
    },
    [switchAppMode],
  );

  const handleOpenLogin = useCallback((p: StreamingPlatform) => {
    setLoginModalPlatform(p);
  }, []);

  const handleCloseLoginModal = useCallback(() => {
    setLoginModalPlatform(null);
  }, []);

  const handleStreamingLoginSuccess = useCallback(
    (account: StreamingAccountStatus) => {
      setLoginModalPlatform(null);
      const platformLabel = t(`streaming.platform.${account.platform}`);
      pushToast(
        t('streaming.loginSuccess', {
          platform: account.nickname ? `${platformLabel} (${account.nickname})` : platformLabel,
        }),
        'info',
      );
      void refreshStreamingAccounts();
    },
    [pushToast, refreshStreamingAccounts, t],
  );

  const handleSelectTab = useCallback(
    (next: typeof tab) => {
      setActiveCollection(null);
      setTab(next);
    },
    [setTab],
  );

  const handleOpenCollection = useCallback(
    (collection: CollectionSummary, fromKey: string) => {
      const heroKey = `collection-hero-${collection.source}-${collection.id}`;
      flyArtwork({
        fromKey,
        toKey: heroKey,
        imageUrl: collection.coverUrl ?? '',
        fromRadius: 14,
        toRadius: 18,
        durationMs: 360,
        reduceMotion: store.settings.reduceMotion,
        onBeforeMeasureTarget: () => {
          setActiveCollection({ collection, fromKey, heroKey });
        },
      });
    },
    [flyArtwork, store.settings.reduceMotion],
  );

  const handleCloseCollection = useCallback(() => {
    const current = activeCollection;
    if (!current) return;
    flyArtwork({
      fromKey: current.heroKey,
      toKey: current.fromKey,
      imageUrl: current.collection.coverUrl ?? '',
      fromRadius: 18,
      toRadius: 14,
      durationMs: 340,
      reduceMotion: store.settings.reduceMotion,
      onBeforeMeasureTarget: () => {
        setActiveCollection(null);
      },
    });
  }, [activeCollection, flyArtwork, store.settings.reduceMotion]);

  // Allow Ctrl/Cmd+K from any tab to jump to Search and focus input
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        if (tab !== 'search' || activeCollection) {
          e.preventDefault();
          setActiveCollection(null);
          setTab('search');
          requestAnimationFrame(() => {
            searchInputRef.current?.focus();
            searchInputRef.current?.select();
          });
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [tab, setTab, activeCollection]);

  const activeDownloads = useMemo(
    () =>
      store.downloads.filter(
        (d) => d.status === 'waiting' || d.status === 'running' || d.status === 'tagging',
      ).length,
    [store.downloads],
  );

  const connectedAccounts = useMemo(
    () => store.streamingAccounts.filter((a) => a.loggedIn).length,
    [store.streamingAccounts],
  );

  const handlePrev = useCallback(() => {
    audioReactiveEngine.resumeIfSuspended();
    void api.playerCommand('prev').catch(() => {});
  }, []);

  const handleNext = useCallback(() => {
    audioReactiveEngine.resumeIfSuspended();
    void api.playerCommand('next').catch(() => {});
  }, []);

  const handleRetry = useCallback(() => {
    audioReactiveEngine.resumeIfSuspended();
    void api.playerCommand('retry').catch(() => {});
  }, []);

  const currentTrackId = store.player.track?.id ?? null;
  const currentTrackSaved = currentTrackId ? store.savedIds.has(currentTrackId) : false;

  return (
    <div ref={stageBackdropRef} className="app-recede-stage">
      <LiquidGlassFilters />
      <div ref={appShellRef} className="app-shell">
        <Sidebar
          mode={store.settings.appMode}
          tab={store.tab}
          onSelect={handleSelectTab}
          onSwitchMode={(m) => void handleSwitchMode(m)}
          activeDownloads={activeDownloads}
          savedCount={store.saved.length}
          localCount={store.localTracks.length}
          connectedAccounts={connectedAccounts}
          liquidGlassEnabled={store.settings.liquidGlassEnabled}
          t={store.t}
        />

        <div className="main-column">
          <TopBar
            mode={store.settings.appMode}
            sources={store.sources}
            connectedAccounts={connectedAccounts}
            appearance={store.settings.appearance}
            onResync={() => void store.resyncSources()}
            onOpenLibrary={() => handleSelectTab('library')}
            onToggleTheme={store.cycleTheme}
            t={store.t}
          />

          <main ref={scrollContainerRef} className="stage-scroll">
            <div ref={scrollContentRef} className="stage-inner">
              {store.player.status === 'failed' && store.player.failure && !store.detailOpen && (
                <PlaybackErrorBanner
                  mode={store.settings.appMode}
                  failure={store.player.failure}
                  track={store.player.track}
                  language={store.settings.language}
                  onRetry={handleRetry}
                  onResync={() => void store.resyncSources()}
                  onDownload={(tr) => void store.enqueueDownloads([tr])}
                  onOpenLogin={handleOpenLogin}
                  t={store.t}
                />
              )}

              {activeCollection ? (
                <CollectionDetailView
                  mode={store.settings.appMode}
                  collection={activeCollection.collection}
                  heroSharedKey={activeCollection.heroKey}
                  currentTrackId={currentTrackId}
                  savedIds={store.savedIds}
                  liquidGlassEnabled={store.settings.liquidGlassEnabled}
                  onBack={handleCloseCollection}
                  onPlay={(track, queue) => void store.playTrack(track, queue)}
                  onPlayNext={(track) => void store.enqueueNext([track])}
                  onAddToQueue={(track) => void store.appendToQueue([track])}
                  onDownload={(tracks) => void store.enqueueDownloads(tracks)}
                  onToggleSave={(track) => void store.toggleSaveTrack(track)}
                  t={store.t}
                />
              ) : (
                <>
                  {store.tab === 'library' && (
                    <StreamingLibraryView
                      accounts={store.streamingAccounts}
                      currentTrackId={currentTrackId}
                      savedIds={store.savedIds}
                      liquidGlassEnabled={store.settings.liquidGlassEnabled}
                      onOpenLogin={handleOpenLogin}
                      onLogout={store.logoutStreamingAccount}
                      onOpenCollection={handleOpenCollection}
                      onPlay={(track, queue) => void store.playTrack(track, queue)}
                      onPlayNext={(track) => void store.enqueueNext([track])}
                      onAddToQueue={(track) => void store.appendToQueue([track])}
                      onToggleSave={(track) => void store.toggleSaveTrack(track)}
                      t={store.t}
                    />
                  )}

                  {store.tab === 'discover' && (
                    <DiscoverView
                      language={store.settings.language}
                      liquidGlassEnabled={store.settings.liquidGlassEnabled}
                      onOpenCollection={handleOpenCollection}
                      t={store.t}
                    />
                  )}

                  {store.tab === 'rankings' && (
                    <RankingsView
                      liquidGlassEnabled={store.settings.liquidGlassEnabled}
                      onOpenCollection={handleOpenCollection}
                      t={store.t}
                    />
                  )}

                  {store.tab === 'local' && (
                    <LocalLibraryView
                      tracks={store.localTracks}
                      scanning={store.localScanning}
                      currentTrackId={currentTrackId}
                      savedIds={store.savedIds}
                      liquidGlassEnabled={store.settings.liquidGlassEnabled}
                      onRefresh={(force) => void store.refreshLocalTracks(force)}
                      onPlay={(track, queue) => void store.playTrack(track, queue)}
                      onPlayNext={(track) => void store.enqueueNext([track])}
                      onAddToQueue={(track) => void store.appendToQueue([track])}
                      onToggleSave={(track) => void store.toggleSaveTrack(track)}
                      onGoSearch={() => handleSelectTab('search')}
                      t={store.t}
                    />
                  )}

                  {store.tab === 'search' && (
                    <SearchView
                      query={searchQuery}
                      platform={effectiveSearchPlatform}
                      results={searchResults}
                      hasSearched={hasSearched}
                      loading={searchLoading}
                      error={searchError}
                      currentTrackId={currentTrackId}
                      savedIds={store.savedIds}
                      hasPlugins={hasEnabledSearchPlugin}
                      isStreamingMode={isStreamingMode}
                      inputRef={searchInputRef}
                      onQueryChange={setSearchQuery}
                      onPlatformChange={setSearchPlatform}
                      onSearch={(q, p) => void runSearch(q, p)}
                      onPlay={(track, queue) => void store.playTrack(track, queue)}
                      onPlayNext={(track) => void store.enqueueNext([track])}
                      onAddToQueue={(track) => void store.appendToQueue([track])}
                      onDownload={(track) => void store.enqueueDownloads([track])}
                      onDownloadBatch={(tracks) => void store.enqueueDownloads(tracks)}
                      onToggleSave={(track) => void store.toggleSaveTrack(track)}
                      t={store.t}
                    />
                  )}

                  {store.tab === 'downloads' && (
                    <DownloadView
                      downloads={store.downloads}
                      onGoSearch={() => handleSelectTab('search')}
                      t={store.t}
                    />
                  )}

                  {store.tab === 'saved' && (
                    <SavedView
                      mode={store.settings.appMode}
                      saved={store.saved}
                      currentTrackId={currentTrackId}
                      onPlay={(track, queue) => void store.playTrack(track, queue)}
                      onPlayNext={(track) => void store.enqueueNext([track])}
                      onAddToQueue={(track) => void store.appendToQueue([track])}
                      onDownload={(track) => void store.enqueueDownloads([track])}
                      onDownloadAll={(tracks) => void store.enqueueDownloads(tracks)}
                      onUnsave={(track) => void store.toggleSaveTrack(track)}
                      onGoSearch={() => handleSelectTab('search')}
                      t={store.t}
                    />
                  )}

                  {store.tab === 'settings' && (
                    <SettingsView
                      settings={store.settings}
                      sources={store.sources}
                      sourceList={store.sourceList}
                      resolvers={store.resolvers}
                      plugins={store.plugins}
                      streamingAccounts={store.streamingAccounts}
                      openApiUrl={store.openApiUrl}
                      openApiToken={store.openApiToken}
                      onUpdateSettings={store.updateSettings}
                      onChangePlayQuality={store.changePlayQuality}
                      onSwitchMode={handleSwitchMode}
                      onOpenStreamingLogin={handleOpenLogin}
                      onLogoutStreaming={store.logoutStreamingAccount}
                      onResyncSources={store.resyncSources}
                      onImportLxScript={store.importLxScript}
                      onToggleLxScript={store.toggleLxScript}
                      onDeleteLxScript={store.deleteLxScript}
                      onSaveResolver={store.saveResolverConfig}
                      onInstallPlugin={store.installPluginArchive}
                      onTogglePlugin={store.togglePlugin}
                      onUninstallPlugin={store.uninstallPlugin}
                      onSetPluginCredential={store.setPluginCredential}
                      onNotifyError={(msg) => store.pushToast(msg, 'error')}
                      t={store.t}
                    />
                  )}
                </>
              )}
            </div>
          </main>

          <PlayBar
            mode={store.settings.appMode}
            player={store.player}
            progress={store.localProgress}
            duration={store.localDuration}
            isSaved={currentTrackSaved}
            playQuality={store.settings.playQuality}
            downloadQuality={store.settings.downloadQuality}
            liquidGlassEnabled={store.settings.liquidGlassEnabled}
            reduceMotion={store.settings.reduceMotion}
            onTogglePlay={() => void store.togglePlayPause()}
            onPrev={handlePrev}
            onNext={handleNext}
            onSeek={(secs) => void store.seekTo(secs)}
            onVolume={(vol) => void store.setVolume(vol)}
            onChangePlayQuality={(q) => void store.changePlayQuality(q)}
            onChangeDownloadQuality={(q) => void store.changeDownloadQuality(q)}
            onToggleSave={(track) => void store.toggleSaveTrack(track)}
            onDownload={(track) => void store.enqueueDownloads([track])}
            onOpenDetail={() => store.setDetailOpen(true)}
            queueOpen={store.queueOpen}
            onToggleQueue={() => store.setQueueOpen((prev) => !prev)}
            onChangePlayMode={(m) => void store.setPlayMode(m)}
            t={store.t}
          />
        </div>
        <div ref={shellScrimRef} className="app-shell-recede-scrim" aria-hidden="true" />
      </div>

      {loginModalPlatform && (
        <StreamingLoginModal
          key={loginModalPlatform}
          platform={loginModalPlatform}
          liquidGlassEnabled={store.settings.liquidGlassEnabled}
          onClose={handleCloseLoginModal}
          onSuccess={handleStreamingLoginSuccess}
          t={store.t}
        />
      )}

      {store.detailOpen && store.player.track && (
        <PlayDetailView
          mode={store.settings.appMode}
          player={store.player}
          progress={store.localProgress}
          duration={store.localDuration}
          isSaved={currentTrackSaved}
          language={store.settings.language}
          playQuality={store.settings.playQuality}
          downloadQuality={store.settings.downloadQuality}
          flowingLightEnabled={store.settings.flowingLightEnabled}
          reduceMotion={store.settings.reduceMotion}
          transitionMs={store.settings.playerTransitionMs}
          onTransitionProgress={handleDetailTransitionProgress}
          onClose={() => store.setDetailOpen(false)}
          onTogglePlay={() => void store.togglePlayPause()}
          onPrev={handlePrev}
          onNext={handleNext}
          onSeek={(secs) => void store.seekTo(secs)}
          onVolume={(vol) => void store.setVolume(vol)}
          onChangePlayQuality={(q) => void store.changePlayQuality(q)}
          onChangeDownloadQuality={(q) => void store.changeDownloadQuality(q)}
          onToggleSave={(track) => void store.toggleSaveTrack(track)}
          onDownload={(track) => void store.enqueueDownloads([track])}
          onRetry={handleRetry}
          onResync={() => void store.resyncSources()}
          onOpenLogin={handleOpenLogin}
          queueOpen={store.queueOpen}
          onToggleQueue={() => store.setQueueOpen((prev) => !prev)}
          onChangePlayMode={(m) => void store.setPlayMode(m)}
          t={store.t}
        />
      )}

      <QueueDrawer
        open={store.queueOpen}
        tracks={store.queue}
        queueIndex={store.queueIndex}
        currentTrack={store.player.track}
        isPlaying={store.player.status === 'playing'}
        liquidGlassEnabled={store.settings.liquidGlassEnabled}
        reduceMotion={store.settings.reduceMotion}
        onClose={() => store.setQueueOpen(false)}
        onJump={(idx) => void store.jumpToQueueIndex(idx)}
        onReorder={(from, to) => void store.reorderQueue(from, to)}
        onRemove={(idx) => void store.removeQueueItem(idx)}
        onClear={() => void store.clearQueue()}
        t={store.t}
      />

      <ToastStack toasts={store.toasts} />
    </div>
  );
}

export function App() {
  return (
    <SharedArtworkProvider>
      <AppInner />
    </SharedArtworkProvider>
  );
}
