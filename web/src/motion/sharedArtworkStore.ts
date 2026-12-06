import { createContext, useContext } from 'react';

export interface SharedArtworkContextValue {
  registerAnchor: (key: string, el: HTMLElement | null) => void;
  getRect: (key: string) => DOMRect | null;
  hiddenKeys: ReadonlySet<string>;
  flyArtwork: (opts: {
    fromKey: string;
    toKey: string;
    imageUrl: string;
    fromRadius?: number;
    toRadius?: number;
    durationMs?: number;
    reduceMotion?: boolean;
    onBeforeMeasureTarget?: () => void;
  }) => void;
}

export const SharedArtworkContext = createContext<SharedArtworkContextValue | null>(null);

export function useSharedArtwork(): SharedArtworkContextValue {
  const ctx = useContext(SharedArtworkContext);
  if (!ctx) {
    throw new Error('useSharedArtwork must be used inside SharedArtworkProvider');
  }
  return ctx;
}
