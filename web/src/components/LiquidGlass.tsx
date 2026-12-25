import { useCallback, useRef, type HTMLAttributes, type PointerEvent, type ReactNode } from 'react';

interface LiquidGlassSurfaceProps extends HTMLAttributes<HTMLDivElement> {
  enabled?: boolean;
  interactive?: boolean;
  variant?: 'pill' | 'card' | 'bar';
  children: ReactNode;
}

/**
 * Reusable Liquid Glass container implementing:
 * - Multi-layered specular inner rim + chromatic edge sheen
 * - Pointer-tracking radial focus glow (mirroring PublicInteractiveHighlight smoothstep plateau)
 * - Tactile press scale without triggering React re-renders (pure CSS custom properties)
 */
export function LiquidGlassSurface({
  enabled = true,
  interactive,
  variant = 'pill',
  className = '',
  children,
  onPointerMove,
  onPointerDown,
  onPointerUp,
  onPointerLeave,
  onPointerCancel,
  ...rest
}: LiquidGlassSurfaceProps) {
  const isInteractive = interactive ?? variant !== 'bar';
  const elRef = useRef<HTMLDivElement | null>(null);

  const updatePointer = useCallback((e: PointerEvent<HTMLDivElement>) => {
    const el = elRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const x = ((e.clientX - rect.left) / Math.max(1, rect.width)) * 100;
    const y = ((e.clientY - rect.top) / Math.max(1, rect.height)) * 100;
    el.style.setProperty('--lg-x', `${x.toFixed(1)}%`);
    el.style.setProperty('--lg-y', `${y.toFixed(1)}%`);
  }, []);

  const handlePointerMove = useCallback(
    (e: PointerEvent<HTMLDivElement>) => {
      if (enabled) {
        updatePointer(e);
        elRef.current?.style.setProperty('--lg-hover', '1');
      }
      onPointerMove?.(e);
    },
    [enabled, onPointerMove, updatePointer],
  );

  const handlePointerDown = useCallback(
    (e: PointerEvent<HTMLDivElement>) => {
      if (enabled && isInteractive) {
        updatePointer(e);
        elRef.current?.style.setProperty('--lg-press', '1');
      }
      onPointerDown?.(e);
    },
    [enabled, isInteractive, onPointerDown, updatePointer],
  );

  const handlePointerUp = useCallback(
    (e: PointerEvent<HTMLDivElement>) => {
      elRef.current?.style.setProperty('--lg-press', '0');
      onPointerUp?.(e);
    },
    [onPointerUp],
  );

  const handlePointerLeave = useCallback(
    (e: PointerEvent<HTMLDivElement>) => {
      elRef.current?.style.setProperty('--lg-hover', '0');
      elRef.current?.style.setProperty('--lg-press', '0');
      onPointerLeave?.(e);
    },
    [onPointerLeave],
  );

  const handlePointerCancel = useCallback(
    (e: PointerEvent<HTMLDivElement>) => {
      elRef.current?.style.setProperty('--lg-hover', '0');
      elRef.current?.style.setProperty('--lg-press', '0');
      onPointerCancel?.(e);
    },
    [onPointerCancel],
  );

  return (
    <div
      ref={elRef}
      className={`liquid-glass liquid-glass-${variant}${enabled ? ' liquid-glass-on' : ''}${isInteractive ? ' liquid-glass-interactive' : ''}${className ? ` ${className}` : ''}`}
      onPointerMove={handlePointerMove}
      onPointerDown={handlePointerDown}
      onPointerUp={handlePointerUp}
      onPointerLeave={handlePointerLeave}
      onPointerCancel={handlePointerCancel}
      {...rest}
    >
      {enabled && <span className="liquid-glass-glow" aria-hidden="true" />}
      {children}
    </div>
  );
}
