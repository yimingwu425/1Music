import { useEffect, useRef, useState } from 'react';
import { Loader2, Pause, Play } from 'lucide-react';
import { MELOX_SPRINGS, SpringDriver } from '../motion/spring';

interface PlayPauseMorphButtonProps {
  isPlaying: boolean;
  isResolving: boolean;
  reduceMotion?: boolean;
  size?: 'bar' | 'detail';
  className?: string;
  onClick: () => void;
  testId?: string;
}

const RAPID_WINDOW_MS = 300;

/**
 * Port of MeloXTransportMotion.kt `MeloXPlayPauseMorphController`:
 * - Optimistic visual flip on click so there is zero frame lag waiting for audio state
 * - Single tap: dip to 0.72 valley, swap glyph at midpoint (0.5), spring overshoot rebound to 1.0
 * - Rapid tap (<300ms): shallow dip to 0.80 + immediate glyph swap so rapid clicks never shrink away
 * - Scale animates directly on DOM transform via SpringDriver (zero React per-frame re-renders)
 */
export function PlayPauseMorphButton({
  isPlaying,
  isResolving,
  reduceMotion = false,
  size = 'bar',
  className = '',
  onClick,
  testId,
}: PlayPauseMorphButtonProps) {
  const iconWrapRef = useRef<HTMLSpanElement | null>(null);
  const driverRef = useRef<SpringDriver | null>(null);
  const lastTapRef = useRef<number>(0);
  const targetRef = useRef<boolean>(isPlaying);
  const timerRef = useRef<number | null>(null);
  const reconcileTimerRef = useRef<number | null>(null);
  const isPlayingRef = useRef(isPlaying);
  const [displayPlaying, setDisplayPlaying] = useState(isPlaying);

  useEffect(() => {
    isPlayingRef.current = isPlaying;
  }, [isPlaying]);

  const runMorph = (nextPlaying: boolean, fromTap: boolean) => {
    targetRef.current = nextPlaying;
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }

    if (reduceMotion) {
      setDisplayPlaying(nextPlaying);
      driverRef.current?.snap(1);
      return;
    }

    const now = performance.now();
    const rapid = fromTap && now - lastTapRef.current < RAPID_WINDOW_MS;
    if (fromTap) lastTapRef.current = now;

    if (!driverRef.current) {
      driverRef.current = new SpringDriver(1, (s) => {
        if (iconWrapRef.current) {
          iconWrapRef.current.style.transform = `scale(${s.toFixed(4)})`;
        }
      });
    }
    const driver = driverRef.current;

    if (rapid) {
      setDisplayPlaying(nextPlaying);
      driver.animateTo(
        0.8,
        { stiffness: 900, dampingRatio: 0.95, precision: 0.01 },
        {
          onComplete: () => {
            driver.animateTo(1, {
              stiffness: MELOX_SPRINGS.playPauseRapidStiffness,
              dampingRatio: MELOX_SPRINGS.playPauseRapidDamping,
            });
          },
        },
      );
      return;
    }

    // Standard dip -> midpoint glyph swap -> bouncy spring rebound
    driver.animateTo(0.72, { stiffness: 780, dampingRatio: 0.95, precision: 0.015 });
    timerRef.current = window.setTimeout(() => {
      setDisplayPlaying(nextPlaying);
      driver.animateTo(1, {
        stiffness: MELOX_SPRINGS.playPauseReboundStiffness,
        dampingRatio: MELOX_SPRINGS.playPauseReboundDamping,
      });
    }, 85);
  };

  useEffect(() => {
    if (reconcileTimerRef.current !== null) {
      window.clearTimeout(reconcileTimerRef.current);
      reconcileTimerRef.current = null;
    }
    if (isPlaying !== targetRef.current) {
      runMorph(isPlaying, false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isPlaying]);

  useEffect(() => {
    return () => {
      driverRef.current?.stop();
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
      if (reconcileTimerRef.current !== null) window.clearTimeout(reconcileTimerRef.current);
    };
  }, []);

  const handleClick = () => {
    if (!isResolving) {
      runMorph(!targetRef.current, true);
      if (reconcileTimerRef.current !== null) {
        window.clearTimeout(reconcileTimerRef.current);
      }
      // If command fails or stays paused/failed, reconcile back to true playback state
      reconcileTimerRef.current = window.setTimeout(() => {
        reconcileTimerRef.current = null;
        if (targetRef.current !== isPlayingRef.current) {
          runMorph(isPlayingRef.current, false);
        }
      }, 650);
    }
    onClick();
  };

  const iconSize = size === 'detail' ? 34 : 19;
  const loaderSize = size === 'detail' ? 30 : 18;

  return (
    <button
      type="button"
      className={className}
      onClick={handleClick}
      aria-label={displayPlaying ? 'Pause' : 'Play'}
      data-testid={testId}
    >
      <span
        ref={iconWrapRef}
        className="morph-icon-wrap"
        style={{ display: 'inline-flex', alignItems: 'center', justifyContent: 'center' }}
      >
        {isResolving ? (
          <Loader2 size={loaderSize} strokeWidth={2.1} className="spin-icon" />
        ) : displayPlaying ? (
          <Pause size={iconSize} strokeWidth={1.6} fill="currentColor" />
        ) : (
          <Play
            size={iconSize}
            strokeWidth={1.6}
            fill="currentColor"
            style={{ marginLeft: size === 'detail' ? 3 : 1.5 }}
          />
        )}
      </span>
    </button>
  );
}
