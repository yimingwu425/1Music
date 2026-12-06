import { AlertCircle, Download, RefreshCw, RotateCcw } from 'lucide-react';
import type { PlaybackFailure, Track } from '../api/client';
import type { Language, TranslationKey } from '../i18n';

interface PlaybackErrorBannerProps {
  failure: PlaybackFailure;
  track: Track | null;
  language: Language;
  onRetry: () => void;
  onResync: () => void;
  onDownload: (track: Track) => void;
  t: (key: TranslationKey) => string;
}

export function PlaybackErrorBanner({
  failure,
  track,
  language,
  onRetry,
  onResync,
  onDownload,
  t,
}: PlaybackErrorBannerProps) {
  const summary = language === 'en' ? failure.summaryEn : failure.summary;

  return (
    <div className="error-banner" role="alert" data-testid="playback-error-banner">
      <div className="error-banner-head">
        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
          <AlertCircle size={16} strokeWidth={1.8} />
          <span>
            {t('player.failedTitle')}
            {track ? ` · ${track.name}` : ''} — {summary}
          </span>
        </span>
        <span className="tabular" style={{ fontSize: 11.5, fontFamily: 'var(--font-mono)' }}>
          {failure.code}
        </span>
      </div>

      {failure.attempts.length > 0 && (
        <div className="error-attempts">
          {failure.attempts.slice(0, 6).map((a, idx) => (
            <span key={`${a.sourceName}-${idx}`} className="error-attempt-chip">
              {a.sourceName} [{a.platform.toUpperCase()}·{a.quality}] → {a.detail}
            </span>
          ))}
        </div>
      )}

      <div className="error-actions">
        <button type="button" className="btn-secondary" onClick={onRetry} data-testid="error-retry-btn">
          <RotateCcw size={13} strokeWidth={1.8} />
          {t('player.retry')}
        </button>
        <button type="button" className="btn-secondary" onClick={onResync}>
          <RefreshCw size={13} strokeWidth={1.8} />
          {t('player.resync')}
        </button>
        {track && (
          <button type="button" className="btn-ghost" onClick={() => onDownload(track)}>
            <Download size={13} strokeWidth={1.8} />
            {t('player.tryDownload')}
          </button>
        )}
      </div>
    </div>
  );
}
