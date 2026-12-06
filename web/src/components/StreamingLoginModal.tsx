import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import { CheckCircle2, KeyRound, Loader2, QrCode, RefreshCw, X } from 'lucide-react';
import {
  api,
  safeQrDataUrl,
  type QrLoginSession,
  type StreamingAccountStatus,
  type StreamingPlatform,
} from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from './LiquidGlass';

interface StreamingLoginModalProps {
  platform: StreamingPlatform;
  liquidGlassEnabled: boolean;
  onClose: () => void;
  onSuccess: (account: StreamingAccountStatus, method: 'qr' | 'cookie') => void;
  onLoginCookie: (
    platform: StreamingPlatform,
    cookie: string,
    visitorData?: string,
    dataSyncId?: string,
  ) => Promise<StreamingAccountStatus>;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

type AuthTab = 'qr' | 'qq_qr' | 'wechat_qr' | 'cookie';

function defaultTabFor(platform: StreamingPlatform): AuthTab {
  if (platform === 'wy') return 'qr';
  if (platform === 'tx') return 'qq_qr';
  return 'cookie';
}

export function StreamingLoginModal({
  platform,
  liquidGlassEnabled,
  onClose,
  onSuccess,
  onLoginCookie,
  t,
}: StreamingLoginModalProps) {
  const [authTab, setAuthTab] = useState<AuthTab>(() => defaultTabFor(platform));
  const [qrReloadSeq, setQrReloadSeq] = useState(0);
  const activeQrKey = authTab === 'cookie' ? null : `${platform}:${authTab}:${qrReloadSeq}`;
  const [qrState, setQrState] = useState<{
    key: string;
    session: QrLoginSession | null;
    status: 'waiting' | 'scanned' | 'expired' | 'error';
    message: string;
  } | null>(null);

  const [cookieInput, setCookieInput] = useState('');
  const [visitorData, setVisitorData] = useState('');
  const [dataSyncId, setDataSyncId] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [cookieError, setCookieError] = useState<string | null>(null);

  const pollTimerRef = useRef<number | null>(null);
  const dialogRef = useRef<HTMLDivElement | null>(null);

  // Keep callback refs fresh without restarting the QR polling effect on parent re-renders
  const onSuccessRef = useRef(onSuccess);
  const onCloseRef = useRef(onClose);
  const tRef = useRef(t);
  useEffect(() => {
    onSuccessRef.current = onSuccess;
    onCloseRef.current = onClose;
    tRef.current = t;
  }, [onSuccess, onClose, t]);

  const clearPoll = useCallback(() => {
    if (pollTimerRef.current !== null) {
      window.clearTimeout(pollTimerRef.current);
      pollTimerRef.current = null;
    }
  }, []);

  useEffect(() => {
    clearPoll();
    if (!activeQrKey || authTab === 'cookie') {
      return;
    }
    let cancelled = false;
    const channel =
      authTab === 'wechat_qr' ? 'wechat' : authTab === 'qq_qr' ? 'qq' : undefined;

    api
      .startStreamingQr(platform, channel)
      .then((session) => {
        if (cancelled) return;
        const tr = tRef.current;
        setQrState({
          key: activeQrKey,
          session,
          status: 'waiting',
          message:
            platform === 'wy'
              ? tr('streaming.qrWaitingWy')
              : authTab === 'wechat_qr'
                ? tr('streaming.qrWaitingWx')
                : tr('streaming.qrWaitingQq'),
        });

        const pollOnce = () => {
          if (cancelled) return;
          api
            .pollStreamingQr(session.sessionId)
            .then((res) => {
              if (cancelled) return;
              const trNow = tRef.current;
              if (res.status === 'authorized') {
                clearPoll();
                if (res.account) {
                  onSuccessRef.current(res.account, 'qr');
                } else {
                  setQrState({
                    key: activeQrKey,
                    session,
                    status: 'error',
                    message: trNow('streaming.qrExpired'),
                  });
                }
                return;
              }
              if (res.status === 'expired') {
                setQrState({
                  key: activeQrKey,
                  session,
                  status: 'expired',
                  message: trNow('streaming.qrExpired'),
                });
                return;
              }
              if (res.status === 'rejected') {
                setQrState({
                  key: activeQrKey,
                  session,
                  status: 'error',
                  message: res.message || trNow('streaming.qrExpired'),
                });
                return;
              }
              if (res.status === 'scanned') {
                setQrState({
                  key: activeQrKey,
                  session,
                  status: 'scanned',
                  message: trNow('streaming.qrScanned'),
                });
              }
              pollTimerRef.current = window.setTimeout(pollOnce, 2200);
            })
            .catch((err) => {
              if (cancelled) return;
              setQrState({
                key: activeQrKey,
                session,
                status: 'error',
                message: err instanceof Error ? err.message : String(err),
              });
            });
        };

        pollTimerRef.current = window.setTimeout(pollOnce, 2000);
      })
      .catch((err) => {
        if (cancelled) return;
        setQrState({
          key: activeQrKey,
          session: null,
          status: 'error',
          message: err instanceof Error ? err.message : String(err),
        });
      });

    return () => {
      cancelled = true;
      clearPoll();
    };
  }, [activeQrKey, authTab, clearPoll, platform]);

  // Focus dialog on mount, restore previous focus on unmount, and isolate Escape/Space shortcuts
  useEffect(() => {
    const previouslyFocused = document.activeElement as HTMLElement | null;
    dialogRef.current?.focus();

    const onKeyDownCapture = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopImmediatePropagation();
        onCloseRef.current();
        return;
      }
      if (e.code === 'Space') {
        const target = e.target as HTMLElement | null;
        const tag = target?.tagName;
        if (tag !== 'INPUT' && tag !== 'TEXTAREA' && tag !== 'BUTTON') {
          e.stopPropagation();
        }
      }
    };
    window.addEventListener('keydown', onKeyDownCapture, true);
    return () => {
      window.removeEventListener('keydown', onKeyDownCapture, true);
      previouslyFocused?.focus?.();
    };
  }, []);

  const currentQr = activeQrKey && qrState?.key === activeQrKey ? qrState : null;
  const qrSession = currentQr?.session ?? null;
  const safeQrSrc = safeQrDataUrl(qrSession?.qrImageDataUrl);
  const qrStatus: 'loading' | 'waiting' | 'scanned' | 'expired' | 'error' =
    currentQr?.status ?? 'loading';
  const qrMessage = currentQr?.message ?? t('streaming.qrLoading');

  const handleCookieSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = cookieInput.trim();
    if (!trimmed || submitting) return;
    setSubmitting(true);
    setCookieError(null);
    try {
      const account = await onLoginCookie(
        platform,
        trimmed,
        platform === 'ytm' ? visitorData.trim() || undefined : undefined,
        platform === 'ytm' ? dataSyncId.trim() || undefined : undefined,
      );
      onSuccessRef.current(account, 'cookie');
    } catch (err) {
      setCookieError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const platformName = t(`streaming.platform.${platform}` as TranslationKey);

  const tabs: Array<{ id: AuthTab; label: string }> =
    platform === 'wy'
      ? [
          { id: 'qr', label: t('streaming.tabQr') },
          { id: 'cookie', label: t('streaming.tabCookie') },
        ]
      : platform === 'tx'
        ? [
            { id: 'qq_qr', label: t('streaming.tabQqQr') },
            { id: 'wechat_qr', label: t('streaming.tabWechatQr') },
            { id: 'cookie', label: t('streaming.tabCookie') },
          ]
        : [{ id: 'cookie', label: t('streaming.tabCookie') }];

  const cookiePlaceholder =
    platform === 'wy'
      ? t('streaming.cookiePlaceholderWy')
      : platform === 'tx'
        ? t('streaming.cookiePlaceholderTx')
        : t('streaming.cookiePlaceholderYtm');

  return (
    <div
      ref={dialogRef}
      className="streaming-modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={t('streaming.modalTitle', { platform: platformName })}
      tabIndex={-1}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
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
            onClick={onClose}
            aria-label={t('common.close')}
          >
            <X size={17} strokeWidth={2} />
          </button>
        </div>

        {tabs.length > 1 && (
          <div className="segmented streaming-modal-tabs" role="tablist">
            {tabs.map((item) => (
              <button
                key={item.id}
                type="button"
                role="tab"
                aria-selected={authTab === item.id}
                className={`seg-btn${authTab === item.id ? ' active' : ''}`}
                onClick={() => setAuthTab(item.id)}
              >
                {item.id === 'cookie' ? (
                  <KeyRound size={13} strokeWidth={2} />
                ) : (
                  <QrCode size={13} strokeWidth={2} />
                )}
                <span>{item.label}</span>
              </button>
            ))}
          </div>
        )}

        {authTab !== 'cookie' ? (
          <div className="streaming-qr-body">
            <div className="streaming-qr-frame">
              {qrStatus === 'loading' ? (
                <Loader2 size={28} strokeWidth={1.8} className="spin-icon" />
              ) : safeQrSrc ? (
                <img
                  src={safeQrSrc}
                  alt={platformName}
                  className={
                    qrStatus === 'expired' || qrStatus === 'error'
                      ? 'streaming-qr-img dimmed'
                      : 'streaming-qr-img'
                  }
                />
              ) : (
                <QrCode size={42} strokeWidth={1.4} />
              )}
              {qrStatus === 'scanned' && (
                <div className="streaming-qr-overlay">
                  <CheckCircle2 size={32} strokeWidth={2} />
                </div>
              )}
            </div>

            <p
              className={`streaming-qr-status${
                qrStatus === 'error' || qrStatus === 'expired' ? ' error' : ''
              }`}
            >
              {qrMessage}
            </p>

            <button
              type="button"
              className="btn-secondary"
              disabled={qrStatus === 'loading'}
              onClick={() => setQrReloadSeq((n) => n + 1)}
            >
              <RefreshCw size={14} strokeWidth={1.9} />
              {t('streaming.qrRefresh')}
            </button>
          </div>
        ) : (
          <form className="streaming-cookie-form" onSubmit={(e) => void handleCookieSubmit(e)}>
            <label className="streaming-field-label" htmlFor="streaming-cookie-textarea">
              {t('streaming.cookieLabel')}
            </label>
            <textarea
              id="streaming-cookie-textarea"
              className="text-input streaming-cookie-textarea"
              rows={4}
              value={cookieInput}
              onChange={(e) => setCookieInput(e.target.value)}
              placeholder={cookiePlaceholder}
              autoFocus
              data-testid="streaming-cookie-input"
            />

            {platform === 'ytm' && (
              <>
                <p className="streaming-cookie-hint">{t('streaming.cookieHintYtm')}</p>
                <div className="streaming-extra-fields">
                  <div>
                    <label className="streaming-field-label" htmlFor="ytm-visitor-input">
                      {t('streaming.ytmVisitorLabel')}
                    </label>
                    <input
                      id="ytm-visitor-input"
                      type="text"
                      className="text-input"
                      value={visitorData}
                      onChange={(e) => setVisitorData(e.target.value)}
                      placeholder="Cgt..."
                    />
                  </div>
                  <div>
                    <label className="streaming-field-label" htmlFor="ytm-syncid-input">
                      {t('streaming.ytmSyncIdLabel')}
                    </label>
                    <input
                      id="ytm-syncid-input"
                      type="text"
                      className="text-input"
                      value={dataSyncId}
                      onChange={(e) => setDataSyncId(e.target.value)}
                      placeholder="100000000000000000000||..."
                    />
                  </div>
                </div>
              </>
            )}

            {cookieError && <div className="streaming-error-box">{cookieError}</div>}

            <div className="streaming-modal-actions">
              <button type="button" className="btn-ghost" onClick={onClose}>
                {t('common.cancel')}
              </button>
              <button
                type="submit"
                className="btn-primary"
                disabled={submitting || !cookieInput.trim()}
                data-testid="streaming-cookie-submit"
              >
                {submitting && <Loader2 size={14} className="spin-icon" />}
                {submitting ? t('streaming.cookieVerifying') : t('streaming.cookieSubmit')}
              </button>
            </div>
          </form>
        )}
      </LiquidGlassSurface>
    </div>
  );
}
