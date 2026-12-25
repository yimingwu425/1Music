import { useEffect, useState } from 'react';
import { Loader2, Music } from 'lucide-react';
import {
  api,
  safeRemoteImageUrl,
  type CollectionSummary,
  type StreamingPlatform,
} from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from '../components/LiquidGlass';
import { useSharedArtwork } from '../motion/sharedArtworkStore';

interface RankingsViewProps {
  accountsSig: string;
  liquidGlassEnabled: boolean;
  onOpenCollection: (collection: CollectionSummary, sharedKey: string) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

const STREAMING_FILTERS: Array<StreamingPlatform | 'all'> = ['all', 'wy', 'tx', 'ytm'];
const cachedRankingsByPlatform = new Map<string, CollectionSummary[]>();

export function RankingsView({
  accountsSig,
  liquidGlassEnabled,
  onOpenCollection,
  t,
}: RankingsViewProps) {
  const [platform, setPlatform] = useState<StreamingPlatform | 'all'>('all');
  const [reloadSeq, setReloadSeq] = useState(0);
  const cacheKey = `${platform}:${accountsSig}`;
  const requestKey = `${cacheKey}:${reloadSeq}`;
  const [loaded, setLoaded] = useState<{
    key: string;
    rankings: CollectionSummary[];
    failed: boolean;
  } | null>(() => {
    const cached = cachedRankingsByPlatform.get(`all:${accountsSig}`);
    return cached ? { key: `all:${accountsSig}:0`, rankings: cached, failed: false } : null;
  });
  const { registerAnchor, hiddenKeys } = useSharedArtwork();

  useEffect(() => {
    let cancelled = false;
    api
      .streamingRankings(platform)
      .then((res) => {
        if (!cancelled) {
          for (const key of Array.from(cachedRankingsByPlatform.keys())) {
            if (!key.endsWith(`:${accountsSig}`)) {
              cachedRankingsByPlatform.delete(key);
            }
          }
          if (res.rankings.length > 0) {
            cachedRankingsByPlatform.set(cacheKey, res.rankings);
          }
          setLoaded({ key: requestKey, rankings: res.rankings, failed: false });
        }
      })
      .catch(() => {
        if (!cancelled) {
          const fallback = cachedRankingsByPlatform.get(cacheKey) ?? null;
          setLoaded({ key: requestKey, rankings: fallback ?? [], failed: !fallback });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [platform, accountsSig, cacheKey, requestKey]);

  const cachedForPlatform = cachedRankingsByPlatform.get(cacheKey) ?? null;
  const rankings = loaded?.key === requestKey ? loaded.rankings : cachedForPlatform ?? [];
  const loading = loaded?.key !== requestKey && rankings.length === 0;
  const failed = loaded?.key === requestKey ? loaded.failed : false;

  return (
    <section aria-label={t('rankings.title')} data-testid="rankings-view">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t('rankings.title')}</h1>
          <p className="page-subtitle">{t('rankings.subtitle')}</p>
        </div>
        <div className="pill-group" role="tablist" aria-label={t('rankings.title')}>
          {STREAMING_FILTERS.map((p) => (
            <button
              key={p}
              type="button"
              role="tab"
              aria-selected={platform === p}
              className={`filter-pill${platform === p ? ' active' : ''}`}
              onClick={() => setPlatform(p)}
            >
              {p === 'all'
                ? t('search.allPlatforms')
                : t(`search.platform.${p}` as TranslationKey)}
            </button>
          ))}
        </div>
      </div>

      {loading ? (
        <LiquidGlassSurface
          enabled={liquidGlassEnabled}
          variant="card"
          interactive={false}
          className="empty-stage"
        >
          <Loader2 size={28} strokeWidth={1.8} className="spin-icon" />
          <p>{t('discover.loading')}</p>
        </LiquidGlassSurface>
      ) : failed || rankings.length === 0 ? (
        <LiquidGlassSurface
          enabled={liquidGlassEnabled}
          variant="card"
          interactive={false}
          className="empty-stage"
        >
          <p>{t('discover.empty')}</p>
          <button
            type="button"
            className="btn-secondary"
            onClick={() => setReloadSeq((n) => n + 1)}
          >
            {t('player.retry')}
          </button>
        </LiquidGlassSurface>
      ) : (
        <div className="collection-grid">
          {rankings.map((item) => {
            const sharedKey = `rankings-${item.source}-${item.id}`;
            const hidden = hiddenKeys.has(sharedKey);
            const safeCover = safeRemoteImageUrl(item.coverUrl);
            return (
              <button
                key={sharedKey}
                type="button"
                className="collection-card"
                onClick={() => onOpenCollection(item, sharedKey)}
              >
                <div className="collection-card-shadow">
                  <div
                    ref={(el) => registerAnchor(sharedKey, el)}
                    className="collection-card-art"
                    style={{ opacity: hidden ? 0 : 1 }}
                  >
                    {safeCover ? (
                      <img
                        src={safeCover}
                        alt={item.title}
                        loading="lazy"
                        referrerPolicy="no-referrer"
                      />
                    ) : (
                      <div className="collection-card-placeholder">
                        <Music size={30} strokeWidth={1.4} />
                      </div>
                    )}
                  </div>
                </div>
                <div className="collection-card-title" title={item.title}>
                  {item.title}
                </div>
                <div className="collection-card-sub" title={item.subtitle}>
                  {item.subtitle}
                </div>
              </button>
            );
          })}
        </div>
      )}
    </section>
  );
}
