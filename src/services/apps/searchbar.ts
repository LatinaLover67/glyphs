import type { UiElement } from '../ui-tree/types.ts';

/**
 * Finds the search bar of a website among the controls of its window. The bar
 * of the browser itself also calls itself a search bar, and is never meant.
 */

const SAYS = /search|look(?:ing)? for|what do you want to (?:play|listen|watch)|\bfind\b|\bsuche|buscar|busca\b|pesquis|recherche|\bcerca\b|zoeken|szukaj|\bsök|\bsøg|поиск|искать|検索|搜索|搜尋|검색/i;
/** The browser's own bar, in the languages and browsers that are around most. */
const BROWSERS_OWN = /address|\burl\b|adress|dirección|endereço|indirizzo|адрес|アドレス|地址|주소|search with .+ or enter|ask google|\btabs?\b/i;
const OTHER = /menus?\b|settings|emoji|\bgifs?\b|history|bookmark|filter|\bin (?:this )?(?:page|document|chat|conversation|channel|video|playlist)\b|replace|\bpeople\b|contacts|^search in$|categor|department/i;
/** Nothing of these brings up a field. */
const NO_WAY_IN = /voice|image|photo|camera|lens|clear|close|recent|advanced|results|near me/i;

const middle = (e: UiElement): { x: number; y: number } => ({ x: e.bounds.x + e.bounds.width / 2, y: e.bounds.y + e.bounds.height / 2 });

/** As much of a control as it takes to know what it is. */
export type Field = Pick<UiElement, 'role' | 'name'> & { secret?: boolean; bounds?: { height: number } };

export const isField = (e: Field | null): boolean => e !== null && (e.role === 'textbox' || e.role === 'combobox') && !e.secret;

/** A field to look something up in, and nothing one could write a message in. */
export const isSearchBar = (e: Field | null): boolean =>
  e !== null && isField(e) && (e.bounds?.height ?? 0) <= 90 && SAYS.test(e.name) && !BROWSERS_OWN.test(e.name) && !OTHER.test(e.name);

/** Where the browser is, as its own bar tells it. */
export const addressIn = (elements: Iterable<UiElement>): string => [...elements].find((e) => isField(e) && BROWSERS_OWN.test(e.name))?.value ?? '';

/** Whether these words were really looked up: they stand in the title, in the address or in the search bar of the page. */
export function landed(what: string, title: string, address: string): boolean {
  const flat = (s: string): string => s.toLowerCase().replace(/\+|%20|%2b|%2520/gi, ' ').replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
  let open = address;
  try { open = decodeURIComponent(address); } catch { /* Then as it is. */ }
  const words = flat(what);
  return !/verif|captcha|robot|denied|just a moment|attention required/i.test(title) && words.length > 0 && [title, open].some((s) => ` ${flat(s)} `.includes(` ${words} `));
}

export interface Found {
  at: { x: number; y: number };
  on: UiElement;
  /** Only a button so far. The field comes up once it is pressed. */
  button: boolean;
}

/** The topmost one, because that is the one of the whole site. `pressed`: the button has been tried. */
export function findSearchBar(elements: Iterable<UiElement>, pressed = false): Found | null {
  const top = (a: UiElement, b: UiElement): number => a.bounds.y - b.bounds.y || b.bounds.width - a.bounds.width;
  const all = [...elements].filter((e) => e.enabled && e.bounds.width > 8 && e.bounds.height > 8);
  const field = all.filter(isSearchBar).sort(top)[0];
  if (field) return { at: middle(field), on: field, button: false };
  const button = pressed ? undefined : all.filter((e) => (e.role === 'button' || e.role === 'link') && e.name.length <= 40 && /^(?:open )?(?:the )?(?:search|suche|buscar|pesquisar|rechercher|cerca|zoeken|поиск|検索|搜索)|\bto search$/i.test(e.name)
    && !BROWSERS_OWN.test(e.name) && !OTHER.test(e.name) && !NO_WAY_IN.test(e.name)).sort(top)[0];
  return button ? { at: middle(button), on: button, button: true } : null;
}
