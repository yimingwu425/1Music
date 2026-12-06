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

let cachedRankings: CollectionSummary[] | null = null;

export function RankingsView({
  liquidGlassEnabled,
  onOpenCollection,
  t,
}: RankingsViewProps) {
  const [rankings, setRankings] = useState<CollectionSummary[]>(() => cachedRankings ?? []);
  const [loading, setLoading] = useState(!cachedRankings);
  const [failed, setFailed] = useState(false);
  const [reloadSeq, setReloadSeq] = useState(0);
  const { registerAnchor, hiddenKeys } = useSharedArtwork();

  useEffect(() => {
    let cancelled = false;
    api
      .streamingRankings()
      .then((res) => {
        if (!cancelled) {
          cachedRankings = res.rankings;
          setRankings(res.rankings);
          setFailed(false);
        }
      })
      .catch(() => {
        if (!cancelled && !cachedRankings) {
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

  return (
    <section aria-label={t('rankings.title')} data-testid="rankings-view">
      <div className="page-header">
        <div>
          <h1 className="page-title">{t('rankings.title')}</h1>
          <p className="page-subtitle">{t('rankings.subtitle')}</p>
        </div>
      </div>

      {loading && rankings.length === 0 ? (
        <LiquidGlassSurface enabled={liquidGlassEnabled} variant="card" className="empty-stage">
          <Loader2 size={28} strokeWidth={1.8} className="spin-icon" />
          <p>{t('discover.loading')}</p>
        </LiquidGlassSurface>
      ) : failed && rankings.length === 0 ? (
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
