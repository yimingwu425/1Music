import { useCallback, useEffect, useRef, useState } from 'react';
import {
  CheckCircle2,
  ExternalLink,
  Loader2,
  QrCode,
  RefreshCw,
  X,
} from 'lucide-react';
import {
  api,
  safeQrDataUrl,
  type GoogleLoginSession,
  type QrLoginSession,
  type StreamingAccountStatus,
  type StreamingPlatform,
} from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from './LiquidGlass';

export interface StreamingLoginModalProps {
  platform: StreamingPlatform;
  liquidGlassEnabled: boolean;
  onClose: () => void;
  onSuccess: (account: StreamingAccountStatus) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

type QrChannel = 'netease' | 'qq' | 'wechat';

interface QrViewState {
  key: string;
  session: QrLoginSession | null;
  status: 'loading' | 'waiting' | 'scanned' | 'authorized' | 'expired' | 'rejected' | 'error';
  message: string;
}

interface GoogleViewState {
  status: 'idle' | 'launching' | 'pending' | 'authorized' | 'cancelled' | 'expired' | 'failed';
  session: GoogleLoginSession | null;
  message: string;
}

function defaultQrChannel(platform: StreamingPlatform): QrChannel {
  return platform === 'tx' ? 'qq' : 'netease';
}

export function StreamingLoginModal({
  platform,
  liquidGlassEnabled,
  onClose,
  onSuccess,
  t,
}: StreamingLoginModalProps) {
  const isGooglePlatform = platform === 'ytm';
  const [qrChannel, setQrChannel] = useState<QrChannel>(() => defaultQrChannel(platform));
  const [qrRefreshTick, setQrRefreshTick] = useState(0);
  const [qrState, setQrState] = useState<QrViewState | null>(null);

  const [googleState, setGoogleState] = useState<GoogleViewState>({
    status: 'idle',
    session: null,
    message: '',
  });

  const qrPollTimerRef = useRef<number | null>(null);
  const googlePollTimerRef = useRef<number | null>(null);
  const dialogRef = useRef<HTMLDivElement | null>(null);

  // Stabilize parent callbacks & google status in refs so playback re-renders never restart polling
  const onSuccessRef = useRef(onSuccess);
  const onCloseRef = useRef(onClose);
  const tRef = useRef(t);
  const googleStatusRef = useRef(googleState.status);
  useEffect(() => {
    onSuccessRef.current = onSuccess;
    onCloseRef.current = onClose;
    tRef.current = t;
    googleStatusRef.current = googleState.status;
  });

  const handleClose = useCallback(() => {
    if (
      isGooglePlatform &&
      (googleStatusRef.current === 'pending' || googleStatusRef.current === 'launching')
    ) {
      void api.cancelStreamingOAuth().catch(() => {});
    }
    onCloseRef.current();
  }, [isGooglePlatform]);

  // Focus dialog on mount and handle Escape / isolate Space across the entire modal
  useEffect(() => {
    const prevFocus = document.activeElement as HTMLElement | null;
    dialogRef.current?.focus();

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        handleClose();
      } else if (e.code === 'Space') {
        const target = e.target as HTMLElement | null;
        const tag = target?.tagName;
        if (tag !== 'INPUT' && tag !== 'TEXTAREA' && tag !== 'BUTTON') {
          e.preventDefault();
          e.stopPropagation();
        }
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('keydown', onKeyDown, true);
      prevFocus?.focus?.();
    };
  }, [handleClose]);

  const qrRequestKey = isGooglePlatform
    ? null
    : `${platform}:${qrChannel}:${qrRefreshTick}`;

