/** "18 times 240", "15% of 80", "(3 + 4) / 2". Null for everything that is not plainly a sum. */
export function sum(text: string): number | null {
  const t = text.toLowerCase().replace(/(\d),(?=\d{3}(?!\d))/g, '$1').replace(/\bpercent\b/g, '%')
    .replace(/\bmultiplied by\b|\btimes\b|×|(?<=\d\s*)x(?=\s*\d)/g, '*').replace(/\bdivided by\b|\bover\b|÷/g, '/').replace(/\bplus\b/g, '+').replace(/\bminus\b|−|–/g, '-')
    .replace(/(\d+(?:\.\d+)?)\s*%\s*of\b/g, '$1/100*').replace(/\s+/g, ' ').trim();
  // A bare number is no question, and "24/12/2026" is a day.
  if (!/^[\d\s.()+*/^-]{3,120}$/.test(t) || !/\d\s*[+*/^-]\s*[-(\d.]/.test(t) || /\d \d/.test(t) || /^\d{1,4}([/-])\d{1,2}\1\d{1,4}$|^\d{3}-\d{4}$/.test(t)) return null;
  const parts = t.match(/\d+(?:\.\d+)?|\.\d+|[()+*/^-]/g) ?? [];
  if (parts.join('') !== t.replace(/ /g, '')) return null;
  let i = 0;
  const value = (): number => {
    const p = parts[i++];
    if (p === '-') return -power();
    if (p === '(') {
      const v = added();
      return parts[i++] === ')' ? v : NaN;
    }
    return p === undefined ? NaN : Number(p);
  };
  const power = (): number => {
    const v = value();
    return parts[i] === '^' ? (i++, v ** power()) : v;
  };
  const row = (next: () => number, signs: string): number => {
    let v = next();
    while (parts[i] && signs.includes(parts[i]!)) {
      const sign = parts[i++], w = next();
      v = sign === '*' ? v * w : sign === '/' ? v / w : sign === '+' ? v + w : v - w;
    }
    return v;
  };
  const added = (): number => row(() => row(power, '*/'), '+-');
  const v = added();
  return i === parts.length && Number.isFinite(v) && Math.abs(v) < 1e15 ? Number(v.toPrecision(12)) : null;
}
