/**
 * Extracts 9 rich palette colors + average color from an artwork URL for the
 * WebGL2 Flowing Light shader, with deterministic artistic fallback palettes.
 */

export type RgbTriple = [number, number, number]; // normalized 0..1

export interface FlowingPalette {
  colors: RgbTriple[]; // always length 9
  average: RgbTriple;
}

const paletteCache = new Map<string, FlowingPalette>();

function hashString(input: string): number {
  let h = 2166136261;
  for (let i = 0; i < input.length; i++) {
    h ^= input.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

function hslToRgb(h: number, s: number, l: number): RgbTriple {
  const hue = ((h % 360) + 360) % 360 / 360;
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  const channel = (t: number) => {
    let x = t;
    if (x < 0) x += 1;
    if (x > 1) x -= 1;
    if (x < 1 / 6) return p + (q - p) * 6 * x;
    if (x < 1 / 2) return q;
    if (x < 2 / 3) return p + (q - p) * (2 / 3 - x) * 6;
    return p;
  };
  return [channel(hue + 1 / 3), channel(hue), channel(hue - 1 / 3)];
}

export function fallbackPaletteForSeed(seed: string): FlowingPalette {
  const h = hashString(seed || '1Music');
  const baseHue = h % 360;
  const colors: RgbTriple[] = [];
  const offsets = [0, 26, -24, 52, 170, 210, -48, 34, 190];
  const lights = [0.46, 0.38, 0.52, 0.34, 0.42, 0.30, 0.48, 0.36, 0.44];
  const sats = [0.76, 0.68, 0.80, 0.72, 0.65, 0.70, 0.74, 0.66, 0.72];

  let ar = 0;
  let ag = 0;
  let ab = 0;
  for (let i = 0; i < 9; i++) {
    const rgb = hslToRgb(baseHue + offsets[i], sats[i], lights[i]);
    colors.push(rgb);
    ar += rgb[0];
    ag += rgb[1];
    ab += rgb[2];
  }
  return {
    colors,
    average: [ar / 9, ag / 9, ab / 9],
  };
}

function boostVibrancy(r: number, g: number, b: number): RgbTriple {
  const lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  const satBoost = 1.38;
  const nr = Math.max(0.05, Math.min(0.95, lum + (r - lum) * satBoost));
  const ng = Math.max(0.05, Math.min(0.95, lum + (g - lum) * satBoost));
  const nb = Math.max(0.05, Math.min(0.95, lum + (b - lum) * satBoost));
  // Keep luminance within rich dark-stage range so white lyrics remain legible
  const clampedLum = 0.2126 * nr + 0.7152 * ng + 0.0722 * nb;
  const scale = clampedLum > 0.64 ? 0.64 / clampedLum : clampedLum < 0.14 ? 0.18 / Math.max(0.03, clampedLum) : 1;
  return [
    Math.min(1, nr * scale),
    Math.min(1, ng * scale),
    Math.min(1, nb * scale),
  ];
}

export async function extractFlowingPalette(
  imageUrl: string | null | undefined,
  seed: string,
): Promise<FlowingPalette> {
  const key = imageUrl || `seed:${seed}`;
  const cached = paletteCache.get(key);
  if (cached) return cached;

  if (!imageUrl || typeof window === 'undefined' || typeof document === 'undefined') {
    const fb = fallbackPaletteForSeed(seed);
    paletteCache.set(key, fb);
    return fb;
  }

  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      el.crossOrigin = 'anonymous';
      el.onload = () => resolve(el);
      el.onerror = () => reject(new Error('image load failed'));
      el.src = imageUrl;
    });

    const size = 24;
    const canvas = document.createElement('canvas');
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('no 2d context');
    ctx.drawImage(img, 0, 0, size, size);
    const data = ctx.getImageData(0, 0, size, size).data;

    // Sample a 3x3 grid of zones (9 slots matching MeloXFlowingLightGpu uColor0..uColor8)
    const colors: RgbTriple[] = [];
    let totalR = 0;
    let totalG = 0;
    let totalB = 0;

    const cell = size / 3;
    for (let gy = 0; gy < 3; gy++) {
      for (let gx = 0; gx < 3; gx++) {
        let sr = 0;
        let sg = 0;
        let sb = 0;
        let count = 0;
        const y0 = Math.floor(gy * cell);
        const y1 = Math.floor((gy + 1) * cell);
        const x0 = Math.floor(gx * cell);
        const x1 = Math.floor((gx + 1) * cell);
        for (let y = y0; y < y1; y++) {
          for (let x = x0; x < x1; x++) {
            const idx = (y * size + x) * 4;
            sr += data[idx] / 255;
            sg += data[idx + 1] / 255;
            sb += data[idx + 2] / 255;
            count++;
          }
        }
        const rgb = count > 0
          ? boostVibrancy(sr / count, sg / count, sb / count)
          : ([0.15, 0.25, 0.45] as RgbTriple);
        colors.push(rgb);
        totalR += rgb[0];
        totalG += rgb[1];
        totalB += rgb[2];
      }
    }

    const palette: FlowingPalette = {
      colors,
      average: [totalR / 9, totalG / 9, totalB / 9],
    };
    if (paletteCache.size >= 128) {
      const oldestKey = paletteCache.keys().next().value;
      if (oldestKey !== undefined) paletteCache.delete(oldestKey);
    }
    paletteCache.set(key, palette);
    return palette;
  } catch {
    return fallbackPaletteForSeed(seed);
  }
}
