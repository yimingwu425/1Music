/**
 * Lightweight Web Audio API reactive analyser bridging HTMLAudioElement -> FlowingLightCanvas.
 * Mirrors MeloXAudioReactiveRuntime: extracts smooth energy [0..1] and onset beatPulse [0..1]
 * with a gentle synthetic breathing fallback when Web Audio is unavailable or suspended.
 */

export interface AudioReactiveSample {
  energy: number;
  beatPulse: number;
  isPlaying: boolean;
}

class AudioReactiveEngine {
  private ctx: AudioContext | null = null;
  private analyser: AnalyserNode | null = null;
  private sourceNode: MediaElementAudioSourceNode | null = null;
  private attachedEl: HTMLAudioElement | null = null;
  private freqBins: Uint8Array<ArrayBuffer> | null = null;
  private smoothEnergy = 0.25;
  private smoothBeat = 0;
  private prevBass = 0;

  attach(audio: HTMLAudioElement | null): void {
    if (!audio || this.attachedEl === audio) return;
    if (typeof window === 'undefined') return;
    const AudioCtx =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return;

    try {
      const ctx = this.ctx ?? new AudioCtx();
      const analyser = ctx.createAnalyser();
      analyser.fftSize = 256;
      analyser.smoothingTimeConstant = 0.82;

      const source = ctx.createMediaElementSource(audio);
      source.connect(analyser);
      analyser.connect(ctx.destination);

      this.ctx = ctx;
      this.analyser = analyser;
      this.sourceNode = source;
      this.attachedEl = audio;
      this.freqBins = new Uint8Array(new ArrayBuffer(analyser.frequencyBinCount));
    } catch {
      // Fallback gracefully if MediaElementAudioSourceNode already bound or unsupported (e.g. jsdom)
      this.analyser = null;
      this.sourceNode = null;
    }
  }

  resumeIfSuspended(): void {
    if (this.ctx && this.ctx.state === 'suspended') {
      void this.ctx.resume().catch(() => {});
    }
  }

  sample(isPlaying: boolean, nowSec: number): AudioReactiveSample {
    if (!isPlaying) {
      this.smoothEnergy += (0.08 - this.smoothEnergy) * 0.08;
      this.smoothBeat *= 0.88;
      return {
        energy: this.smoothEnergy,
        beatPulse: this.smoothBeat,
        isPlaying: false,
      };
    }

    if (this.analyser && this.freqBins && this.ctx && this.ctx.state === 'running') {
      this.analyser.getByteFrequencyData(this.freqBins);
      // Bass bins (0..10) + low-mid (10..36)
      let bassSum = 0;
      const bassCount = Math.min(10, this.freqBins.length);
      for (let i = 0; i < bassCount; i++) bassSum += this.freqBins[i];
      const bass = bassCount > 0 ? bassSum / (bassCount * 255) : 0;

      let midSum = 0;
      const midEnd = Math.min(48, this.freqBins.length);
      for (let i = bassCount; i < midEnd; i++) midSum += this.freqBins[i];
      const mid = midEnd > bassCount ? midSum / ((midEnd - bassCount) * 255) : 0;

      const rawEnergy = Math.min(1, bass * 0.65 + mid * 0.55);
      const flux = Math.max(0, bass - this.prevBass);
      this.prevBass = bass * 0.72 + this.prevBass * 0.28;

      if (rawEnergy > 0.015) {
        this.smoothEnergy += (rawEnergy - this.smoothEnergy) * 0.16;
        const targetBeat = Math.min(1, flux * 4.2);
        this.smoothBeat = Math.max(targetBeat, this.smoothBeat * 0.89);
        return {
          energy: this.smoothEnergy,
          beatPulse: this.smoothBeat,
          isPlaying: true,
        };
      }
    }

    // Smooth MeloX-style synthetic breathing fallback when audio analyser has no signal
    const energy = Math.min(1, Math.max(0, 0.34 + 0.16 * Math.abs(Math.sin(nowSec * 1.9))));
    const beatPulse = (Math.sin(nowSec * 3.1) + 1) * 0.32;
    this.smoothEnergy += (energy - this.smoothEnergy) * 0.12;
    this.smoothBeat += (beatPulse - this.smoothBeat) * 0.15;
    return {
      energy: this.smoothEnergy,
      beatPulse: this.smoothBeat,
      isPlaying: true,
    };
  }

  dispose(): void {
    try {
      this.sourceNode?.disconnect();
      this.analyser?.disconnect();
    } catch {
      // ignore
    }
  }
}

export const audioReactiveEngine = new AudioReactiveEngine();
