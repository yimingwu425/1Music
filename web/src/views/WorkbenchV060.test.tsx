import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { api, type Track, type UserPlaylistDetail, type UserPlaylistSummary } from '../api/client';
import { translate } from '../i18n';
import { LocalLibraryView } from './LocalLibraryView';
import { mergeLyrics } from '../utils/lyrics';
import { PlaylistsView } from './PlaylistsView';
import { SearchView } from './SearchView';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const t = (key: Parameters<typeof translate>[1], vars?: Record<string, string | number>) =>
  translate('zh-CN', key, vars);

const TRACK_A: Track = {
  id: 'local_a',
  source: 'local',
  songmid: 'a',
  name: 'Merry Christmas Mr. Lawrence',
  singer: '坂本龙一',
  albumName: '1996',
  albumId: 'alb_1996',
  interval: '04:46',
  durationSecs: 286,
  picUrl: null,
  qualities: [{ type: 'flac24bit', size: '54.2 MB' }],
};

const TRACK_B: Track = {
  id: 'local_b',
  source: 'local',
  songmid: 'b',
  name: 'Aqua',
  singer: '坂本龙一',
  albumName: 'BTTB',
  albumId: 'alb_bttb',
  interval: '04:32',
  durationSecs: 272,
  picUrl: null,
  qualities: [{ type: '320k', size: '10.4 MB' }],
};

