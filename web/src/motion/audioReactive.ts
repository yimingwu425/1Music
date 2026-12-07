/**
 * Audio reactive signal generator bridging playback state -> FlowingLightCanvas.
 * Mirrors MeloXAudioReactiveRuntime: emits smooth energy [0..1] and onset beatPulse [0..1]
 * using a gentle synthetic breathing curve.
 *
 * IMPORTANT: Deliberately does NOT call `AudioContext.createMediaElementSource(audio)`.
 * Routing `<audio>` into a Web Audio graph causes silent playback on macOS WKWebView after
 * system sleep, Bluetooth/AirPods output switches, and lossless FLAC streams. Leaving `<audio>`
 * directly routed to the native OS output keeps playback bulletproof.
 */

export interface AudioReactiveSample {
  energy: number;
  beatPulse: number;
  isPlaying: boolean;
}

class AudioReactiveEngine {
  private smoothEnergy = 0.25;
  private smoothBeat = 0;

  attach(audio: HTMLAudioElement | null): void {
    if (!audio) {
      this.dispose();
    }
  }

  private connectPendingIfRunning(): void {
    // Intentionally a no-op: never hijack `<audio>` into Web Audio `createMediaElementSource`.
  }

  resumeIfSuspended(): void {
    this.connectPendingIfRunning();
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

    // Smooth MeloX-style synthetic breathing curve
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
    this.smoothEnergy = 0.25;
    this.smoothBeat = 0;
  }
}

export const audioReactiveEngine = new AudioReactiveEngine();
