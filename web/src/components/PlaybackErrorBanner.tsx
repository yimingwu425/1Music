import { AlertCircle, Download, LogIn, RefreshCw, RotateCcw } from 'lucide-react';
import {
  canDownloadTrack,
  type AppMode,
  type PlaybackFailure,
  type StreamingAccountStatus,
  type StreamingPlatform,
  type Track,
} from '../api/client';
import type { Language, TranslationKey } from '../i18n';

interface PlaybackErrorBannerProps {
  failure: PlaybackFailure;
  track: Track | null;
  language: Language;
  mode?: AppMode;
  streamingAccounts?: StreamingAccountStatus[];
  isPlatformLoggedIn?: boolean;
  onRetry: () => void;
  onResync: () => void;
  onDownload: (track: Track) => void;
  onOpenLogin?: (platform: StreamingPlatform) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

function asStreamingPlatform(source?: string): StreamingPlatform | null {
  if (source === 'wy' || source === 'tx' || source === 'ytm') return source;
  return null;
}

export function PlaybackErrorBanner({
  failure,
  track,
  language,
  mode = 'local',
  streamingAccounts,
  isPlatformLoggedIn,
  onRetry,
  onResync,
  onDownload,
  onOpenLogin,
  t,
}: PlaybackErrorBannerProps) {
  const summary = language === 'en' ? failure.summaryEn : failure.summary;
  const streamingPlatform = asStreamingPlatform(track?.source);
  const isOfficialFailure =
    streamingPlatform !== null && (mode === 'streaming' || streamingPlatform === 'ytm');
  const alreadyLoggedIn =
    isPlatformLoggedIn ??
    Boolean(
      streamingPlatform &&
        streamingAccounts?.some((acc) => acc.platform === streamingPlatform && acc.loggedIn),
    );
  const showLoginCta =
    isOfficialFailure && streamingPlatform !== null && !alreadyLoggedIn && Boolean(onOpenLogin);
  const allowDownload = track !== null && canDownloadTrack(track, mode);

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
        <button
          type="button"
          className="btn-secondary"
          onClick={onRetry}
          data-testid="error-retry-btn"
        >
          <RotateCcw size={13} strokeWidth={1.8} />
          {t('player.retry')}
        </button>

        {showLoginCta && streamingPlatform && onOpenLogin ? (
          <button
            type="button"
            className="btn-primary"
            style={{ height: 32, padding: '0 12px', fontSize: 12.5 }}
            onClick={() => onOpenLogin(streamingPlatform)}
            data-testid="error-login-btn"
          >
            <LogIn size={13} strokeWidth={1.85} />
            {t('streaming.loginToPlatform', {
              platform: t(`streaming.platform.${streamingPlatform}` as TranslationKey),
            })}
          </button>
        ) : !isOfficialFailure ? (
          <button type="button" className="btn-secondary" onClick={onResync}>
            <RefreshCw size={13} strokeWidth={1.8} />
            {t('player.resync')}
          </button>
        ) : null}

        {allowDownload && track && (
          <button type="button" className="btn-ghost" onClick={() => onDownload(track)}>
            <Download size={13} strokeWidth={1.8} />
            {t('player.tryDownload')}
          </button>
        )}
      </div>
    </div>
  );
}