  // QR code login flow for NetEase & QQ Music (QQ / WeChat)
  useEffect(() => {
    if (!qrRequestKey) return;
    let cancelled = false;
    let consecutiveFailures = 0;
    const clearPoll = () => {
      if (qrPollTimerRef.current !== null) {
        window.clearTimeout(qrPollTimerRef.current);
        qrPollTimerRef.current = null;
      }
    };

    const waitingMsg =
      platform === 'wy'
        ? tRef.current('streaming.qrWaitingWy')
        : qrChannel === 'wechat'
          ? tRef.current('streaming.qrWaitingWx')
          : tRef.current('streaming.qrWaitingQq');

    const schedulePoll = (sessionId: string) => {
      clearPoll();
      qrPollTimerRef.current = window.setTimeout(async () => {
        if (cancelled) return;
        try {
          const poll = await api.pollStreamingQr(sessionId);
          if (cancelled) return;
          consecutiveFailures = 0;
          if (poll.status === 'authorized') {
            if (poll.account) {
              setQrState((prev) =>
                prev && prev.key === qrRequestKey
                  ? { ...prev, status: 'authorized', message: poll.message }
                  : prev,
              );
              onSuccessRef.current(poll.account);
            } else {
              setQrState((prev) =>
                prev && prev.key === qrRequestKey
                  ? {
                      ...prev,
                      status: 'error',
                      message: poll.message || 'Authorization incomplete',
                    }
                  : prev,
              );
            }
            return;
          }
          if (poll.status === 'expired' || poll.status === 'rejected') {
            setQrState((prev) =>
              prev && prev.key === qrRequestKey
                ? {
                    ...prev,
                    status: poll.status === 'expired' ? 'expired' : 'rejected',
                    message: poll.message || tRef.current('streaming.qrExpired'),
                  }
                : prev,
            );
            return;
          }
          if (poll.status === 'scanned') {
            setQrState((prev) =>
              prev && prev.key === qrRequestKey
                ? {
                    ...prev,
                    status: 'scanned',
                    message: poll.message || tRef.current('streaming.qrScanned'),
                  }
                : prev,
            );
          } else {
            setQrState((prev) =>
              prev && prev.key === qrRequestKey
                ? { ...prev, status: 'waiting', message: waitingMsg }
                : prev,
            );
          }
          schedulePoll(sessionId);
        } catch (err) {
          if (cancelled) return;
          consecutiveFailures += 1;
          if (consecutiveFailures < 3) {
            schedulePoll(sessionId);
            return;
          }
          setQrState((prev) =>
            prev && prev.key === qrRequestKey
              ? {
                  ...prev,
                  status: 'error',
                  message: err instanceof Error ? err.message : String(err),
                }
              : prev,
          );
        }
      }, 1500);
    };

    const channelParam = platform === 'tx' ? qrChannel : 'netease';
    api
      .startStreamingQr(platform, channelParam)
      .then((session) => {
        if (cancelled) return;
        setQrState({
          key: qrRequestKey,
          session,
          status: 'waiting',
          message: waitingMsg,
        });
        schedulePoll(session.sessionId);
      })
      .catch((err) => {
        if (cancelled) return;
        setQrState({
          key: qrRequestKey,
          session: null,
          status: 'error',
          message: err instanceof Error ? err.message : String(err),
        });
      });

    return () => {
      cancelled = true;
      clearPoll();
    };
  }, [platform, qrChannel, qrRequestKey]);

  // Poll active Google Sign-In session for YouTube Music
  const activeGoogleSessionId =
    isGooglePlatform && googleState.status === 'pending'
      ? (googleState.session?.sessionId ?? null)
      : null;

  useEffect(() => {
    if (!activeGoogleSessionId) return;
    let cancelled = false;
    let consecutiveFailures = 0;
    const clearPoll = () => {
      if (googlePollTimerRef.current !== null) {
        window.clearTimeout(googlePollTimerRef.current);
        googlePollTimerRef.current = null;
      }
    };

    const schedulePoll = (sessionId: string) => {
      clearPoll();
      googlePollTimerRef.current = window.setTimeout(async () => {
        if (cancelled) return;
        try {
          const poll = await api.pollStreamingOAuth(sessionId);
          if (cancelled) return;
          consecutiveFailures = 0;
          if (poll.status === 'authorized') {
            if (poll.account) {
              setGoogleState((prev) => ({
                ...prev,
                status: 'authorized',
                message: poll.message,
              }));
              onSuccessRef.current(poll.account);
            } else {
              setGoogleState((prev) => ({
                ...prev,
                status: 'failed',
                message: poll.message || 'Authorization incomplete',
              }));
            }
            return;
          }
          if (
            poll.status === 'cancelled' ||
            poll.status === 'expired' ||
            poll.status === 'failed'
          ) {
            setGoogleState((prev) => ({
              ...prev,
              status:
                poll.status === 'cancelled'
                  ? 'cancelled'
                  : poll.status === 'expired'
                    ? 'expired'
                    : 'failed',
              message:
                poll.status === 'cancelled'
                  ? tRef.current('streaming.googleCancelled')
                  : poll.message,
            }));
            return;
          }
          schedulePoll(sessionId);
        } catch (err) {
          if (cancelled) return;
          consecutiveFailures += 1;
          if (consecutiveFailures < 3) {
            schedulePoll(sessionId);
            return;
          }
          setGoogleState((prev) => ({
            ...prev,
            status: 'failed',
            message: err instanceof Error ? err.message : String(err),
          }));
        }
      }, 1100);
    };

    schedulePoll(activeGoogleSessionId);
    return () => {
      cancelled = true;
      clearPoll();
    };
  }, [activeGoogleSessionId]);

  const handleLaunchGoogleLogin = useCallback(async () => {
    if (googleState.status === 'launching') return;
    setGoogleState({
      status: 'launching',
      session: null,
      message: tRef.current('streaming.googleLaunching'),
    });
    try {
      const session = await api.startStreamingOAuth('ytm');
      setGoogleState({
        status: 'pending',
        session,
        message: tRef.current('streaming.googleWaiting'),
      });
    } catch (err) {
      setGoogleState({
        status: 'failed',
        session: null,
        message: err instanceof Error ? err.message : String(err),
      });
    }
  }, [googleState.status]);

