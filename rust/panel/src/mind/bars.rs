//! Finds the search bar of a website among the controls of its window. The bar of the browser itself also calls itself
//! a search bar, and is never meant.
use super::{
    js::{decode, re},
    ui::Element,
};
use serde::Serialize;

const SAYS: &str = r"search|look(?:ing)? for|what do you want to (?:play|listen|watch)|\bfind\b|\bsuche|buscar|busca\b|pesquis|recherche|\bcerca\b|zoeken|szukaj|\bsök|\bsøg|поиск|искать|検索|搜索|搜尋|검색";
/// The browser's own bar, in the languages and browsers that are around most.
const BROWSERS_OWN: &str = r"address|\burl\b|adress|dirección|endereço|indirizzo|адрес|アドレス|地址|주소|search with .+ or enter|ask google|\btabs?\b";
const OTHER: &str = r"menus?\b|settings|emoji|\bgifs?\b|history|bookmark|filter|\bin (?:this )?(?:page|document|chat|conversation|channel|video|playlist)\b|replace|\bpeople\b|contacts|^search in$|categor|department";
/// Nothing of these brings up a field.
const NO_WAY_IN: &str = "voice|image|photo|camera|lens|clear|close|recent|advanced|results|near me";
const BUTTON: &str = r"^(?:open )?(?:the )?(?:search|suche|buscar|pesquisar|rechercher|cerca|zoeken|поиск|検索|搜索)|\bto search$";

pub fn is_field(e: &Element) -> bool {
    (e.role == "textbox" || e.role == "combobox") && !e.secret
}

fn own(e: &Element) -> bool {
    re!(BROWSERS_OWN, "i").is(&e.name)
}

/// A field to look something up in, and nothing one could write a message in.
pub fn is_search_bar(e: &Element) -> bool {
    is_field(e) && e.bounds.height <= 90.0 && re!(SAYS, "i").is(&e.name) && !own(e) && !re!(OTHER, "i").is(&e.name)
}

/// Where the browser is, as its own bar tells it.
pub fn address_in<'e>(all: impl IntoIterator<Item = &'e Element>) -> String {
    all.into_iter().find(|e| is_field(e) && own(e)).and_then(|e| e.value.clone()).unwrap_or_default()
}

/// Whether these words were really looked up: they stand in the title, in the address or in the search bar of the page.
pub fn landed(what: &str, title: &str, address: &str) -> bool {
    let flat = |s: &str| re!(r"[^\p{L}\p{N}]+", "gu").put_all(&re!(r"\+|%20|%2b|%2520", "gi").put_all(&s.to_lowercase(), " "), " ").trim().to_string();
    let open = decode(address).unwrap_or_else(|| address.into());
    let words = flat(what);
    !re!("verif|captcha|robot|denied|just a moment|attention required", "i").is(title) && !words.is_empty() && [title, &open].iter().any(|s| format!(" {} ", flat(s)).contains(&format!(" {words} ")))
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Found {
    pub at: (f64, f64),
    pub on: Element,
    /// Only a button so far. The field comes up once it is pressed.
    pub button: bool,
}

/// The topmost one, because that is the one of the whole site. `pressed`: the button has been tried.
pub fn find<'e>(all: impl IntoIterator<Item = &'e Element>, pressed: bool) -> Option<Found> {
    let all: Vec<&Element> = all.into_iter().filter(|e| e.enabled && e.bounds.width > 8.0 && e.bounds.height > 8.0).collect();
    let top = |some: Vec<&Element>| some.into_iter().min_by(|a, b| a.bounds.y.total_cmp(&b.bounds.y).then(b.bounds.width.total_cmp(&a.bounds.width))).cloned();
    let is = |on: Element, button| Found { at: (on.bounds.x + on.bounds.width / 2.0, on.bounds.y + on.bounds.height / 2.0), on, button };
    if let Some(e) = top(all.iter().copied().filter(|e| is_search_bar(e)).collect()) {
        return Some(is(e, false));
    }
    let way_in = |e: &&Element| {
        (e.role == "button" || e.role == "link") && super::js::len(&e.name) <= 40 && re!(BUTTON, "i").is(&e.name) && !own(e) && !re!(OTHER, "i").is(&e.name) && !re!(NO_WAY_IN, "i").is(&e.name)
    };
    top(if pressed { Vec::new() } else { all.into_iter().filter(way_in).collect() }).map(|e| is(e, true))
}
