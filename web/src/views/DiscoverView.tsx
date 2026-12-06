import { useEffect, useState } from 'react';
import { Disc3, Loader2, Music, Sparkles, TrendingUp } from 'lucide-react';
import { api, type CollectionSummary, type DiscoverFeed } from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from '../components/LiquidGlass';
import { useSharedArtwork } from '../motion/sharedArtworkStore';

interface DiscoverViewProps {
  liquidGlassEnabled: boolean;
  onOpenCollection: (collection: CollectionSummary, sharedKey: string) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

function formatPlayCount(count?: number | null): string {
  if (!count || count <= 0) return '';
  if (count >= 100_000_000) return `${(count / 100_000_000).toFixed(1)}亿`;
  if (count >= 10_000) return `${Math.round(count / 10_000)}万`;
  return String(count);
}

let cachedDiscoverFeed: DiscoverFeed | null = null;

export function DiscoverView({
  liquidGlassEnabled,
  onOpenCollection,
  t,
}: DiscoverViewProps) {
  const [feed, setFeed] = useState<DiscoverFeed | null>(() => cachedDiscoverFeed);
  const [loading, setLoading] = useState(!cachedDiscoverFeed);
  const [failed, setFailed] = useState(false);
  const [reloadSeq, setReloadSeq] = useState(0);
  const { registerAnchor, hiddenKeys } = useSharedArtwork();

  useEffect(() => {
    let cancelled = false;
    api
      .streamingDiscover()
      .then((data) => {
        if (!cancelled) {
          cachedDiscoverFeed = data;
          setFeed(data);
          setFailed(false);
        }
      })
      .catch(() => {
        if (!cancelled && !cachedDiscoverFeed) {
          setFailed(true);
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [reloadSeq]);

  const renderCard = (item: CollectionSummary, scopePrefix: string) => {
    const sharedKey = `${scopePrefix}-${item.source}-${item.id}`;
    const hidden = hiddenKeys.has(sharedKey);
    const plays = formatPlayCount(item.playCount);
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
            {item.coverUrl ? (
              <img src={item.coverUrl} alt={item.title} loading="lazy" />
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
      </div>

      {loading && !feed ? (
        <LiquidGlassSurface enabled={liquidGlassEnabled} variant="card" className="empty-stage">
          <Loader2 size={28} strokeWidth={1.8} className="spin-icon" />
          <p>{t('discover.loading')}</p>
        </LiquidGlassSurface>
      ) : failed && !feed ? (
        <LiquidGlassSurface enabled={liquidGlassEnabled} variant="card" className="empty-stage">
          <p>{t('discover.empty')}</p>
          <button
            type="button"
            className="btn-secondary"
            onClick={() => {
              setLoading(true);
              setFailed(false);
              setReloadSeq((n) => n + 1);
            }}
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
                          {item.coverUrl ? (
                            <img src={item.coverUrl} alt={item.title} loading="lazy" />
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

          {feed && feed.pluginCollections.length > 0 && (
            <div className="discover-block">
              <div className="discover-section-head">
                <Sparkles size={16} strokeWidth={1.9} />
                <h2>{t('discover.pluginShelf')}</h2>
              </div>
              <div className="collection-grid">
                {feed.pluginCollections.map((item) => renderCard(item, 'discover-plugin'))}
              </div>
            </div>
          )}
        </div>
      )}
    </section>
  );
}
