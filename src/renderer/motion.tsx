import { useEffect, useRef, useState, type ReactNode } from 'react';
import { still } from './still.ts';

/**
 * The whole motion vocabulary. Every piece answers a question the user might
 * have ("did it hear me?", "is it still working?"); nothing moves for show.
 * Arriving is soft, leaving is about twice as fast. Timings live in motion.css.
 */

/**
 * Cross-fades between states through a soft blur. The old state keeps its own
 * component instance while it leaves, and can no longer be clicked.
 */
export function Swap({ id, kind, className = '', children }: { id: string; kind: 'text' | 'icon' | 'block'; className?: string; children: ReactNode }) {
  const [leaving, setLeaving] = useState<{ id: string; node: ReactNode } | null>(null);
  const now = useRef({ id, node: children, moved: false });
  if (now.current.id !== id) {
    const from = now.current;
    now.current = { id, node: children, moved: true };
    setLeaving({ id: from.id, node: from.node });
  } else now.current.node = children;

  return (
    <div className={`swap as-${kind} ${className}`}>
      {[
        leaving && leaving.id !== id && (
          <div key={leaving.id} className="out" inert aria-hidden="true" onAnimationEnd={(e) => e.target === e.currentTarget && setLeaving(null)}>{leaving.node}</div>
        ),
        <div key={id} className={now.current.moved ? 'in' : undefined}>{children}</div>,
      ]}
    </div>
  );
}

/** Keeps the delay it changed with: altering it later would restart the finished animation. */
function Digit({ c, n, fresh }: { c: string; n: number; fresh: boolean }) {
  const own = useRef({ c, n, fresh });
  if (own.current.c !== c) own.current = { c, n, fresh: false };
  return <span className={own.current.fresh ? 'digit fresh' : 'digit'} style={{ '--n': own.current.n } as React.CSSProperties}><Swap id={c} kind="text">{c}</Swap></span>;
}

/** Numbers change digit by digit, starting at the first one that differs; the rest stay put. */
export function Digits({ text }: { text: string }) {
  const [turn, setTurn] = useState({ now: text, before: text });
  if (turn.now !== text) setTurn({ now: text, before: turn.now });
  const chars = [...text];
  const first = Math.max(0, chars.findIndex((c, i) => c !== turn.before[i]));
  return (
    <span className="digits">
      <span className="sr">{text}</span>
      <span aria-hidden="true">
        {chars.map((c, i) => <Digit key={i} c={c} n={Math.max(0, i - first)} fresh={i >= turn.before.length} />)}
      </span>
    </span>
  );
}

const WORDS_AT_ONCE = 60;

function Word({ text, delay }: { text: string; delay: number }) {
  const [wait] = useState(delay);
  // Long strings such as addresses must stay breakable, so they only fade.
  return <span className={text.length > 24 ? 'word long' : 'word'} style={{ animationDelay: `${wait}ms` }}>{text}</span>;
}

/** Words settle into focus as they arrive. Becomes plain text once it has all been said. */
export function Reveal({ text }: { text: string }) {
  const [settled, setSettled] = useState(still);
  const shown = useRef(0);
  const parts = settled ? [] : text.split(/(\s+)/);
  useEffect(() => {
    shown.current = parts.length;
    if (settled) return;
    const t = setTimeout(() => setSettled(true), 1800);
    return () => clearTimeout(t);
  });
  if (settled) return text;
  return parts.map((p, i) => (!p || /^\s+$/.test(p) ? p : <Word key={i} text={p} delay={Math.min(WORDS_AT_ONCE, Math.max(0, i - shown.current)) * 9} />));
}

/** What was typed drops away word by word when it is sent. Keeps the width it was typed in, so it does not wrap anew. */
export function Dissolve({ text, width, onDone }: { text: string; width: number; onDone: () => void }) {
  const done = useRef(onDone);
  done.current = onDone;
  useEffect(() => {
    const t = setTimeout(() => done.current(), 420);
    return () => clearTimeout(t);
  }, []);
  return (
    <div className="ghost" style={{ width }} aria-hidden="true">
      {text.split(/(\s+)/).map((p, i) => (/^\s*$/.test(p) ? p : <span key={i} style={{ animationDelay: `${Math.min(i, 16) * 7}ms` }}>{p}</span>))}
    </div>
  );
}

/** Light travelling around the edge of the glass: the agent is at work. */
export function Glow({ on }: { on: boolean }) {
  const [shown, setShown] = useState(on);
  useEffect(() => {
    if (on) return setShown(true);
    const t = setTimeout(() => setShown(false), 500);
    return () => clearTimeout(t);
  }, [on]);
  return shown && <div className={on ? 'glow on' : 'glow'} aria-hidden="true"><i /><b><i /></b></div>;
}

/** A tick that draws itself. */
export function Tick({ size = 14 }: { size?: number }) {
  return (
    <svg className="tick" width={size} height={size} viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path pathLength="1" d="m4.6 10.600 3.600 3.500 7.200-7.900" />
    </svg>
  );
}

/** Says no: a shake that dies out. */
export function shake(el: Element | null): void {
  if (!el || still()) return;
  el.animate([0, -7, 6, -4, 3, -1, 0].map((x) => ({ transform: `translateX(${x}px)` })), { duration: 380, easing: 'ease-out' });
}
