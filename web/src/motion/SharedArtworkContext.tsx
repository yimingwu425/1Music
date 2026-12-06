import {
  useCallback,
  useEffect,
  useMemo,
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
 * 4. Imperative GPU `transform: translate3d(...) scale(...)` updates via DOM ref — zero
 *    per-frame React state updates or parent tree re-renders.
 */

interface ActiveFlight {
  key: string;
  imageUrl: string;
  from: DOMRect;
  to: DOMRect;
  fromRadius: number;
  toRadius: number;
}

export function SharedArtworkProvider({ children }: { children: ReactNode }) {
  const anchorsRef = useRef<Map<string, HTMLElement>>(new Map());
  const overlayRef = useRef<HTMLDivElement | null>(null);
  const driverRef = useRef<SpringDriver | null>(null);
  const pendingRafRef = useRef<number | null>(null);
  const busyRef = useRef(false);
  const queuedRef = useRef<(() => void) | null>(null);
  const activeFlightRef = useRef<ActiveFlight | null>(null);
  const [flight, setFlight] = useState<ActiveFlight | null>(null);
  const [hiddenKeys, setHiddenKeys] = useState<Set<string>>(() => new Set());

  const applyFlightFrame = useCallback((p: number) => {
    const el = overlayRef.current;
    const f = activeFlightRef.current;
    if (!el || !f) return;
    const dx = (f.to.left - f.from.left) * p;
    const dy = (f.to.top - f.from.top) * p;
    const sx = (f.from.width + (f.to.width - f.from.width) * p) / Math.max(1, f.from.width);
    const sy = (f.from.height + (f.to.height - f.from.height) * p) / Math.max(1, f.from.height);
    const radius = f.fromRadius + (f.toRadius - f.fromRadius) * p;
    el.style.transform = `translate3d(${dx.toFixed(2)}px, ${dy.toFixed(2)}px, 0) scale(${sx.toFixed(4)}, ${sy.toFixed(4)})`;
    el.style.borderRadius = `${(radius / Math.max(0.25, Math.min(sx, sy))).toFixed(2)}px`;
  }, []);

  useEffect(() => {
    return () => {
      if (pendingRafRef.current !== null) {
        cancelAnimationFrame(pendingRafRef.current);
        pendingRafRef.current = null;
      }
      driverRef.current?.stop();
      driverRef.current = null;
      activeFlightRef.current = null;
      queuedRef.current = null;
      busyRef.current = false;
    };
  }, []);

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
        if (pendingRafRef.current !== null) {
          cancelAnimationFrame(pendingRafRef.current);
        }
        // Wait one animation frame for target view to mount and lay out
        pendingRafRef.current = requestAnimationFrame(() => {
          pendingRafRef.current = null;
          const toRect = getRect(opts.toKey);
          if (!toRect) {
            busyRef.current = false;
            activeFlightRef.current = null;
            setFlight(null);
            setHiddenKeys(new Set());
            const next = queuedRef.current;
            queuedRef.current = null;
            next?.();
            return;
          }

          const nextFlight: ActiveFlight = {
            key: `${opts.fromKey}->${opts.toKey}`,
            imageUrl: opts.imageUrl,
            from: fromRect,
            to: toRect,
            fromRadius: opts.fromRadius ?? 12,
            toRadius: opts.toRadius ?? 16,
          };
          activeFlightRef.current = nextFlight;
          setHiddenKeys(new Set([opts.fromKey, opts.toKey]));
          setFlight(nextFlight);

          driverRef.current?.stop();
          const driver = new SpringDriver(0, (p) => {
            applyFlightFrame(p);
          });
          driverRef.current = driver;
          driver.animateTo(1, playerSettleSpring(opts.durationMs ?? 380), {
            onComplete: () => {
              activeFlightRef.current = null;
              setFlight(null);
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
    [applyFlightFrame, getRect],
  );

  const contextValue = useMemo(
    () => ({ registerAnchor, getRect, hiddenKeys, flyArtwork }),
    [registerAnchor, getRect, hiddenKeys, flyArtwork],
  );

  return (
    <SharedArtworkContext.Provider value={contextValue}>
      {children}
      {flight && (
        <div
          ref={overlayRef}
          className="shared-artwork-flight"
          aria-hidden="true"
          style={{
            position: 'fixed',
            zIndex: 450,
            pointerEvents: 'none',
            left: flight.from.left,
            top: flight.from.top,
            width: flight.from.width,
            height: flight.from.height,
            transformOrigin: '0 0',
            borderRadius: flight.fromRadius,
            overflow: 'hidden',
            willChange: 'transform, border-radius',
          }}
        >
          <img
            src={flight.imageUrl}
            alt=""
            style={{ width: '100%', height: '100%', objectFit: 'cover', display: 'block' }}
          />
        </div>
      )}
    </SharedArtworkContext.Provider>
  );
}
