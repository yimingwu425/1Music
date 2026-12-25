import { useMemo, useState } from 'react';
import {
  Download,
  FolderOpen,
  FolderPlus,
  ListEnd,
  ListPlus,
  Music,
  Pause,
  Play,
  RotateCcw,
  Trash2,
} from 'lucide-react';
import {
  api,
  formatBytes,
  formatSpeed,
  qualityLabel,
  type DownloadStatus,
  type DownloadTask,
  type Track,
} from '../api/client';
import type { TranslationKey } from '../i18n';

type DownloadFilter = 'all' | 'active' | 'completed' | 'failed';

const ACTIVE_STATUSES = new Set<DownloadStatus>(['waiting', 'running', 'tagging', 'paused']);
const IN_PROGRESS_KPI_STATUSES = new Set<DownloadStatus>(['waiting', 'running', 'tagging']);

export interface DownloadViewProps {
  downloads: DownloadTask[];
  onPlay: (track: Track, queue: Track[]) => void;
  onPlayNext?: (track: Track) => void;
  onAddToQueue?: (track: Track) => void;
  onAddToPlaylist?: (tracks: Track[]) => void;
  onNotifyError: (msg: string) => void;
  onGoSearch: () => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function DownloadView({
  downloads,
  onPlay,
  onPlayNext,
  onAddToQueue,
  onAddToPlaylist,
  onNotifyError,
  onGoSearch,
  t,
}: DownloadViewProps) {
  const [filter, setFilter] = useState<DownloadFilter>('all');

  const counts = useMemo(() => {
    let active = 0;
    let completed = 0;
    let failed = 0;
    for (const task of downloads) {
      if (task.status === 'completed') {
        completed++;
      } else if (task.status === 'error') {
        failed++;
      } else if (IN_PROGRESS_KPI_STATUSES.has(task.status)) {
        active++;
      }
    }
    return { active, completed, failed };
  }, [downloads]);

  const completedTracks = useMemo(
    () => downloads.filter((d) => d.status === 'completed').map((d) => d.track),
    [downloads],
  );

  const filtered = useMemo(() => {
    if (filter === 'active') {
      return downloads.filter((d) => ACTIVE_STATUSES.has(d.status));
    }
    if (filter === 'completed') {
      return downloads.filter((d) => d.status === 'completed');
    }
    if (filter === 'failed') {
      return downloads.filter((d) => d.status === 'error');
    }
    return downloads;
  }, [downloads, filter]);

  const runAction = (promise: Promise<unknown>) => {
    void promise.catch((err) => {
      onNotifyError(err instanceof Error ? err.message : String(err));
    });
  };

  const handleClearCompleted = () => {
    const ids = downloads.filter((d) => d.status === 'completed').map((d) => d.id);
    if (ids.length === 0) return;
    runAction(api.removeDownloads(ids));
  };

  const renderProgressMeta = (task: DownloadTask) => {
    if (task.status === 'running') {
      const speed = formatSpeed(task.speedBps);
      const done = formatBytes(task.downloadedBytes);
      const total = formatBytes(task.totalBytes);
      const bytesPart = done && total ? `${done} / ${total}` : done || `${Math.round(task.progress)}%`;
      return speed ? `${speed} · ${bytesPart}` : bytesPart;
    }
    const statusText = t(`downloads.status.${task.status}` as TranslationKey);
    if (task.status === 'completed' && task.totalBytes > 0) {
      return `${statusText} · ${formatBytes(task.totalBytes)}`;
    }
    return statusText;
  };

  return (
    <section aria-label={t('downloads.title')}>
      <div className="page-header">
        <h1 className="page-title">{t('downloads.title')}</h1>
      </div>

      <div className="kpi-strip" data-testid="downloads-kpi-strip">
        <div>
          <div className="kpi-value tabular" data-testid="kpi-active">
            {counts.active}
          </div>
          <div className="kpi-label">{t('downloads.kpiActive')}</div>
        </div>
        <div>
          <div className="kpi-value tabular" data-testid="kpi-completed">
            {counts.completed}
          </div>
          <div className="kpi-label">{t('downloads.kpiCompleted')}</div>
        </div>
        <div>
          <div className="kpi-value tabular" data-testid="kpi-failed">
            {counts.failed}
          </div>
          <div className="kpi-label">{t('downloads.kpiFailed')}</div>
        </div>
      </div>

      <div className="search-toolbar" style={{ marginTop: 0 }}>
        <div className="pill-group" role="tablist" aria-label="Download filters">
          <button
            type="button"
            role="tab"
            aria-selected={filter === 'all'}
            className={`filter-pill${filter === 'all' ? ' active' : ''}`}
            onClick={() => setFilter('all')}
            data-testid="downloads-filter-all"
          >
            {t('downloads.filterAll')}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={filter === 'active'}
            className={`filter-pill${filter === 'active' ? ' active' : ''}`}
            onClick={() => setFilter('active')}
            data-testid="downloads-filter-active"
          >
            {t('downloads.filterActive')}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={filter === 'completed'}
            className={`filter-pill${filter === 'completed' ? ' active' : ''}`}
            onClick={() => setFilter('completed')}
            data-testid="downloads-filter-completed"
          >
            {t('downloads.filterCompleted')}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={filter === 'failed'}
            className={`filter-pill${filter === 'failed' ? ' active' : ''}`}
            onClick={() => setFilter('failed')}
            data-testid="downloads-filter-failed"
          >
            {t('downloads.filterFailed')}
            {counts.failed > 0 ? ` (${counts.failed})` : ''}
          </button>
        </div>

        {counts.completed > 0 && (
          <button
            type="button"
            className="btn-ghost"
            onClick={handleClearCompleted}
            data-testid="downloads-clear-completed"
          >
            <Trash2 size={14} strokeWidth={1.75} />
            {t('downloads.clearCompleted')}
          </button>
        )}
      </div>

      {downloads.length === 0 ? (
        <div className="empty-stage" data-testid="downloads-empty">
          <Download size={36} strokeWidth={1.4} />
          <h2 className="empty-stage-title">{t('downloads.emptyTitle')}</h2>
          <button
            type="button"
            className="btn-primary"
            onClick={onGoSearch}
            data-testid="downloads-empty-cta"
          >
            {t('downloads.emptyCta')}
          </button>
        </div>
      ) : filtered.length === 0 ? (
        <div className="empty-stage">
          <h2 className="empty-stage-title">{t('downloads.emptyTitle')}</h2>
        </div>
      ) : (
        <div className="track-list" role="list">
          {filtered.map((task) => {
            const pct = Math.max(0, Math.min(100, Number.isFinite(task.progress) ? task.progress : 0));
            const showBar = ACTIVE_STATUSES.has(task.status);
            const displayQuality = task.resolvedQuality ?? task.targetQuality;

            return (
              <div
                key={task.id}
                role="listitem"
                className="download-row"
                onDoubleClick={() => {
                  if (task.status === 'completed') {
                    onPlay(task.track, completedTracks);
                  }
                }}
                data-testid="download-row"
              >
                <div className="track-cover">
                  {task.track.picUrl ? (
                    <img src={task.track.picUrl} alt={task.track.name} loading="lazy" />
                  ) : (
                    <Music size={18} strokeWidth={1.6} />
                  )}
                </div>

                <div className="track-title-col">
                  <div className="track-name" title={task.track.name}>
                    {task.track.name}
                  </div>
                  <div className="track-singer" title={task.track.singer}>
                    {task.track.singer}
                  </div>
                  {task.status === 'error' && task.errorMessage && (
                    <div className="download-error-msg" title={task.errorMessage}>
                      {task.errorMessage}
                    </div>
                  )}
                </div>

                <div style={{ minWidth: 0 }}>
                  <span className="quality-tag">{qualityLabel(displayQuality)}</span>
                  {task.resolvedSourceName && (
                    <div
                      className="track-singer"
                      style={{ fontSize: 11, marginTop: 3 }}
                      title={task.resolvedSourceName}
                    >
                      {task.resolvedSourceName}
                    </div>
                  )}
                </div>

                <div style={{ minWidth: 0 }}>
                  <div
                    className="tabular"
                    style={{
                      fontSize: 12,
                      color: task.status === 'error' ? 'var(--error-fg)' : 'var(--muted)',
                      whiteSpace: 'nowrap',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                    }}
                  >
                    {renderProgressMeta(task)}
                  </div>
                  {showBar && (
                    <div className="progress-track" aria-label={`${Math.round(pct)}%`}>
                      <div className="progress-fill" style={{ width: `${pct}%` }} />
                    </div>
                  )}
                </div>

                <div className="track-actions">
                  {(task.status === 'running' || task.status === 'waiting') && (
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => runAction(api.pauseDownload(task.id))}
                      title={t('downloads.action.pause')}
                      aria-label={t('downloads.action.pause')}
                      data-testid="download-pause-btn"
                    >
                      <Pause size={15} strokeWidth={1.75} />
                    </button>
                  )}

                  {task.status === 'paused' && (
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => runAction(api.resumeDownload(task.id))}
                      title={t('downloads.action.resume')}
                      aria-label={t('downloads.action.resume')}
                      data-testid="download-resume-btn"
                    >
                      <Play size={15} strokeWidth={1.75} />
                    </button>
                  )}

                  {task.status === 'error' && (
                    <button
                      type="button"
                      className="icon-btn"
                      onClick={() => runAction(api.resumeDownload(task.id))}
                      title={t('downloads.action.retry')}
                      aria-label={t('downloads.action.retry')}
                      data-testid="download-retry-btn"
                    >
                      <RotateCcw size={15} strokeWidth={1.75} />
                    </button>
                  )}

                  {task.status === 'completed' && (
                    <>
                      <button
                        type="button"
                        className="icon-btn"
                        onClick={() => onPlay(task.track, completedTracks)}
                        title={t('downloads.action.play')}
                        aria-label={t('downloads.action.play')}
                        data-testid="download-play-btn"
                      >
                        <Play size={15} strokeWidth={1.9} fill="currentColor" />
                      </button>
                      {onPlayNext && (
                        <button
                          type="button"
                          className="icon-btn"
                          onClick={() => onPlayNext(task.track)}
                          title={t('track.playNext')}
                          aria-label={t('track.playNext')}
                          data-testid="download-play-next-btn"
                        >
                          <ListPlus size={15} strokeWidth={1.8} />
                        </button>
                      )}
                      {onAddToQueue && (
                        <button
                          type="button"
                          className="icon-btn"
                          onClick={() => onAddToQueue(task.track)}
                          title={t('track.addToQueue')}
                          aria-label={t('track.addToQueue')}
                          data-testid="download-add-queue-btn"
                        >
                          <ListEnd size={15} strokeWidth={1.8} />
                        </button>
                      )}
                      {onAddToPlaylist && (
                        <button
                          type="button"
                          className="icon-btn"
                          onClick={() => onAddToPlaylist([task.track])}
                          title={t('track.addToPlaylist')}
                          aria-label={t('track.addToPlaylist')}
                          data-testid="download-add-playlist-btn"
                        >
                          <FolderPlus size={15} strokeWidth={1.75} />
                        </button>
                      )}
                      <button
                        type="button"
                        className="icon-btn"
                        onClick={() => runAction(api.revealDownload(task.id))}
                        title={t('downloads.action.reveal')}
                        aria-label={t('downloads.action.reveal')}
                        data-testid="download-reveal-btn"
                      >
                        <FolderOpen size={15} strokeWidth={1.75} />
                      </button>
                    </>
                  )}

                  <button
                    type="button"
                    className="icon-btn"
                    onClick={() => runAction(api.removeDownloads([task.id]))}
                    title={t('downloads.action.remove')}
                    aria-label={t('downloads.action.remove')}
                    data-testid="download-remove-btn"
                  >
                    <Trash2 size={15} strokeWidth={1.75} />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