describe('v0.6.0 Workbench Views & Lyric Engine', () => {
  it('merges main LRC, word-level tags, translation, and romanization cleanly', () => {
    const merged = mergeLyrics(
      '[00:05.00]<0,200>君の名は\n[00:10.50]夢灯籠\n',
      '[00:05.05]你的名字\n[00:10.52]梦灯笼\n',
      '[00:05.02]kimi no na wa\n[00:10.48]yume tourou\n',
    );
    expect(merged).toHaveLength(2);
    expect(merged[0].text).toBe('君の名は');
    expect(merged[0].trans).toBe('你的名字');
    expect(merged[0].roma).toBe('kimi no na wa');
    expect(merged[1].text).toBe('夢灯籠');
    expect(merged[1].trans).toBe('梦灯笼');
    expect(merged[1].roma).toBe('yume tourou');
  });

  it('keeps Search Focal Stage clean when history is empty and renders Recent Searches + Recently Played when populated', () => {
    const onSearch = vi.fn();
    const onQueryChange = vi.fn();
    const onRemoveSearch = vi.fn();

    const { rerender } = render(
      <SearchView
        query=""
        platform="all"
        results={[]}
        hasSearched={false}
        loading={false}
        error={null}
        currentTrackId={null}
        savedIds={new Set()}
        searchHistory={[]}
        history={[]}
        onQueryChange={onQueryChange}
        onPlatformChange={vi.fn()}
        onSearch={onSearch}
        onPlay={vi.fn()}
        onDownload={vi.fn()}
        onDownloadBatch={vi.fn()}
        onToggleSave={vi.fn()}
        t={t}
      />,
    );

    expect(screen.queryByTestId('focal-recent-searches')).toBeNull();
    expect(screen.queryByTestId('focal-recent-played')).toBeNull();

    rerender(
      <SearchView
        query=""
        platform="all"
        results={[]}
        hasSearched={false}
        loading={false}
        error={null}
        currentTrackId={null}
        savedIds={new Set()}
        searchHistory={['坂本龙一', '周杰伦']}
        history={[{ track: TRACK_A, playCount: 4, lastPlayedAt: 1000 }]}
        onQueryChange={onQueryChange}
        onPlatformChange={vi.fn()}
        onSearch={onSearch}
        onRemoveSearchHistory={onRemoveSearch}
        onClearSearchHistory={vi.fn()}
        onClearHistory={vi.fn()}
        onPlay={vi.fn()}
        onDownload={vi.fn()}
        onDownloadBatch={vi.fn()}
        onToggleSave={vi.fn()}
        t={t}
      />,
    );

    expect(screen.getByTestId('focal-recent-searches')).toBeTruthy();
    expect(screen.getByTestId('focal-recent-played').textContent).toContain(
      'Merry Christmas Mr. Lawrence',
    );
    expect(screen.getByTestId('focal-recent-played').textContent).toContain('4 次');

    fireEvent.click(screen.getAllByTestId('recent-search-pill')[0]);
    expect(onQueryChange).toHaveBeenCalledWith('坂本龙一');
    expect(onSearch).toHaveBeenCalledWith('坂本龙一', 'all');
  });

  it('renders LocalLibraryView KPI strip, drills into Albums/Artists, and opens Audio Inspector', () => {
    const onInspectAudio = vi.fn();

    render(
      <LocalLibraryView
        tracks={[TRACK_A, TRACK_B]}
        scanning={false}
        currentTrackId={null}
        savedIds={new Set()}
        onRefresh={vi.fn()}
        onPlay={vi.fn()}
        onShufflePlay={vi.fn()}
        onInspectAudio={onInspectAudio}
        onToggleSave={vi.fn()}
        onGoSearch={vi.fn()}
        t={t}
      />,
    );

    expect(screen.getByTestId('local-kpi-tracks').textContent).toBe('2');
    expect(screen.getByTestId('local-kpi-lossless').textContent).toBe('1');
    expect(screen.getByTestId('local-kpi-duration').textContent).toBe('09:18');

    fireEvent.click(screen.getAllByTestId('track-inspect-btn')[0]);
    expect(onInspectAudio).toHaveBeenCalledWith(TRACK_A);

    // Switch to Albums tab -> 2 album cards ('1996' and 'BTTB')
    fireEvent.click(screen.getByTestId('local-tab-albums'));
    const cards = screen.getAllByTestId('local-group-card');
    expect(cards).toHaveLength(2);

    // Drill into first album -> shows 1 track + back button
    fireEvent.click(cards[0]);
    expect(screen.getAllByTestId('local-track-row')).toHaveLength(1);
    fireEvent.click(screen.getByTestId('local-group-back'));
    expect(screen.getAllByTestId('local-group-card')).toHaveLength(2);
  });

  it('creates a personal playlist and navigates to playlist detail view with export controls', async () => {
    const summary: UserPlaylistSummary = {
      id: 'pl_1',
      name: '深夜钢琴',
      description: '',
      coverUrl: null,
      trackCount: 1,
      totalDurationSecs: 286,
      createdAt: 1000,
      updatedAt: 1000,
    };
    const detail: UserPlaylistDetail = {
      summary,
      tracks: [TRACK_A],
    };

    vi.spyOn(api, 'getPlaylist').mockResolvedValue(detail);
    const onCreate = vi.fn().mockResolvedValue(detail);
    const onExport = vi.fn().mockResolvedValue(undefined);

    render(
      <PlaylistsView
        mode="local"
        playlists={[]}
        currentTrackId={null}
        savedIds={new Set()}
        liquidGlassEnabled={false}
        onCreatePlaylist={onCreate}
        onRenamePlaylist={vi.fn()}
        onDeletePlaylist={vi.fn()}
        onReorderTrack={vi.fn()}
        onRemoveTrack={vi.fn()}
        onExportPlaylist={onExport}
        onImportPlaylist={vi.fn()}
        onPlay={vi.fn()}
        onShufflePlay={vi.fn()}
        onPlayNext={vi.fn()}
        onAddToQueue={vi.fn()}
        onDownload={vi.fn()}
        onToggleSave={vi.fn()}
        onGoSearch={vi.fn()}
        t={t}
      />,
    );

    fireEvent.click(screen.getByTestId('playlists-empty-cta'));
    fireEvent.change(screen.getByTestId('playlist-create-input'), {
      target: { value: '深夜钢琴' },
    });
    fireEvent.click(screen.getByTestId('playlist-create-confirm'));

    await waitFor(() => {
      expect(onCreate).toHaveBeenCalledWith('深夜钢琴');
      expect(screen.getByTestId('playlist-detail-view')).toBeTruthy();
    });

    expect(screen.getByTestId('playlist-detail-view').textContent).toContain(
      'Merry Christmas Mr. Lawrence',
    );
    fireEvent.click(screen.getByTestId('playlist-export-m3u8'));
    expect(onExport).toHaveBeenCalledWith('pl_1', 'm3u8');
  });
});
