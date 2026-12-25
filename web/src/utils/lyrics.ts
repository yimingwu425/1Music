export interface ParsedLyricLine {
  time: number;
  endTime: number;
  text: string;
  trans?: string;
  roma?: string;
}

const TIMESTAMP_RE = /\[(\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?\]/g;
const WORD_TAG_RE = /<\d+,\d+(?:,\d+)?>/g;

function parseLrcRaw(raw: string): Array<{ time: number; text: string }> {
  if (!raw) return [];
  const entries: Array<{ time: number; text: string }> = [];
  for (const rawLine of raw.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;
    TIMESTAMP_RE.lastIndex = 0;
    const times: number[] = [];
    let match: RegExpExecArray | null;
    while ((match = TIMESTAMP_RE.exec(line)) !== null) {
      const min = Number(match[1]);
      const sec = Number(match[2]);
      const fracStr = match[3] ?? '';
      let frac = 0;
      if (fracStr.length === 1) frac = Number(fracStr) / 10;
      else if (fracStr.length === 2) frac = Number(fracStr) / 100;
      else if (fracStr.length === 3) frac = Number(fracStr) / 1000;
      times.push(min * 60 + sec + frac);
    }
    if (times.length === 0) continue;
    const text = line.replace(TIMESTAMP_RE, '').replace(WORD_TAG_RE, '').trim();
    if (!text) continue;
    for (const time of times) {
      entries.push({ time, text });
    }
  }
  entries.sort((a, b) => a.time - b.time);
  return entries;
}

function findClosestLyricText(
  candidates: Array<{ time: number; text: string }>,
  targetTime: number,
): string | undefined {
  if (candidates.length === 0) return undefined;
  let bestMatch: { time: number; text: string } | null = null;
  let bestDiff = 0.55;
  for (const candidate of candidates) {
    const diff = Math.abs(candidate.time - targetTime);
    if (diff < bestDiff) {
      bestDiff = diff;
      bestMatch = candidate;
    }
  }
  return bestMatch?.text;
}

export function mergeLyrics(lyric: string, tlyric: string, rlyric = ''): ParsedLyricLine[] {
  const main = parseLrcRaw(lyric);
  if (main.length === 0) return [];
  const trans = parseLrcRaw(tlyric);
  const roma = parseLrcRaw(rlyric);

  return main.map((line, i) => {
    const nextTime = main[i + 1]?.time ?? line.time + 5.5;
    const endTime = Math.max(line.time + 0.6, Math.min(nextTime, line.time + 12));
    const transText = findClosestLyricText(trans, line.time);
    const romaText = findClosestLyricText(roma, line.time);
    return {
      ...line,
      endTime,
      ...(transText ? { trans: transText } : {}),
      ...(romaText ? { roma: romaText } : {}),
    };
  });
}
