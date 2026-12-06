import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api, type Platform, type Track } from './api/client';
import { PlayBar } from './components/PlayBar';
import { PlaybackErrorBanner } from './components/PlaybackErrorBanner';
import { Sidebar } from './components/Sidebar';
import { ToastStack } from './components/ToastStack';
import { TopBar } from './components/TopBar';
import { useAppStore } from './store/useAppStore';
import { DownloadView } from './views/DownloadView';
import { PlayDetailView } from './views/PlayDetailView';
import { SavedView } from './views/SavedView';
import { SearchView } from './views/SearchView';
import { SettingsView } from './views/SettingsView';

export function App() {
  const store = useAppStore();

  // Persistent search state preserved across tab switches
  const [searchQuery, setSearchQuery] = useState('');
  const [searchPlatform, setSearchPlatform] = useState<Platform | 'all'>('all');
  const [searchResults, setSearchResults] = useState<Track[]>([]);
  const [hasSearched, setHasSearched] = useState(false);
  const [searchLoading, setSearchLoading] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const searchSeqRef = useRef(0);
  const searchInputRef = useRef<HTMLInputElement>(null);

  const runSearch = useCallback(
    async (queryOverride?: string, platformOverride?: Platform | 'all') => {
      const q = (queryOverride ?? searchQuery).trim();
      const plat = platformOverride ?? searchPlatform;
      if (!q) return;

      const seq = ++searchSeqRef.current;
      setHasSearched(true);
      setSearchLoading(true);
      setSearchError(null);
      try {
        const res = await api.search(q, plat);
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
    [searchQuery, searchPlatform],
  );

  const { tab, setTab } = store;

  // Allow Ctrl/Cmd+K from any tab to jump to Search and focus input
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        if (tab !== 'search') {
          e.preventDefault();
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
  }, [tab, setTab]);

  const activeDownloads = useMemo(
    () =>
      store.downloads.filter(
        (d) => d.status === 'waiting' || d.status === 'running' || d.status === 'tagging',
      ).length,
    [store.downloads],
  );

  const handlePrev = useCallback(() => {
    void api.playerCommand('prev').catch(() => {});
  }, []);

  const handleNext = useCallback(() => {
    void api.playerCommand('next').catch(() => {});
  }, []);

  const handleRetry = useCallback(() => {
    void api.playerCommand('retry').catch(() => {});
  }, []);

  const currentTrackId = store.player.track?.id ?? null;
  const currentTrackSaved = currentTrackId ? store.savedIds.has(currentTrackId) : false;

  return (
    <div className="app-shell">
      <Sidebar
        tab={store.tab}
        onSelect={store.setTab}
        activeDownloads={activeDownloads}
        savedCount={store.saved.length}
        t={store.t}
      />

      <div className="main-column">
        <TopBar
          sources={store.sources}
          appearance={store.settings.appearance}
          onResync={() => void store.resyncSources()}
          onToggleTheme={store.cycleTheme}
          t={store.t}
        />

        <main className="stage-scroll">
          <div className="stage-inner">
            {store.player.status === 'failed' && store.player.failure && !store.detailOpen && (
              <PlaybackErrorBanner
                failure={store.player.failure}
                track={store.player.track}
                language={store.settings.language}
                onRetry={handleRetry}
                onResync={() => void store.resyncSources()}
                onDownload={(tr) => void store.enqueueDownloads([tr])}
                t={store.t}
              />
            )}

            {store.tab === 'search' && (
              <SearchView
                query={searchQuery}
                platform={searchPlatform}
                results={searchResults}
                hasSearched={hasSearched}
                loading={searchLoading}
                error={searchError}
                currentTrackId={currentTrackId}
                savedIds={store.savedIds}
                inputRef={searchInputRef}
                onQueryChange={setSearchQuery}
                onPlatformChange={setSearchPlatform}
                onSearch={(q, p) => void runSearch(q, p)}
                onPlay={(track, queue) => void store.playTrack(track, queue)}
                onDownload={(track) => void store.enqueueDownloads([track])}
                onDownloadBatch={(tracks) => void store.enqueueDownloads(tracks)}
                onToggleSave={(track) => void store.toggleSaveTrack(track)}
                t={store.t}
              />
            )}

            {store.tab === 'downloads' && (
              <DownloadView
                downloads={store.downloads}
                onGoSearch={() => store.setTab('search')}
                t={store.t}
              />
            )}

            {store.tab === 'saved' && (
              <SavedView
                saved={store.saved}
                currentTrackId={currentTrackId}
                onPlay={(track, queue) => void store.playTrack(track, queue)}
                onDownload={(track) => void store.enqueueDownloads([track])}
                onDownloadAll={(tracks) => void store.enqueueDownloads(tracks)}
                onUnsave={(track) => void store.toggleSaveTrack(track)}
                onGoSearch={() => store.setTab('search')}
                t={store.t}
              />
            )}

            {store.tab === 'settings' && (
              <SettingsView
                settings={store.settings}
                sources={store.sources}
                openApiUrl={store.openApiUrl}
                openApiToken={store.openApiToken}
                onUpdateSettings={store.updateSettings}
                t={store.t}
              />
            )}
          </div>
        </main>

        <PlayBar
          player={store.player}
          progress={store.localProgress}
          duration={store.localDuration}
          isSaved={currentTrackSaved}
          playQuality={store.settings.playQuality}
          downloadQuality={store.settings.downloadQuality}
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
          t={store.t}
        />
      </div>

      {store.detailOpen && store.player.track && (
        <PlayDetailView
          player={store.player}
          progress={store.localProgress}
          duration={store.localDuration}
          isSaved={currentTrackSaved}
          language={store.settings.language}
          playQuality={store.settings.playQuality}
          downloadQuality={store.settings.downloadQuality}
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
          t={store.t}
        />
      )}

      <ToastStack toasts={store.toasts} />
    </div>
  );
}
export default App;
