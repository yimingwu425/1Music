import { useEffect, useRef, useState } from 'react';
import { audioReactiveEngine } from '../motion/audioReactive';
import {
  extractFlowingPalette,
  fallbackPaletteForSeed,
  type FlowingPalette,
} from '../motion/colorQuantizer';

interface FlowingLightCanvasProps {
  artworkUrl?: string | null;
  seed: string;
  isPlaying: boolean;
  enabled: boolean;
  reduceMotion: boolean;
}

const VERT_SRC = `#version 300 es
in vec2 aPos;
void main() {
  gl_Position = vec4(aPos, 0.0, 1.0);
}
`;

// 1:1 GLSL ES 3.00 port of MeloXFlowingLightGpu.kt AGSL shader
const FRAG_SRC = `#version 300 es
precision highp float;
out vec4 fragColor;

uniform vec2 uResolution;
uniform vec2 uAspect;
uniform float uPhase;
uniform float uEnergy;
uniform float uBeatPulse;
uniform float uSaturation;
uniform float uBrightness;
uniform vec3 uColor0;
uniform vec3 uColor1;
uniform vec3 uColor2;
uniform vec3 uColor3;
uniform vec3 uColor4;
uniform vec3 uColor5;
uniform vec3 uColor6;
uniform vec3 uColor7;
uniform vec3 uColor8;
uniform vec3 uAverage;

vec2 roamCenter(int index, float t) {
  if (index == 0) return vec2(0.5 + 0.3 * sin(t * 0.50 + 0.0), 0.5 + 0.3 * cos(t * 0.25 + 0.0));
  if (index == 1) return vec2(0.5 + 0.3 * sin(t * 0.25 + 1.7), 0.5 + 0.3 * cos(t * 0.75 + 0.9));
  if (index == 2) return vec2(0.5 + 0.3 * sin(t * 0.75 + 3.4), 0.5 + 0.3 * cos(t * 0.50 + 1.8));
  if (index == 3) return vec2(0.5 + 0.3 * sin(t * 0.50 + 5.1), 0.5 + 0.3 * cos(t * 0.75 + 2.7));
  if (index == 4) return vec2(0.5 + 0.3 * sin(t * 0.25 + 6.8), 0.5 + 0.3 * cos(t * 0.50 + 3.6));
  if (index == 5) return vec2(0.5 + 0.3 * sin(t * 0.75 + 8.5), 0.5 + 0.3 * cos(t * 0.25 + 4.5));
  if (index == 6) return vec2(0.5 + 0.3 * sin(t * 0.50 + 10.2), 0.5 + 0.3 * cos(t * 0.50 + 5.4));
  if (index == 7) return vec2(0.5 + 0.3 * sin(t * 0.25 + 11.9), 0.5 + 0.3 * cos(t * 0.25 + 6.3));
  return vec2(0.5 + 0.3 * sin(t * 0.75 + 13.6), 0.5 + 0.3 * cos(t * 0.75 + 7.2));
}

vec3 colorAt(int index) {
  if (index == 0) return uColor0;
  if (index == 1) return uColor1;
  if (index == 2) return uColor2;
  if (index == 3) return uColor3;
  if (index == 4) return uColor4;
  if (index == 5) return uColor5;
  if (index == 6) return uColor6;
  if (index == 7) return uColor7;
  return uColor8;
}

void main() {
  vec2 uv = gl_FragCoord.xy / max(uResolution, vec2(1.0));
  float t = uPhase;
  float energy = clamp(uEnergy, 0.0, 1.0);
  float beat = uBeatPulse;
  float radius = max(0.45 + energy * 0.07 + beat * 0.03, 0.01);
  float warp = 0.15 + energy * 0.05 + beat * 0.02;

  float warpX = sin(uv.y * 3.1 + t) * cos(uv.x * 2.3 - t * 0.75)
      + 0.5 * sin((uv.x + uv.y) * 4.9 - t * 1.25);
  float warpY = cos(uv.x * 2.9 - t) * sin(uv.y * 2.6 + t * 0.5)
      + 0.5 * cos((uv.x - uv.y) * 5.4 + t);

  vec2 warpedUv = uv + warp * vec2(warpX, warpY);
  warpedUv.x += warp * 0.28 * sin(warpedUv.y * 6.7 - t * 1.5);
  warpedUv.y += warp * 0.28 * cos(warpedUv.x * 7.1 + t * 1.5);

  float totalWeight = 0.16;
  vec3 sum = uAverage * totalWeight;

  for (int i = 0; i < 9; i++) {
    vec2 delta = (warpedUv - roamCenter(i, t)) * uAspect;
    float dist2 = dot(delta, delta) / (radius * radius);
    float falloff = 1.0 / (1.0 + dist2 * 4.5);
    float weight = falloff * falloff;
    totalWeight += weight;
    sum += colorAt(i) * weight;
  }

  vec3 rgb = sum / totalWeight;
  if (uSaturation != 1.0) {
    float lum = dot(rgb, vec3(0.2126, 0.7152, 0.0722));
    rgb = lum + (rgb - lum) * uSaturation;
  }
  rgb *= uBrightness;
  fragColor = vec4(clamp(rgb, 0.0, 1.0), 1.0);
}
`;

