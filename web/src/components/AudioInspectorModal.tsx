import { useEffect, useState } from 'react';
import { AudioWaveform, Loader2, X } from 'lucide-react';
import { api, formatBytes, formatTime, type LocalAudioInspection, type Track } from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from './LiquidGlass';

export interface AudioInspectorModalProps {
  track: Track;
  liquidGlassEnabled: boolean;
  onClose: () => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function AudioInspectorModal({
  track,
  liquidGlassEnabled,
  onClose,
  t,
}: AudioInspectorModalProps) {
  const [loaded, setLoaded] = useState<{
    trackId: string;
    info: LocalAudioInspection | null;
    error: string | null;
  } | null>(null);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [onClose]);

  useEffect(() => {
    let cancelled = false;
    api
      .inspectLocalTrack(track.id)
      .then((res) => {
        if (!cancelled) {
          setLoaded({ trackId: track.id, info: res, error: null });
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setLoaded({
            trackId: track.id,
            info: null,
            error: err instanceof Error ? err.message : String(err),
          });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [track.id]);

  const loading = loaded?.trackId !== track.id;
  const info = loaded?.trackId === track.id ? loaded.info : null;
  const error = loaded?.trackId === track.id ? loaded.error : null;

  const sampleRateText = info?.sampleRateHz
    ? `${(info.sampleRateHz / 1000).toFixed(info.sampleRateHz % 1000 === 0 ? 0 : 1)} kHz`
    : '—';
  const bitDepthText = info?.bitDepth ? `${info.bitDepth}-bit` : '—';
  const channelsText = info?.channels
    ? info.channels === 2
      ? '2.0 Stereo'
      : info.channels === 1
        ? '1.0 Mono'
        : `${info.channels} ch`
    : '—';
  const bitrateVal = info?.audioBitrateKbps ?? info?.overallBitrateKbps;
  const bitrateText = bitrateVal ? `${bitrateVal} kbps` : '—';

  return (
    <div
      className="streaming-modal-backdrop"
      onClick={onClose}
      data-testid="audio-inspector-backdrop"
    >
      <LiquidGlassSurface
        enabled={liquidGlassEnabled}
        variant="card"
        interactive={false}
        role="dialog"
        aria-modal="true"
        aria-label={t('inspector.title')}
        className="streaming-modal-card workbench-modal-card"
        onClick={(e) => e.stopPropagation()}
        data-testid="audio-inspector-modal"
      >
        <div className="streaming-modal-head">
          <div className="streaming-modal-title-row">
            <AudioWaveform size={18} strokeWidth={1.75} />
            <h2>{t('inspector.title')}</h2>
          </div>
          <button
            type="button"
            className="icon-btn"
            style={{ width: 28, height: 28 }}
            onClick={onClose}
            aria-label={t('common.close')}
          >
            <X size={16} strokeWidth={1.85} />
          </button>
        </div>

        <div className="inspector-track-heading">
          <div className="inspector-track-title">{info?.title || track.name}</div>
          <div className="inspector-track-sub">
            {info?.artist || track.singer}
            {(info?.album || track.albumName) ? ` — ${info?.album || track.albumName}` : ''}
          </div>
        </div>

        {loading ? (
          <div className="inspector-loading">
            <Loader2 size={20} strokeWidth={1.8} className="spin-icon" />
            <span>{t('inspector.loading')}</span>
          </div>
        ) : error ? (
          <div className="inspector-error" role="alert">
            {error}
          </div>
        ) : info ? (
          <dl className="inspector-grid">
            <div className="inspector-cell">
              <dt>{t('inspector.format')}</dt>
              <dd className="tabular">{info.format}</dd>
            </div>
            <div className="inspector-cell">
              <dt>{t('inspector.sampleRate')}</dt>
              <dd className="tabular">{sampleRateText}</dd>
            </div>
            <div className="inspector-cell">
              <dt>{t('inspector.bitDepth')}</dt>
              <dd className="tabular">{bitDepthText}</dd>
            </div>
            <div className="inspector-cell">
              <dt>{t('inspector.bitrate')}</dt>
              <dd className="tabular">{bitrateText}</dd>
            </div>
            <div className="inspector-cell">
              <dt>{t('inspector.channels')}</dt>
              <dd className="tabular">{channelsText}</dd>
            </div>
            <div className="inspector-cell">
              <dt>{t('inspector.fileSize')}</dt>
              <dd className="tabular">{formatBytes(info.fileSizeBytes) || '—'}</dd>
            </div>
            <div className="inspector-cell">
              <dt>{t('inspector.duration')}</dt>
              <dd className="tabular">{formatTime(info.durationSecs)}</dd>
            </div>
            <div className="inspector-cell">
              <dt>{t('inspector.cover')}</dt>
              <dd>{info.hasCover ? info.coverMime || t('inspector.yes') : t('inspector.no')}</dd>
            </div>
            <div className="inspector-cell inspector-cell-wide">
              <dt>{t('inspector.embeddedLyrics')}</dt>
              <dd className="tabular">
                {info.hasEmbeddedLyrics
                  ? t('inspector.lyricLines', { n: info.lyricLines })
                  : t('inspector.no')}
              </dd>
            </div>
            <div className="inspector-cell inspector-cell-wide">
              <dt>{t('inspector.fileName')}</dt>
              <dd className="inspector-filename">{info.fileName}</dd>
            </div>
          </dl>
        ) : null}
      </LiquidGlassSurface>
    </div>
  );
}
