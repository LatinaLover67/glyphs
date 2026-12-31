import type { UiElement } from '../ui-tree/types.ts';

/** What can be clicked by its name. */
const CLICKABLE = new Set(['button', 'link', 'menuitem', 'tab', 'checkbox', 'radio', 'splitbutton', 'headeritem', 'combobox', 'listitem', 'treeitem', 'dataitem', 'textbox']);
const words = (name: string): string => name.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
const within = (a: UiElement, b: UiElement): boolean =>
  a.bounds.x >= b.bounds.x - 1 && a.bounds.y >= b.bounds.y - 1 && a.bounds.x + a.bounds.width <= b.bounds.x + b.bounds.width + 1 && a.bounds.y + a.bounds.height <= b.bounds.y + b.bounds.height + 1;

/** Arrows, dots and capitals around a name make no difference. A name of nothing but signs has to be the same. */
export const sameName = (a: string, b: string): boolean => (words(a) || words(b) ? words(a) === words(b) : a.trim() === b.trim());

/** Every control with this name that can be clicked now. A link inside a button of the same name is one of them, not two. */
export function called(elements: Map<string, UiElement>, name: string): [string, UiElement][] {
  const all = [...elements].filter(([, e]) => e.enabled && !e.secret && CLICKABLE.has(e.role) && sameName(e.name, name));
  const apart = all.filter(([, e], i) => !all.some(([, o], k) => k !== i && within(e, o) && (!within(o, e) || k < i)));
  const exact = apart.filter(([, e]) => e.name.trim() === name.trim());
  return exact.length === 1 ? exact : apart;
}

/** For Claude, when the name was wrong. */
export const namesOf = (elements: Map<string, UiElement>): string[] =>
  [...new Set([...elements.values()].filter((e) => e.enabled && !e.secret && CLICKABLE.has(e.role) && e.name.trim() && e.name.length <= 40).map((e) => e.name.trim()))].slice(0, 14);
