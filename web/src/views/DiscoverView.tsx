import { useEffect, useState } from 'react';
import { Disc3, Loader2, Music, Sparkles, TrendingUp } from 'lucide-react';
import {
  api,
  safeRemoteImageUrl,
  type CollectionSummary,
  type DiscoverFeed,
  type StreamingPlatform,
} from '../api/client';
import type { Language, TranslationKey } from '../i18n';
import { LiquidGlassSurface } from '../components/LiquidGlass';
import { useSharedArtwork } from '../motion/sharedArtworkStore';

interface DiscoverViewProps {
  language: Language;
  liquidGlassEnabled: boolean;
  onOpenCollection: (collection: CollectionSummary, sharedKey: string) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

const STREAMING_FILTERS: Array<StreamingPlatform | 'all'> = ['all', 'wy', 'tx', 'ytm'];

function formatPlayCount(count: number | null | undefined, language: Language): string {
  if (!count || count <= 0) return '';
  if (language === 'en') {
    if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(1)}M`;
    if (count >= 1_000) return `${Math.round(count / 1_000)}K`;
    return String(count);
  }
  if (count >= 100_000_000) return `${(count / 100_000_000).toFixed(1)}亿`;
  if (count >= 10_000) return `${Math.round(count / 10_000)}万`;
  return String(count);
}

const cachedDiscoverByPlatform = new Map<string, DiscoverFeed>();

export function DiscoverView({
  language,
  liquidGlassEnabled,
  onOpenCollection,
  t,
}: DiscoverViewProps) {
  const [platform, setPlatform] = useState<StreamingPlatform | 'all'>('all');
  const [reloadSeq, setReloadSeq] = useState(0);
  const requestKey = `${platform}:${reloadSeq}`;
  const [loaded, setLoaded] = useState<{
    key: string;
    feed: DiscoverFeed | null;
    failed: boolean;
  } | null>(() => {
    const cached = cachedDiscoverByPlatform.get('all');
    return cached ? { key: 'all:0', feed: cached, failed: false } : null;
  });
  const { registerAnchor, hiddenKeys } = useSharedArtwork();

  useEffect(() => {
    let cancelled = false;
    api
      .streamingDiscover(platform)
      .then((data) => {
        if (!cancelled) {
          cachedDiscoverByPlatform.set(platform, data);
          setLoaded({ key: requestKey, feed: data, failed: false });
        }
      })
      .catch(() => {
        if (!cancelled) {
          const fallback = cachedDiscoverByPlatform.get(platform) ?? null;
          setLoaded({ key: requestKey, feed: fallback, failed: !fallback });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [platform, requestKey]);

  const cachedForPlatform = cachedDiscoverByPlatform.get(platform) ?? null;
  const feed = loaded?.key === requestKey ? loaded.feed : cachedForPlatform;
  const loading = loaded?.key !== requestKey && !feed;
  const failed = loaded?.key === requestKey ? loaded.failed : false;
  const hasAnyItems = Boolean(
    feed && (feed.featured.length > 0 || feed.playlists.length > 0 || feed.rankings.length > 0),
  );

  const renderCard = (item: CollectionSummary, scopePrefix: string) => {
    const sharedKey = `${scopePrefix}-${item.source}-${item.id}`;
    const hidden = hiddenKeys.has(sharedKey);
    const plays = formatPlayCount(item.playCount, language);
    const safeCover = safeRemoteImageUrl(item.coverUrl);
    return (
      <button
        key={sharedKey}
        type="button"
        className="collection-card"
        onClick={() => onOpenCollection(item, sharedKey)}
        data-testid={`collection-card-${item.id}`}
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
            {plays && <span className="collection-play-badge tabular">{plays}</span>}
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
  };

  return (
    <section aria-label={t('discover.title')} data-testid="discover-view">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t('discover.title')}</h1>
          <p className="page-subtitle">{t('discover.subtitle')}</p>
        </div>
        <div className="pill-group" role="tablist" aria-label={t('discover.title')}>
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
      ) : failed || !hasAnyItems ? (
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
        <div className="discover-sections">
          {feed && feed.featured.length > 0 && (
            <div className="discover-block">
              <div className="discover-section-head">
                <Sparkles size={16} strokeWidth={1.9} />
                <h2>{t('discover.featured')}</h2>
              </div>
              <div className="discover-featured-grid">
                {feed.featured.map((item) => {
                  const sharedKey = `discover-featured-${item.source}-${item.id}`;
                  const hidden = hiddenKeys.has(sharedKey);
                  const safeCover = safeRemoteImageUrl(item.coverUrl);
                  return (
                    <LiquidGlassSurface
                      key={sharedKey}
                      enabled={liquidGlassEnabled}
                      variant="card"
                      className="featured-hero-card"
                      role="button"
                      tabIndex={0}
                      onClick={() => onOpenCollection(item, sharedKey)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' || e.key === ' ') {
                          e.preventDefault();
                          onOpenCollection(item, sharedKey);
                        }
                      }}
                    >
                      <div className="featured-hero-art-wrap">
                        <div
                          ref={(el) => registerAnchor(sharedKey, el)}
                          className="featured-hero-art"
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
                            <Disc3 size={34} strokeWidth={1.4} />
                          )}
                        </div>
                      </div>
                      <div className="featured-hero-meta">
                        <span className="featured-kicker">{item.subtitle}</span>
                        <h3 className="featured-title">{item.title}</h3>
                        {item.trackCount ? (
                          <span className="featured-count tabular">
                            {t('collection.trackCount', { n: item.trackCount })}
                          </span>
                        ) : null}
                      </div>
                    </LiquidGlassSurface>
                  );
                })}
              </div>
            </div>
          )}

          {feed && feed.playlists.length > 0 && (
            <div className="discover-block">
              <div className="discover-section-head">
                <Disc3 size={16} strokeWidth={1.9} />
                <h2>{t('discover.hotPlaylists')}</h2>
              </div>
              <div className="collection-grid">
                {feed.playlists.map((item) => renderCard(item, 'discover-playlist'))}
              </div>
            </div>
          )}

          {feed && feed.rankings.length > 0 && (
            <div className="discover-block">
              <div className="discover-section-head">
                <TrendingUp size={16} strokeWidth={1.9} />
                <h2>{t('discover.topCharts')}</h2>
              </div>
              <div className="collection-grid">
                {feed.rankings.slice(0, 8).map((item) => renderCard(item, 'discover-chart'))}
              </div>
            </div>
          )}
        </div>
      )}
    </section>
  );
}
