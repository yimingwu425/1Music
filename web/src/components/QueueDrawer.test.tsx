import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { PlayerSnapshot, Track } from '../api/client';
import { translate } from '../i18n';
import { SharedArtworkProvider } from '../motion/SharedArtworkContext';
import { PlayBar } from './PlayBar';
import { QueueDrawer } from './QueueDrawer';

const t = (key: Parameters<typeof translate>[1], vars?: Record<string, string | number>) =>
  translate('en', key, vars);

const TRACK_A: Track = {
  id: 'kw_1',
  source: 'kw',
  songmid: '1',
  name: 'Track One',
  singer: 'Artist A',
  albumName: 'Album A',
  albumId: 'a1',
  interval: '03:20',
  durationSecs: 200,
  qualities: [{ type: 'flac' }],
};

const TRACK_B: Track = {
  ...TRACK_A,
  id: 'kw_2',
  songmid: '2',
  name: 'Track Two',
  singer: 'Artist B',
};

const TRACK_C: Track = {
  ...TRACK_A,
  id: 'kw_3',
  songmid: '3',
  name: 'Track Three',
  singer: 'Artist C',
};

const BASE_PLAYER: PlayerSnapshot = {
  status: 'playing',
  track: TRACK_A,
  lyric: { lyric: '', tlyric: '', rlyric: '', lxlyric: '' },
  progress: 30,
  duration: 200,
  volume: 0.85,
  playMode: 'listloop',
  queueIndex: 0,
  queueLen: 3,
};

describe('PlayBar playback mode & queue trigger', () => {
  it('toggles shuffle and cycles repeat modes and opens queue drawer', () => {
    const onChangePlayMode = vi.fn();
    const onToggleQueue = vi.fn();

    const { rerender } = render(
      <SharedArtworkProvider>
        <PlayBar
          mode="local"
          player={BASE_PLAYER}
          progress={30}
          duration={200}
          isSaved={false}
          playQuality="320k"
          downloadQuality="flac"
          liquidGlassEnabled
          reduceMotion
          onTogglePlay={vi.fn()}
          onPrev={vi.fn()}
          onNext={vi.fn()}
          onSeek={vi.fn()}
          onVolume={vi.fn()}
          onChangePlayQuality={vi.fn()}
          onChangeDownloadQuality={vi.fn()}
          onToggleSave={vi.fn()}
          onDownload={vi.fn()}
          onOpenDetail={vi.fn()}
          queueOpen={false}
          onToggleQueue={onToggleQueue}
          onChangePlayMode={onChangePlayMode}
          t={t}
        />
      </SharedArtworkProvider>,
    );

    expect(screen.getByTestId('playbar-queue-badge').textContent).toBe('3');

    // From listloop -> clicking Shuffle switches to shuffle
    fireEvent.click(screen.getByTestId('playbar-shuffle-btn'));
    expect(onChangePlayMode).toHaveBeenLastCalledWith('shuffle');

    // From listloop -> clicking Repeat switches to singleloop
    fireEvent.click(screen.getByTestId('playbar-repeat-btn'));
    expect(onChangePlayMode).toHaveBeenLastCalledWith('singleloop');

    // Clicking Queue button toggles drawer
    fireEvent.click(screen.getByTestId('playbar-queue-btn'));
    expect(onToggleQueue).toHaveBeenCalledTimes(1);

    // Rerender in singleloop -> clicking Repeat returns to listloop
    rerender(
      <SharedArtworkProvider>
        <PlayBar
          mode="local"
          player={{ ...BASE_PLAYER, playMode: 'singleloop' }}
          progress={30}
          duration={200}
          isSaved={false}
          playQuality="320k"
          downloadQuality="flac"
          liquidGlassEnabled
          reduceMotion
          onTogglePlay={vi.fn()}
          onPrev={vi.fn()}
          onNext={vi.fn()}
          onSeek={vi.fn()}
          onVolume={vi.fn()}
          onChangePlayQuality={vi.fn()}
          onChangeDownloadQuality={vi.fn()}
          onToggleSave={vi.fn()}
          onDownload={vi.fn()}
          onOpenDetail={vi.fn()}
          queueOpen
          onToggleQueue={onToggleQueue}
          onChangePlayMode={onChangePlayMode}
          t={t}
        />
      </SharedArtworkProvider>,
    );

    fireEvent.click(screen.getByTestId('playbar-repeat-btn'));
    expect(onChangePlayMode).toHaveBeenLastCalledWith('listloop');
  });
});

describe('QueueDrawer', () => {
  it('renders Now Playing and Up Next and supports jump, reorder, remove, clear, and backdrop close', () => {
    const onClose = vi.fn();
    const onJump = vi.fn();
    const onReorder = vi.fn();
    const onRemove = vi.fn();
    const onClear = vi.fn();

    render(
      <QueueDrawer
        open
        tracks={[TRACK_A, TRACK_B, TRACK_C]}
        queueIndex={0}
        currentTrack={TRACK_A}
        isPlaying
        liquidGlassEnabled
        reduceMotion={false}
        onClose={onClose}
        onJump={onJump}
        onReorder={onReorder}
        onRemove={onRemove}
        onClear={onClear}
        t={t}
      />,
    );

    expect(screen.getByTestId('queue-now-playing').textContent).toContain('Track One');
    expect(screen.getByTestId('queue-item-1').textContent).toContain('Track Two');
    expect(screen.getByTestId('queue-item-2').textContent).toContain('Track Three');

    // Click row jumps to index
    fireEvent.click(screen.getByTestId('queue-item-2'));
    expect(onJump).toHaveBeenCalledWith(2);

    // Move Up button reorders index 2 -> 1 without triggering jump
    fireEvent.click(screen.getByTestId('queue-move-up-2'));
    expect(onReorder).toHaveBeenCalledWith(2, 1);
    expect(onJump).toHaveBeenCalledTimes(1);

    // Keyboard Alt+ArrowDown on index 1 reorders 1 -> 2
    fireEvent.keyDown(screen.getByTestId('queue-item-1'), { key: 'ArrowDown', altKey: true });
    expect(onReorder).toHaveBeenCalledWith(1, 2);

    // Drag-and-drop index 2 onto index 1
    const dataTransfer = {
      effectAllowed: 'move',
      dropEffect: 'move',
      setData: vi.fn(),
      getData: vi.fn(() => '2'),
    };
    fireEvent.dragStart(screen.getByTestId('queue-item-2'), { dataTransfer });
    fireEvent.dragOver(screen.getByTestId('queue-item-1'), { dataTransfer });
    fireEvent.drop(screen.getByTestId('queue-item-1'), { dataTransfer });
    expect(onReorder).toHaveBeenCalledWith(2, 1);

    // Remove button removes index 1 without triggering jump
    fireEvent.click(screen.getByTestId('queue-remove-1'));
    expect(onRemove).toHaveBeenCalledWith(1);
    expect(onJump).toHaveBeenCalledTimes(1);

    // Clear button clears upcoming queue
    fireEvent.click(screen.getByTestId('queue-clear-btn'));
    expect(onClear).toHaveBeenCalledTimes(1);

    // Backdrop click closes drawer
    fireEvent.click(screen.getByTestId('queue-drawer-backdrop'));
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
