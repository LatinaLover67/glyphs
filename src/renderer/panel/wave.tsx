import { useEffect, useRef } from 'react';
import { bridge } from '../shared.tsx';
import { still } from '../still.ts';

const WIDTH = 72;
const HEIGHT = 22;

/** The microphone is open: two soft lines that swell with your voice. */
export function Wave() {
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const el = canvas.current!;
    const ctx = el.getContext('2d')!;
    el.width = WIDTH * devicePixelRatio;
    el.height = HEIGHT * devicePixelRatio;
    let raf = 0, level = 0, heard = 0, last = performance.now();

    const draw = (now: number): void => {
      const dt = Math.min(50, now - last) / 1000;
      last = now;
      level += (heard - level) * Math.min(1, dt * 16);
      heard *= Math.max(0, 1 - dt * 5);
      ctx.setTransform(devicePixelRatio, 0, 0, devicePixelRatio, 0, 0);
      ctx.clearRect(0, 0, WIDTH, HEIGHT);
      ctx.strokeStyle = getComputedStyle(el).getPropertyValue('--ink');
      ctx.lineCap = 'round';
      const time = still() ? 0 : now / 1000;
      for (const [k, speed, alpha, width] of [[0.21, 6, 0.4, 1.2], [0.15, -5, 1, 1.8]] as const) {
        ctx.globalAlpha = alpha;
        ctx.lineWidth = width;
        ctx.beginPath();
        for (let x = 1; x < WIDTH; x++) {
          const y = HEIGHT / 2 + Math.sin(x * k + time * speed) * Math.sin((Math.PI * x) / WIDTH) ** 2 * (1.2 + level * (HEIGHT / 2 - 3));
          if (x > 1) ctx.lineTo(x, y);
          else ctx.moveTo(x, y);
        }
        ctx.stroke();
      }
      raf = requestAnimationFrame(draw);
    };
    raf = requestAnimationFrame(draw);
    const off = bridge.on('level', (v) => { heard = Math.max(heard, v); });
    return () => {
      off();
      cancelAnimationFrame(raf);
    };
  }, []);

  return <canvas ref={canvas} className="wave" style={{ width: WIDTH, height: HEIGHT }} aria-hidden="true" />;
}
