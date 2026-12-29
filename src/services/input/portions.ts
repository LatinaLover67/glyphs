/** Cuts a text into what can be typed and what has to be pasted. Words stay in one piece. */
export function portions(text: string, missing: string[]): { text: string; paste: boolean }[] {
  const all: { text: string; paste: boolean }[] = [];
  for (const word of text.match(/\s+|\S+/gu) ?? []) {
    const paste = [...word].some((ch) => missing.includes(ch)), last = all.at(-1);
    if (last?.paste === paste) last.text += word;
    else all.push({ text: word, paste });
  }
  // A blank between two such words would otherwise mean pasting twice.
  for (let i = 1; i < all.length - 1; i++) if (all[i - 1]!.paste && all[i + 1]!.paste && /^ +$/.test(all[i]!.text)) {
    all.splice(i - 1, 3, { text: all[i - 1]!.text + all[i]!.text + all[i + 1]!.text, paste: true });
    i--;
  }
  return all;
}