  const activeQr = qrRequestKey && qrState?.key === qrRequestKey ? qrState : null;
  const qrStatus = activeQr?.status ?? 'loading';
  const qrSession = activeQr?.session ?? null;
  const qrMessage = activeQr?.message ?? '';
  const qrSrc = safeQrDataUrl(qrSession?.qrImageDataUrl);
  const platformName = t(`streaming.platform.${platform}` as TranslationKey);

  return (
    <div
      ref={dialogRef}
      className="streaming-modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={t('streaming.modalTitle', { platform: platformName })}
      tabIndex={-1}
      onKeyDown={(e) => {
        if (e.code === 'Space') {
          e.stopPropagation();
        }
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) handleClose();
      }}
      data-testid="streaming-login-modal"
    >
      <LiquidGlassSurface
        enabled={liquidGlassEnabled}
        variant="card"
        interactive={false}
        className="streaming-modal-card"
      >
        <div className="streaming-modal-head">
          <div className="streaming-modal-title-row">
            <span className={`platform-dot platform-dot-${platform}`} aria-hidden="true" />
            <h2>{t('streaming.modalTitle', { platform: platformName })}</h2>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={handleClose}
            aria-label={t('common.close')}
          >
            <X size={17} strokeWidth={2} />
          </button>
        </div>

        {/* QQ Music has QQ QR vs WeChat QR switcher */}
        {platform === 'tx' && (
          <div className="segmented streaming-modal-tabs" role="tablist">
            <button
              type="button"
              role="tab"
              aria-selected={qrChannel === 'qq'}
              className={`seg-btn${qrChannel === 'qq' ? ' active' : ''}`}
              onClick={() => setQrChannel('qq')}
            >
              <QrCode size={13} strokeWidth={1.9} />
              <span>{t('streaming.tabQqQr')}</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={qrChannel === 'wechat'}
              className={`seg-btn${qrChannel === 'wechat' ? ' active' : ''}`}
              onClick={() => setQrChannel('wechat')}
            >
              <QrCode size={13} strokeWidth={1.9} />
              <span>{t('streaming.tabWechatQr')}</span>
            </button>
          </div>
        )}

        {isGooglePlatform ? (
          <div className="streaming-google-body" data-testid="streaming-google-body">
            <div className="streaming-google-badge" aria-hidden="true">
              {googleState.status === 'authorized' ? (
                <CheckCircle2 size={32} strokeWidth={2} className="streaming-google-ok" />
              ) : googleState.status === 'launching' || googleState.status === 'pending' ? (
                <Loader2 size={28} className="spin-icon" />
              ) : (
                <span className="streaming-google-g">G</span>
              )}
            </div>

            <div className="streaming-google-copy">
              <h3>{t('streaming.googleTitle')}</h3>
              <p>{t('streaming.googleDesc')}</p>
            </div>

            {googleState.message && (
              <p
                className={`streaming-qr-status${
                  googleState.status === 'failed' ? ' error' : ''
                }`}
              >
                {googleState.message}
              </p>
            )}

            <button
              type="button"
              className="btn-primary streaming-google-btn"
              disabled={googleState.status === 'launching' || googleState.status === 'authorized'}
              onClick={() => void handleLaunchGoogleLogin()}
              data-testid="streaming-google-login-btn"
            >
              {googleState.status === 'launching' ? (
                <Loader2 size={15} className="spin-icon" />
              ) : (
                <ExternalLink size={15} strokeWidth={2} />
              )}
              <span>
                {googleState.status === 'pending'
                  ? t('streaming.googleReopen')
                  : t('streaming.googleBtn')}
              </span>
            </button>
          </div>
        ) : (
          <div className="streaming-qr-body">
            <div className="streaming-qr-frame">
              {qrStatus === 'loading' ? (
                <Loader2 size={30} className="spin-icon" />
              ) : qrSrc ? (
                <img
                  src={qrSrc}
                  alt="QR Code"
                  className={`streaming-qr-img${
                    qrStatus === 'expired' || qrStatus === 'rejected' || qrStatus === 'error'
                      ? ' dimmed'
                      : ''
                  }`}
                />
              ) : (
                <QrCode size={42} strokeWidth={1.4} style={{ opacity: 0.45 }} />
              )}
              {qrStatus === 'authorized' && (
                <div className="streaming-qr-overlay">
                  <CheckCircle2 size={38} strokeWidth={2} />
                </div>
              )}
            </div>

            <p
              className={`streaming-qr-status${
                qrStatus === 'error' || qrStatus === 'rejected' ? ' error' : ''
              }`}
            >
              {qrStatus === 'loading' ? t('streaming.qrLoading') : qrMessage}
            </p>

            <button
              type="button"
              className="btn-secondary"
              disabled={qrStatus === 'loading'}
              onClick={() => setQrRefreshTick((n) => n + 1)}
            >
              <RefreshCw size={13} strokeWidth={1.9} />
              <span>{t('streaming.qrRefresh')}</span>
            </button>
          </div>
        )}
      </LiquidGlassSurface>
    </div>
  );
}
