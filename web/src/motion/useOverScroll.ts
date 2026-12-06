import { useEffect, useRef } from 'react';
import { MELOX_SPRINGS, parabolaScrollEasing, SpringDriver } from './spring';

/**
 * Attaches iOS-style parabolic overscroll rubber-banding (SonifyOverScroll.kt)
 * to a vertical scroll container using wheel overscroll at top/bottom bounds.
 * Transforms only GPU `translateY` without triggering layout reflows.
 */
export function useOverScroll(enabled: boolean) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const contentRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!enabled) return;
    const container = containerRef.current;
    const content = contentRef.current;
    if (!container || !content) return;

    let offset = 0;
    let settleTimer: number | null = null;
    const driver = new SpringDriver(0, (v) => {
      offset = v;
      content.style.transform = Math.abs(v) > 0.25 ? `translate3d(0, ${v.toFixed(2)}px, 0)` : '';
    });

    const scheduleReturn = () => {
      if (settleTimer !== null) window.clearTimeout(settleTimer);
      settleTimer = window.setTimeout(() => {
        driver.animateTo(0, {
          stiffness: MELOX_SPRINGS.overscrollStiffness,
          dampingRatio: MELOX_SPRINGS.overscrollDamping,
          precision: 0.2,
        });
      }, 65);
    };

    const onWheel = (e: WheelEvent) => {
      if (Math.abs(e.deltaY) < 0.5) return;
      const atTop = container.scrollTop <= 0;
      const atBottom =
        container.scrollTop + container.clientHeight >= container.scrollHeight - 1;
      const pushingTop = atTop && e.deltaY < 0;
      const pushingBottom = atBottom && e.deltaY > 0;

      if (pushingTop || pushingBottom || Math.abs(offset) > 0.5) {
        driver.stop();
        const next = parabolaScrollEasing(offset, -e.deltaY * 0.42, 50, 2);
        offset = Math.max(-72, Math.min(72, next));
        content.style.transform =
          Math.abs(offset) > 0.25 ? `translate3d(0, ${offset.toFixed(2)}px, 0)` : '';
        scheduleReturn();
      }
    };

    container.addEventListener('wheel', onWheel, { passive: true });
    return () => {
      container.removeEventListener('wheel', onWheel);
      if (settleTimer !== null) window.clearTimeout(settleTimer);
      driver.stop();
      content.style.transform = '';
    };
  }, [enabled]);

  return { containerRef, contentRef };
}
