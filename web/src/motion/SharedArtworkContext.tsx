import {
  useCallback,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { SharedArtworkContext } from './sharedArtworkStore';
import { SpringDriver, playerSettleSpring } from './spring';

/**
 * MeloX-style "一镜到底" (one-shot) shared-element FLIP artwork transition manager.
 *
 * Key design principles mirrored from docs/shared-element-transition-pr.md:
 * 1. Namespaced shared keys (`discover-playlist-<id>`, `ranking-<id>`, `mini-player-artwork`)
 *    so duplicate items in different shelves never collide.
 * 2. Shadows stay outside the flying artwork layer so light themes never show a dark halo.
 * 3. Serialised transition queue (`busyRef` + queued action) so rapid re-taps never leave
 *    a previous card stranded mid-flight.
 */

interface FlyingArtworkState {
  key: string;
  imageUrl: string;
  from: DOMRect;
  to: DOMRect;
  fromRadius: number;
  toRadius: number;
  progress: number;
}

export function SharedArtworkProvider({ children }: { children: ReactNode }) {
  const anchorsRef = useRef<Map<string, HTMLElement>>(new Map());
  const driverRef = useRef<SpringDriver | null>(null);
  const busyRef = useRef(false);
  const queuedRef = useRef<(() => void) | null>(null);
  const [flying, setFlying] = useState<FlyingArtworkState | null>(null);
  const [hiddenKeys, setHiddenKeys] = useState<Set<string>>(new Set());

  const registerAnchor = useCallback((key: string, el: HTMLElement | null) => {
    if (el) {
      anchorsRef.current.set(key, el);
    } else {
      anchorsRef.current.delete(key);
    }
  }, []);

  const getRect = useCallback((key: string): DOMRect | null => {
    const el = anchorsRef.current.get(key);
    if (!el || !el.isConnected) return null;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    return rect;
  }, []);

  const flyArtwork = useCallback(
    (opts: {
      fromKey: string;
      toKey: string;
      imageUrl: string;
      fromRadius?: number;
      toRadius?: number;
      durationMs?: number;
      reduceMotion?: boolean;
      onBeforeMeasureTarget?: () => void;
    }) => {
      const execute = () => {
        const fromRect = getRect(opts.fromKey);
        opts.onBeforeMeasureTarget?.();

        if (opts.reduceMotion || !fromRect || !opts.imageUrl) {
          busyRef.current = false;
          const next = queuedRef.current;
          queuedRef.current = null;
          next?.();
          return;
        }

        busyRef.current = true;
        // Wait one animation frame for target view to mount and lay out
        requestAnimationFrame(() => {
          const toRect = getRect(opts.toKey);
          if (!toRect) {
            busyRef.current = false;
            setFlying(null);
            setHiddenKeys(new Set());
            const next = queuedRef.current;
            queuedRef.current = null;
            next?.();
            return;
          }

          const fromRadius = opts.fromRadius ?? 12;
          const toRadius = opts.toRadius ?? 16;
          setHiddenKeys(new Set([opts.fromKey, opts.toKey]));

          const initial: FlyingArtworkState = {
            key: `${opts.fromKey}->${opts.toKey}`,
            imageUrl: opts.imageUrl,
            from: fromRect,
            to: toRect,
            fromRadius,
            toRadius,
            progress: 0,
          };
          setFlying(initial);

          driverRef.current?.stop();
          const driver = new SpringDriver(0, (p) => {
            setFlying((prev) => (prev ? { ...prev, progress: p } : null));
          });
          driverRef.current = driver;
          driver.animateTo(1, playerSettleSpring(opts.durationMs ?? 380), {
            onComplete: () => {
              setFlying(null);
              setHiddenKeys(new Set());
              busyRef.current = false;
              const next = queuedRef.current;
              queuedRef.current = null;
              next?.();
            },
          });
        });
      };

      if (busyRef.current) {
        queuedRef.current = execute;
      } else {
        execute();
      }
    },
    [getRect],
  );

  return (
    <SharedArtworkContext.Provider value={{ registerAnchor, getRect, hiddenKeys, flyArtwork }}>
      {children}
      {flying && (
        <div
          className="shared-artwork-flight"
          aria-hidden="true"
          style={{
            position: 'fixed',
            zIndex: 450,
            pointerEvents: 'none',
            left: flying.from.left + (flying.to.left - flying.from.left) * flying.progress,
            top: flying.from.top + (flying.to.top - flying.from.top) * flying.progress,
            width: flying.from.width + (flying.to.width - flying.from.width) * flying.progress,
            height: flying.from.height + (flying.to.height - flying.from.height) * flying.progress,
            borderRadius:
              flying.fromRadius + (flying.toRadius - flying.fromRadius) * flying.progress,
            overflow: 'hidden',
            willChange: 'left, top, width, height, border-radius',
          }}
        >
          <img
            src={flying.imageUrl}
            alt=""
            style={{ width: '100%', height: '100%', objectFit: 'cover', display: 'block' }}
          />
        </div>
      )}
    </SharedArtworkContext.Provider>
  );
}
