import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { PlayerSnapshot, Track } from '../api/client';
import { translate } from '../i18n';
import { SharedArtworkProvider } from '../motion/SharedArtworkContext';
import { PlayBar } from './PlayBar';
import { QueueDrawer } from './QueueDrawer';

afterEach(() => {
  cleanup();
});

const t = (key: Parameters<typeof translate>[1], vars?: Record<string, string | number>) =>
  translate('zh-CN', key, vars);

function makeTrack(id: string, name: string, singer = '周杰伦'): Track {
  return {
    id,
    source: 'wy',
    songmid: id,
    name,
    singer,
    albumName: '范特西',
    albumId: 'alb1',
    interval: '03:50',
    durationSecs: 230,
    picUrl: null,
    qualities: [{ type: 'flac' }],
  };
}

describe('QueueDrawer & PlayBar playback controls', () => {
  it('renders Now Playing, Up Next, and Earlier sections and fires jump/reorder/remove/clear callbacks', () => {
    const tracks = [
      makeTrack('t0', '爱在西元前'),
      makeTrack('t1', '简单爱'),
      makeTrack('t2', '晴天'),
      makeTrack('t3', '七里香'),
    ];
    const onClose = vi.fn();
    const onJump = vi.fn();
    const onReorder = vi.fn();
    const onRemove = vi.fn();
    const onClear = vi.fn();

    render(
      <QueueDrawer
        open={true}
        tracks={tracks}
        queueIndex={1}
        currentTrack={tracks[1]}
        isPlaying={true}
        liquidGlassEnabled={false}
        reduceMotion={true}
        onClose={onClose}
        onJump={onJump}
        onReorder={onReorder}
        onRemove={onRemove}
        onClear={onClear}
        t={t}
      />,
    );

    expect(screen.getByTestId('queue-now-playing').textContent).toContain('简单爱');
    const upNext = screen.getByTestId('queue-up-next-list');
    expect(upNext.textContent).toContain('晴天');
    expect(upNext.textContent).toContain('七里香');
    expect(screen.getByTestId('queue-earlier-list').textContent).toContain('爱在西元前');

    fireEvent.click(screen.getByTestId('queue-move-down-2'));
    expect(onReorder).toHaveBeenCalledWith(2, 3);

    fireEvent.click(screen.getByTestId('queue-remove-3'));
    expect(onRemove).toHaveBeenCalledWith(3);

    fireEvent.click(screen.getByTestId('queue-item-2'));
    expect(onJump).toHaveBeenCalledWith(2);

    fireEvent.click(screen.getByTestId('queue-clear-btn'));
    expect(onClear).toHaveBeenCalledTimes(1);

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('lists all queued tracks under Up Next (not fake Now Playing) when player is idle and saves queue as playlist', async () => {
    const tracks = [makeTrack('t1', '夜曲'), makeTrack('t2', '稻香')];
    const onJump = vi.fn();
    const onSaveAsPlaylist = vi.fn().mockResolvedValue(true);

    render(
      <QueueDrawer
        open={true}
        tracks={tracks}
        queueIndex={0}
        currentTrack={null}
        isPlaying={false}
        liquidGlassEnabled={false}
        reduceMotion={true}
        onClose={vi.fn()}
        onJump={onJump}
        onReorder={vi.fn()}
        onRemove={vi.fn()}
        onClear={vi.fn()}
        onSaveAsPlaylist={onSaveAsPlaylist}
        t={t}
      />,
    );

    expect(screen.queryByTestId('queue-now-playing')).toBeNull();
    const upNext = screen.getByTestId('queue-up-next-list');
    expect(upNext.textContent).toContain('夜曲');
    expect(upNext.textContent).toContain('稻香');

    fireEvent.click(screen.getByTestId('queue-play-first-btn'));
    expect(onJump).toHaveBeenCalledWith(0);

    fireEvent.click(screen.getByTestId('queue-save-playlist-btn'));
    const input = screen.getByTestId('queue-save-playlist-input');
    fireEvent.change(input, { target: { value: '深夜待播精选' } });
    fireEvent.click(screen.getByTestId('queue-save-playlist-confirm'));

    await waitFor(() => {
      expect(onSaveAsPlaylist).toHaveBeenCalledWith('深夜待播精选', tracks);
    });
  });

  it('toggles Shuffle, cycles Repeat, opens QueueDrawer with badge, and triggers Add to Playlist from PlayBar', () => {
    const track = makeTrack('t1', '夜曲');
    const onChangePlayMode = vi.fn();
    const onToggleQueue = vi.fn();
    const onAddToPlaylist = vi.fn();

    const basePlayer: PlayerSnapshot = {
      status: 'playing',
      track,
      lyric: { lyric: '', tlyric: '', rlyric: '', lxlyric: '' },
      progress: 12,
      duration: 230,
      volume: 0.8,
      playMode: 'listloop',
      queueIndex: 0,
      queueLen: 3,
    };

    const { rerender } = render(
      <SharedArtworkProvider>
        <PlayBar
          mode="local"
          player={basePlayer}
          queueCount={3}
          queueOpen={false}
          progress={12}
          duration={230}
          isSaved={false}
          playQuality="flac"
          downloadQuality="flac24bit"
          liquidGlassEnabled={false}
          reduceMotion={true}
          onTogglePlay={vi.fn()}
          onPrev={vi.fn()}
          onNext={vi.fn()}
          onSeek={vi.fn()}
          onVolume={vi.fn()}
          onChangePlayMode={onChangePlayMode}
          onToggleQueue={onToggleQueue}
          onAddToPlaylist={onAddToPlaylist}
          onChangePlayQuality={vi.fn()}
          onChangeDownloadQuality={vi.fn()}
          onToggleSave={vi.fn()}
          onDownload={vi.fn()}
          onOpenDetail={vi.fn()}
          t={t}
        />
      </SharedArtworkProvider>,
    );

    expect(screen.getByTestId('playbar-queue-badge').textContent).toBe('3');

    fireEvent.click(screen.getByTestId('playbar-shuffle-btn'));
    expect(onChangePlayMode).toHaveBeenLastCalledWith('shuffle');

    fireEvent.click(screen.getByTestId('playbar-repeat-btn'));
    expect(onChangePlayMode).toHaveBeenLastCalledWith('singleloop');

    rerender(
      <SharedArtworkProvider>
        <PlayBar
          mode="local"
          player={{ ...basePlayer, playMode: 'singleloop' }}
          queueCount={3}
          queueOpen={true}
          progress={12}
          duration={230}
          isSaved={false}
          playQuality="flac"
          downloadQuality="flac24bit"
          liquidGlassEnabled={false}
          reduceMotion={true}
          onTogglePlay={vi.fn()}
          onPrev={vi.fn()}
          onNext={vi.fn()}
          onSeek={vi.fn()}
          onVolume={vi.fn()}
          onChangePlayMode={onChangePlayMode}
          onToggleQueue={onToggleQueue}
          onAddToPlaylist={onAddToPlaylist}
          onChangePlayQuality={vi.fn()}
          onChangeDownloadQuality={vi.fn()}
          onToggleSave={vi.fn()}
          onDownload={vi.fn()}
          onOpenDetail={vi.fn()}
          t={t}
        />
      </SharedArtworkProvider>,
    );

    fireEvent.click(screen.getByTestId('playbar-repeat-btn'));
    expect(onChangePlayMode).toHaveBeenLastCalledWith('listloop');

    fireEvent.click(screen.getByTestId('playbar-queue-btn'));
    expect(onToggleQueue).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByTestId('playbar-add-playlist-btn'));
    expect(onAddToPlaylist).toHaveBeenCalledWith(track);
  });
});