interface GlPipeline {
  vs: WebGLShader;
  fs: WebGLShader;
  program: WebGLProgram;
  buf: WebGLBuffer | null;
  loc: {
    res: WebGLUniformLocation | null;
    aspect: WebGLUniformLocation | null;
    phase: WebGLUniformLocation | null;
    energy: WebGLUniformLocation | null;
    beat: WebGLUniformLocation | null;
    sat: WebGLUniformLocation | null;
    bright: WebGLUniformLocation | null;
    avg: WebGLUniformLocation | null;
    colors: Array<WebGLUniformLocation | null>;
  };
}

function compileShader(gl: WebGL2RenderingContext, type: number, src: string): WebGLShader | null {
  const shader = gl.createShader(type);
  if (!shader) return null;
  gl.shaderSource(shader, src);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    gl.deleteShader(shader);
    return null;
  }
  return shader;
}

function initGlPipeline(gl: WebGL2RenderingContext): GlPipeline | null {
  const vs = compileShader(gl, gl.VERTEX_SHADER, VERT_SRC);
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, FRAG_SRC);
  if (!vs || !fs) {
    if (vs) gl.deleteShader(vs);
    if (fs) gl.deleteShader(fs);
    return null;
  }

  const program = gl.createProgram();
  if (!program) {
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    return null;
  }
  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    gl.deleteProgram(program);
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    return null;
  }

  const buf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buf);
  gl.bufferData(
    gl.ARRAY_BUFFER,
    new Float32Array([-1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1]),
    gl.STATIC_DRAW,
  );
  const aPos = gl.getAttribLocation(program, 'aPos');
  if (aPos < 0) {
    gl.deleteBuffer(buf);
    gl.deleteProgram(program);
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    return null;
  }
  gl.enableVertexAttribArray(aPos);
  gl.vertexAttribPointer(aPos, 2, gl.FLOAT, false, 0, 0);

  return {
    vs,
    fs,
    program,
    buf,
    loc: {
      res: gl.getUniformLocation(program, 'uResolution'),
      aspect: gl.getUniformLocation(program, 'uAspect'),
      phase: gl.getUniformLocation(program, 'uPhase'),
      energy: gl.getUniformLocation(program, 'uEnergy'),
      beat: gl.getUniformLocation(program, 'uBeatPulse'),
      sat: gl.getUniformLocation(program, 'uSaturation'),
      bright: gl.getUniformLocation(program, 'uBrightness'),
      avg: gl.getUniformLocation(program, 'uAverage'),
      colors: Array.from({ length: 9 }, (_, i) => gl.getUniformLocation(program, `uColor${i}`)),
    },
  };
}

function disposeGlPipeline(gl: WebGL2RenderingContext, gpu: GlPipeline | null) {
  if (!gpu || gl.isContextLost()) return;
  if (gpu.buf) gl.deleteBuffer(gpu.buf);
  gl.deleteShader(gpu.vs);
  gl.deleteShader(gpu.fs);
  gl.deleteProgram(gpu.program);
}

function clonePalette(palette: FlowingPalette): FlowingPalette {
  return {
    colors: palette.colors.map((c) => [...c] as [number, number, number]),
    average: [...palette.average] as [number, number, number],
  };
}

