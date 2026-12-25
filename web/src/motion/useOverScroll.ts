import { useRef } from 'react';

/**
 * Neutralized overscroll hook: returns refs without hijacking wheel events so
 * native macOS/WKWebView smooth scrolling and rubber-banding work cleanly
 * without mid-scroll traps or layout jumps.
 */
export function useOverScroll(_enabled: boolean) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const contentRef = useRef<HTMLDivElement | null>(null);

  return { containerRef, contentRef };
}
