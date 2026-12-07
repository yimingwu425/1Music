import { useCallback, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';

interface ScrubBarProps {
  value: number;
  max: number;
  disabled?: boolean;
  variant?: 'bar' | 'detail' | 'volume' | 'detail-volume';
  ariaLabel: string;
  onChange: (nextValue: number) => void;
  onPreview?: (previewValue: number | null) => void;
  onDragChange?: (dragging: boolean) => void;
  /** When true (default for volume sliders), emits live `onChange` while dragging. */
  commitOnDrag?: boolean;
}

export function ScrubBar({
  value,
  max,
  disabled = false,
  variant = 'bar',
  ariaLabel,
  onChange,
  onPreview,
  onDragChange,
  commitOnDrag,
}: ScrubBarProps) {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const draggingRef = useRef(false);
  const [dragging, setDragging] = useState(false);
  const [dragValue, setDragValue] = useState<number | null>(null);

  const isVolumeVariant = variant === 'volume' || variant === 'detail-volume';
  const liveCommit = commitOnDrag ?? isVolumeVariant;

  const safeMax = max > 0 ? max : 1;
  const displayValue = dragging && dragValue !== null ? dragValue : value;
  const pct = Math.max(0, Math.min(100, (displayValue / safeMax) * 100));

  const valueFromClientX = useCallback(
    (clientX: number) => {
      const el = trackRef.current;
      if (!el) return value;
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0) return value;
      const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
      return ratio * safeMax;
    },
    [safeMax, value],
  );

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (disabled) return;
    e.currentTarget.setPointerCapture?.(e.pointerId);
    draggingRef.current = true;
    setDragging(true);
    onDragChange?.(true);
    const next = valueFromClientX(e.clientX);
    setDragValue(next);
    onPreview?.(next);
    if (liveCommit) {
      onChange(next);
    }
  };

  const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
    if (!draggingRef.current || disabled) return;
    const next = valueFromClientX(e.clientX);
    setDragValue(next);
    onPreview?.(next);
    if (liveCommit) {
      onChange(next);
    }
  };

  const finishDrag = (e: PointerEvent<HTMLDivElement>, commit: boolean) => {
    if (!draggingRef.current) return;
    draggingRef.current = false;
    if (e.currentTarget.hasPointerCapture?.(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    const finalValue = commit ? valueFromClientX(e.clientX) : null;
    setDragging(false);
    setDragValue(null);
    onPreview?.(null);
    onDragChange?.(false);
    if (commit && finalValue !== null) {
      onChange(finalValue);
    }
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (disabled) return;
    const step = safeMax <= 1 ? 0.05 : Math.max(5, safeMax * 0.03);
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') {
      e.preventDefault();
      onChange(Math.min(safeMax, value + step));
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') {
      e.preventDefault();
      onChange(Math.max(0, value - step));
    }
  };

  return (
    <div
      ref={trackRef}
      role="slider"
      tabIndex={disabled ? -1 : 0}
      aria-label={ariaLabel}
      aria-valuemin={0}
      aria-valuemax={safeMax}
      aria-valuenow={Math.round(displayValue * 100) / 100}
      aria-disabled={disabled}
      className={`scrub scrub-${variant}${dragging ? ' dragging' : ''}${disabled ? ' disabled' : ''}`}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={(e) => finishDrag(e, true)}
      onPointerCancel={(e) => finishDrag(e, false)}
      onKeyDown={onKeyDown}
    >
      <div className="scrub-track">
        <div className="scrub-fill" style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}