export function FlowingLightCanvas({
  artworkUrl,
  seed,
  isPlaying,
  enabled,
  reduceMotion,
}: FlowingLightCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const targetPaletteRef = useRef<FlowingPalette>(fallbackPaletteForSeed(seed));
  const currentPaletteRef = useRef<FlowingPalette>(fallbackPaletteForSeed(seed));
  const playingRef = useRef(isPlaying);
  const reduceMotionRef = useRef(reduceMotion);
  const redrawRef = useRef<(() => void) | null>(null);
  const [force2dFallback, setForce2dFallback] = useState(false);

  useEffect(() => {
    playingRef.current = isPlaying;
    redrawRef.current?.();
  }, [isPlaying]);

  useEffect(() => {
    reduceMotionRef.current = reduceMotion;
    redrawRef.current?.();
  }, [reduceMotion]);

  useEffect(() => {
    let cancelled = false;
    void extractFlowingPalette(artworkUrl, seed).then((palette) => {
      if (!cancelled) {
        targetPaletteRef.current = palette;
        if (reduceMotionRef.current || !playingRef.current) {
          // Snap immediately and render one static frame when paused or under reduced motion
          currentPaletteRef.current = clonePalette(palette);
        }
        redrawRef.current?.();
      }
    });
    return () => {
      cancelled = true;
    };
  }, [artworkUrl, seed]);

  useEffect(() => {
    if (!enabled) return;
    const canvas = canvasRef.current;
    if (!canvas) return;

    let cachedW = 360;
    let cachedH = 240;
    const syncSizeFromRect = (width: number, height: number) => {
      cachedW = Math.max(240, Math.min(720, Math.round(width * 0.45)));
      cachedH = Math.max(180, Math.min(480, Math.round(height * 0.45)));
    };
    const initRect = canvas.getBoundingClientRect();
    if (initRect.width > 0 && initRect.height > 0) {
      syncSizeFromRect(initRect.width, initRect.height);
    }

    const shouldAnimate = () =>
      !reduceMotionRef.current && playingRef.current && !document.hidden;

    const resizeObserver =
      typeof ResizeObserver !== 'undefined'
        ? new ResizeObserver((entries) => {
            const entry = entries[0];
            if (!entry) return;
            syncSizeFromRect(entry.contentRect.width, entry.contentRect.height);
            if (!shouldAnimate()) redrawRef.current?.();
          })
        : null;
    resizeObserver?.observe(canvas);

    const gl = force2dFallback
      ? null
      : canvas.getContext('webgl2', {
          alpha: false,
          antialias: false,
          depth: false,
          stencil: false,
          powerPreference: 'low-power',
        });

    if (!gl) {
      // Graceful Canvas 2D gradient fallback when WebGL2 is unavailable or shader failed
      const ctx2d = canvas.getContext('2d');
      if (!ctx2d) {
        resizeObserver?.disconnect();
        return;
      }
      canvas.width = 240;
      canvas.height = 160;
      let raf = 0;
      let phase = 0;
      let lastTs = performance.now();

      const draw2d = (ts: number) => {
        raf = 0;
        if (document.hidden) return;
        const dt = Math.min(0.05, Math.max(0.001, (ts - lastTs) / 1000));
        lastTs = ts;
        const w = canvas.width;
        const h = canvas.height;
        const sample = audioReactiveEngine.sample(playingRef.current, ts / 1000);
        if (shouldAnimate()) {
          phase = (phase + dt * 0.72 * (0.45 + sample.energy)) % (Math.PI * 8);
        }
        const pal = targetPaletteRef.current;
        const [ar, ag, ab] = pal.average;
        ctx2d.fillStyle = `rgb(${Math.round(ar * 180)}, ${Math.round(ag * 180)}, ${Math.round(ab * 180)})`;
        ctx2d.fillRect(0, 0, w, h);
        for (let i = 0; i < 5; i++) {
          const cx = (0.5 + 0.32 * Math.sin(phase * 0.45 + i * 1.4)) * w;
          const cy = (0.5 + 0.32 * Math.cos(phase * 0.35 + i * 1.1)) * h;
          const [r, g, b] = pal.colors[i] ?? pal.average;
          const grad = ctx2d.createRadialGradient(cx, cy, 4, cx, cy, w * 0.65);
          grad.addColorStop(
            0,
            `rgba(${Math.round(r * 255)}, ${Math.round(g * 255)}, ${Math.round(b * 255)}, 0.58)`,
          );
          grad.addColorStop(1, 'rgba(0,0,0,0)');
          ctx2d.fillStyle = grad;
          ctx2d.fillRect(0, 0, w, h);
        }
        if (shouldAnimate()) raf = requestAnimationFrame(draw2d);
      };

      const schedule2d = () => {
        if (document.hidden) {
          if (raf) {
            cancelAnimationFrame(raf);
            raf = 0;
          }
          return;
        }
        if (!raf) {
          lastTs = performance.now();
          raf = requestAnimationFrame(draw2d);
        }
      };

      const onVisibilityChange = () => {
        if (document.hidden) {
          if (raf) {
            cancelAnimationFrame(raf);
            raf = 0;
          }
        } else {
          schedule2d();
        }
      };
      document.addEventListener('visibilitychange', onVisibilityChange);

      redrawRef.current = schedule2d;
      schedule2d();

      return () => {
        redrawRef.current = null;
        document.removeEventListener('visibilitychange', onVisibilityChange);
        if (raf) cancelAnimationFrame(raf);
        resizeObserver?.disconnect();
      };
    }

    let gpu: GlPipeline | null = initGlPipeline(gl);
    if (!gpu) {
      resizeObserver?.disconnect();
      setForce2dFallback(true);
      return;
    }

    let rafId = 0;
    let contextLost = false;
    let phase = 0;
    let lastTs = performance.now();

    const render = (now: number) => {
      rafId = 0;
      if (contextLost || gl.isContextLost() || !gpu || document.hidden) return;
      const dt = Math.min(0.05, Math.max(0.001, (now - lastTs) / 1000));
      lastTs = now;

      if (canvas.width !== cachedW || canvas.height !== cachedH) {
        canvas.width = cachedW;
        canvas.height = cachedH;
      }

      const animating = shouldAnimate();
      const sample = audioReactiveEngine.sample(playingRef.current, now / 1000);
      if (animating) {
        const speed = 0.28 + sample.energy * 0.42 + sample.beatPulse * 0.24;
        phase = (phase + dt * speed) % (Math.PI * 8);
      }

      // Smoothly cross-fade palette colors when playing, or snap immediately on static redraws
      const cur = currentPaletteRef.current;
      const tgt = targetPaletteRef.current;
      const blend = !animating ? 1 : Math.min(1, dt * 3.5);
      for (let i = 0; i < 9; i++) {
        cur.colors[i][0] += (tgt.colors[i][0] - cur.colors[i][0]) * blend;
        cur.colors[i][1] += (tgt.colors[i][1] - cur.colors[i][1]) * blend;
        cur.colors[i][2] += (tgt.colors[i][2] - cur.colors[i][2]) * blend;
      }
      cur.average[0] += (tgt.average[0] - cur.average[0]) * blend;
      cur.average[1] += (tgt.average[1] - cur.average[1]) * blend;
      cur.average[2] += (tgt.average[2] - cur.average[2]) * blend;

      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.useProgram(gpu.program);
      gl.uniform2f(gpu.loc.res, canvas.width, canvas.height);
      const maxDim = Math.max(canvas.width, canvas.height);
      gl.uniform2f(gpu.loc.aspect, canvas.width / maxDim, canvas.height / maxDim);
      gl.uniform1f(gpu.loc.phase, phase);
      gl.uniform1f(gpu.loc.energy, sample.energy);
      gl.uniform1f(gpu.loc.beat, sample.beatPulse);
      gl.uniform1f(gpu.loc.sat, 1.18);
      gl.uniform1f(gpu.loc.bright, 0.72);
      gl.uniform3f(gpu.loc.avg, cur.average[0], cur.average[1], cur.average[2]);
      for (let i = 0; i < 9; i++) {
        const c = cur.colors[i];
        gl.uniform3f(gpu.loc.colors[i], c[0], c[1], c[2]);
      }

      gl.drawArrays(gl.TRIANGLES, 0, 6);

      if (shouldAnimate()) {
        rafId = requestAnimationFrame(render);
      }
    };

    const scheduleRender = () => {
      if (contextLost || !gpu || document.hidden) {
        if (rafId) {
          cancelAnimationFrame(rafId);
          rafId = 0;
        }
        return;
      }
      if (!rafId) {
        lastTs = performance.now();
        rafId = requestAnimationFrame(render);
      }
    };

    const onVisibilityChange = () => {
      if (document.hidden) {
        if (rafId) {
          cancelAnimationFrame(rafId);
          rafId = 0;
        }
      } else {
        scheduleRender();
      }
    };

    const onContextLost = (e: Event) => {
      e.preventDefault();
      contextLost = true;
      gpu = null;
      if (rafId) {
        cancelAnimationFrame(rafId);
        rafId = 0;
      }
    };
    const onContextRestored = () => {
      contextLost = false;
      gpu = initGlPipeline(gl);
      if (!gpu) {
        setForce2dFallback(true);
        return;
      }
      scheduleRender();
    };
    canvas.addEventListener('webglcontextlost', onContextLost);
    canvas.addEventListener('webglcontextrestored', onContextRestored);
    document.addEventListener('visibilitychange', onVisibilityChange);

    redrawRef.current = scheduleRender;
    scheduleRender();

    return () => {
      redrawRef.current = null;
      canvas.removeEventListener('webglcontextlost', onContextLost);
      canvas.removeEventListener('webglcontextrestored', onContextRestored);
      document.removeEventListener('visibilitychange', onVisibilityChange);
      if (rafId) cancelAnimationFrame(rafId);
      resizeObserver?.disconnect();
      disposeGlPipeline(gl, gpu);
      gpu = null;
    };
  }, [enabled, force2dFallback]);

  if (!enabled) return null;

  return (
    <canvas
      key={force2dFallback ? 'flowing-2d' : 'flowing-gl'}
      ref={canvasRef}
      className="flowing-light-canvas"
      aria-hidden="true"
      data-testid="flowing-light-canvas"
    />
  );
}
