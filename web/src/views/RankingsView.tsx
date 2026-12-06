import { useEffect, useState } from 'react';
import { Loader2, Music } from 'lucide-react';
import { api, type CollectionSummary } from '../api/client';
import type { TranslationKey } from '../i18n';
import { LiquidGlassSurface } from '../components/LiquidGlass';
import { useSharedArtwork } from '../motion/sharedArtworkStore';

interface RankingsViewProps {
  liquidGlassEnabled: boolean;
  onOpenCollection: (collection: CollectionSummary, sharedKey: string) => void;
  t: (key: TranslationKey, vars?: Record<string, string | number>) => string;
}

export function RankingsView({
  liquidGlassEnabled,
  onOpenCollection,
  t,
}: RankingsViewProps) {
  const [rankings, setRankings] = useState<CollectionSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const { registerAnchor, hiddenKeys } = useSharedArtwork();

  useEffect(() => {
    let cancelled = false;
    api
      .streamingRankings()
      .then((res) => {
        if (!cancelled) setRankings(res.rankings);
      })
      .catch(() => {
        if (!cancelled) setRankings([]);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <section aria-label={t('rankings.title')} data-testid="rankings-view">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t('rankings.title')}</h1>
          <p className="page-subtitle">{t('rankings.subtitle')}</p>
        </div>
      </div>

      {loading ? (
        <LiquidGlassSurface enabled={liquidGlassEnabled} variant="card" className="empty-stage">
          <Loader2 size={28} strokeWidth={1.8} className="spin-icon" />
          <p>{t('discover.loading')}</p>
        </LiquidGlassSurface>
      ) : (
        <div className="collection-grid">
          {rankings.map((item) => {
            const sharedKey = `rankings-${item.source}-${item.id}`;
            const hidden = hiddenKeys.has(sharedKey);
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
                    {item.coverUrl ? (
                      <img src={item.coverUrl} alt={item.title} loading="lazy" />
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
