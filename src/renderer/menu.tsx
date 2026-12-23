import { useEffect, useId, useRef, useState } from 'react';
import { Tick } from './motion.tsx';
import { Icon } from './shared.tsx';

export type Choice<T> = readonly [value: T, text: string, note?: string];

/**
 * Our own drop-down list. The system draws the native one, and it cannot look
 * like glass. The browser keeps this one above everything else, places it next
 * to its button, closes it on Esc or a click elsewhere, and gives the focus back.
 */
export function Menu<T extends string | number>({ id, value, choices, set, label, short }: {
  id: string; value: T; choices: readonly Choice<T>[]; set: (v: T) => void;
  /** Without a visible label next to it. */
  label?: string;
  /** What the button says instead of the whole choice. It is smaller then. */
  short?: string;
}) {
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const pop = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const uid = useId();
  const popId = `${uid}-menu`;
  const optionId = (i: number): string => `${uid}-${i}`;

  /** Moves the mark, and the list with it. */
  const go = (i: number, centre = false): void => {
    const to = Math.max(0, Math.min(choices.length - 1, i));
    setActive(to);
    const row = document.getElementById(optionId(to));
    if (!row || !list.current) return;
    if (centre) list.current.scrollTop = row.offsetTop - (list.current.clientHeight - row.offsetHeight) / 2;
    else row.scrollIntoView({ block: 'nearest' });
  };
  const hide = (): void => pop.current?.hidePopover();
  const pick = (c: Choice<T> | undefined): void => {
    if (!c) return;
    hide();
    if (c[0] !== value) set(c[0]);
  };

  // The rows exist only while they can be seen. They stay a moment longer, to fade out with the glass.
  const [filled, setFilled] = useState(false);
  useEffect(() => {
    if (open) return setFilled(true);
    const t = setTimeout(() => setFilled(false), 160);
    return () => clearTimeout(t);
  }, [open]);
  useEffect(() => {
    if (!open || !filled) return;
    go(choices.findIndex(([v]) => v === value), true);
    list.current?.focus({ preventScroll: true });
  }, [open, filled]);

  // Going to another window is a click elsewhere, too.
  useEffect(() => {
    if (!open) return;
    window.addEventListener('blur', hide);
    return () => window.removeEventListener('blur', hide);
  }, [open]);

  const onKeyDown = (e: React.KeyboardEvent): void => {
    const page = Math.max(1, Math.floor((list.current?.clientHeight ?? 0) / 40));
    if (e.key === 'ArrowDown') go(active + 1);
    else if (e.key === 'ArrowUp') go(active - 1);
    else if (e.key === 'PageDown') go(active + page);
    else if (e.key === 'PageUp') go(active - page);
    else if (e.key === 'Home') go(0);
    else if (e.key === 'End') go(choices.length - 1);
    else if (e.key === 'Enter' || e.key === ' ') pick(choices[active]);
    else if (e.key === 'Escape') hide();
    else if (e.key === 'Tab') return hide(); // and on to the next control
    else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      const hits = choices.flatMap(([, text], i) => (text.toLowerCase().startsWith(e.key.toLowerCase()) ? [i] : []));
      const next = hits.find((i) => i > active) ?? hits[0];
      if (next !== undefined) go(next);
    } else return;
    e.preventDefault();
    e.stopPropagation();
  };

  return (
    <>
      <button
        ref={button} id={id} type="button" className={short ? 'pick short' : 'pick'} popoverTarget={popId}
        aria-label={label && `${label}: ${choices.find(([v]) => v === value)?.[1] ?? value}`} title={label}
        role="combobox" aria-haspopup="listbox" aria-expanded={open} aria-controls={popId}
        onKeyDown={(e) => {
          if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
          e.preventDefault();
          button.current?.click();
        }}
      >
        <span>{short ?? choices.find(([v]) => v === value)?.[1] ?? value}</span><Icon name="chevron" size={short ? 14 : 16} />
      </button>
      <div ref={pop} id={popId} popover="auto" className="menu rim" onKeyDown={onKeyDown} onBeforeToggle={(e) => setOpen(e.newState === 'open')}>
        {filled && (
          <div ref={list} id={`${uid}-list`} className="choices" role="listbox" aria-labelledby={id} tabIndex={-1} aria-activedescendant={optionId(active)}>
            {choices.map((c, i) => (
              <div
                key={String(c[0])} id={optionId(i)} role="option" aria-selected={c[0] === value}
                className={i === active ? 'choice active' : 'choice'} onMouseMove={() => i !== active && setActive(i)} onClick={() => pick(c)}
              >
                <span className="mark">{c[0] === value && <Tick size={15} />}</span>
                <span className="name">{c[1]}</span>
                {c[2] && <span className="note">{c[2]}</span>}
              </div>
            ))}
          </div>
        )}
      </div>
    </>
  );
}
