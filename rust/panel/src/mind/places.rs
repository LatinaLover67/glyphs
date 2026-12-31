//! Places that open by address: websites, searches, settings pages and folders. "Open Google Docs in my browser" needs
//! no picture and no thinking, only someone who knows where Google Docs is.
use super::{
    js::{Re, encode, len, nfkc, re, trim},
    lists::{NEW, PAGES, SITES},
};
use serde::Serialize;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Place {
    Web {
        name: String,
        url: String,
        /// To be looked up there, with the search bar of the site itself.
        #[serde(skip_serializing_if = "Option::is_none")]
        seek: Option<String>,
    },
    Settings { name: String, url: String },
    Folder { name: String, folder: &'static str },
}

/// Lower case, no punctuation, single spaces.
pub fn plain(s: &str) -> String {
    let t = nfkc(&s.to_lowercase()).replace(['’', '\''], "");
    if t.is_ascii() {
        return t.split(|c: char| !c.is_ascii_alphanumeric() && c != '+').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    }
    re!(r"[^\p{L}\p{N}+]+", "gu").put_all(&t, " ").trim().into()
}

struct Site {
    name: &'static str,
    url: &'static str,
    search: &'static str,
}

static KNOWN: LazyLock<HashMap<String, Site>> = LazyLock::new(|| {
    SITES.iter().flat_map(|(names, url, search)| names.split('|').map(move |n| (plain(n), Site { name: names.split('|').next().unwrap_or(n), url, search }))).collect()
});

/// Endings that are an address when written without "https://". "notes.md" and "setup.sh" are files.
const BARE: &str = r"^(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+(?:com|org|net|edu|gov|io|ai|app|dev|co|me|tv|gg|info|online|store|shop|site|xyz|us|uk|ca|au|nz|ie|de|at|ch|fr|es|it|pt|nl|be|dk|se|no|fi|pl|cz|eu|br|mx|ar|cl|jp|kr|in|za|so|to|ly|fm|page|blog|news|wiki|live|cloud|tech|games?)(?::\d{1,5})?(?:[/?#]\S*)?$";

/// The parts of an address. Only web pages, only plain names of computers, and never with a password in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    pub origin: String,
    pub host: String,
    rest: String,
}

impl Address {
    pub fn href(&self) -> String {
        format!("{}{}", self.origin, self.rest)
    }
    /// It can carry nothing away with it. The model may only open those: it could have read the address on a page that
    /// wants something.
    pub fn is_harmless(&self) -> bool {
        !self.rest.trim_end_matches(['?', '#']).contains(['?', '#']) && len(&self.href()) <= 100
    }
}

/// An address that was typed or spoken, or None when it is none.
pub fn read_address(text: &str) -> Option<Address> {
    let t = re!(r"\s+dot\s+", "gi").put_all(text.trim(), ".");
    let t = re!(r"\s+slash\s+", "gi").put_all(&t, "/");
    let t = re!("[.,!?]+$").put(&t, "");
    let full = if re!(r"^https?:\/\/", "i").is(&t) { t } else if re!(BARE, "i").is(&t) { format!("https://{t}") } else { return None };
    if full.contains(char::is_whitespace) || len(&full) > 2000 {
        return None;
    }
    let (scheme, rest) = full.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let rest = rest.trim_start_matches(['/', '\\']);
    let (place, rest) = rest.split_at(rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len()));
    let (host, port) = place.split_once(':').unwrap_or((place, ""));
    let host = host.to_ascii_lowercase();
    // An "@" would be a name and a password before the real place.
    if host.is_empty() || !host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.' || b == b'_') || !host.contains(|c: char| c != '.') {
        return None;
    }
    let port: Option<u16> = if port.is_empty() { None } else { Some(port.parse().ok()?) };
    let port = port.filter(|p| *p != if scheme == "https" { 443 } else { 80 }).map_or(String::new(), |p| format!(":{p}"));
    let (path, more) = rest.split_at(rest.find(['?', '#']).unwrap_or(rest.len()));
    Some(Address { origin: format!("{scheme}://{host}{port}"), host, rest: tidy(path) + &safe(more, " \"<>'") })
}

fn tidy(path: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let path = path.replace('\\', "/");
    let mut all = path.split('/').skip(1).peekable();
    while let Some(p) = all.next() {
        let last = all.peek().is_none();
        match p.to_ascii_lowercase().replace("%2e", ".").as_str() {
            ".." => {
                parts.pop();
                if last {
                    parts.push(String::new());
                }
            }
            "." => {
                if last {
                    parts.push(String::new());
                }
            }
            _ => parts.push(safe(p, " \"<>`{}^")),
        }
    }
    format!("/{}", parts.join("/"))
}

fn safe(s: &str, not: &str) -> String {
    s.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() && !not.contains(c) { c.to_string() } else { c.to_string().bytes().map(|b| format!("%{b:02X}")).collect() }).collect()
}

fn web(name: &str, url: &str) -> Place {
    Place::Web { name: name.into(), url: url.into(), seek: None }
}

pub fn is_site(name: &str) -> bool {
    KNOWN.contains_key(&plain(name))
}

pub fn has_search(name: &str) -> bool {
    KNOWN.get(&plain(name)).is_some_and(|s| !s.search.is_empty()) || read_address(name).is_some()
}

/// Looks something up. On a website that is done with its own search bar, the way a person would.
pub fn search_for(what: &str, on: &str) -> Option<Place> {
    let words = what.trim();
    if words.is_empty() {
        return None;
    }
    if let Some(s) = KNOWN.get(&plain(on)).filter(|s| !s.search.is_empty()) {
        // For these, the address of the results is what everybody means by looking something up on the web.
        return Some(if ["Google", "Google Images", "Bing", "DuckDuckGo"].contains(&s.name) {
            web(&format!("{}, looking for “{words}”", s.name), &format!("{}{}", s.search, encode(words)))
        } else {
            Place::Web { name: s.name.into(), url: s.url.into(), seek: Some(words.into()) }
        });
    }
    let a = read_address(on)?;
    Some(Place::Web { name: a.host.strip_prefix("www.").unwrap_or(&a.host).into(), url: a.origin, seek: Some(words.into()) })
}

pub fn is_browser(app: &str) -> bool {
    re!("^(chrome|google chrome|chromium|msedge|microsoft edge|firefox|brave|opera|vivaldi|arc|safari|zen|librewolf|waterfox)", "i").is(app)
}

/// The parts of a window's title that come from the page: "Cats - YouTube and 3 more pages - Personal - Microsoft Edge"
/// has two.
fn parts(title: &str) -> Vec<String> {
    let title = title.replace(['\u{200b}', '\u{200e}', '\u{200f}', '\u{feff}'], "");
    let all = re!(r"\s+[-–—]\s+").split(&title);
    let end = all.iter().rposition(|p| re!(r"^(?:google chrome|chromium|microsoft ?edge|(?:mozilla )?firefox|brave|opera|vivaldi|safari)\b", "i").is(p));
    let page = &all[..end.filter(|e| *e > 0).unwrap_or(all.len())];
    let of = |p: &&str| {
        let p = re!(r" and \d+ more pages?$", "i").put(p, "");
        let p = re!(r"^\(\d+\+?\)\s*").put(&p, "");
        re!(r"\s+[|·•/:]\s+|:\s+").split(&p).into_iter().map(plain).filter(|p| !p.is_empty()).collect::<Vec<_>>()
    };
    page.iter().flat_map(of).collect()
}

/// The website a window shows, when its title says so. What comes last counts: "YouTube - Google Docs" is a document.
pub fn site_in(title: &str) -> Option<&'static str> {
    parts(title).iter().rev().find_map(|p| {
        let site = KNOWN.get(p).or_else(|| KNOWN.get(&re!(r" com\b.*$").put(p, ""))).or_else(|| KNOWN.get(p.strip_suffix(" search").unwrap_or(p)));
        site.map(|s| s.name)
    })
}

/// Whether a page that was just opened has arrived.
pub fn shows(title: &str, site: &str) -> bool {
    let s = re!(r"^www\.|\.[a-z.]+$", "gi").put_all(site, "");
    let close = plain(&re!(" (?:store|web)$", "i").put(&s, "")).replace(' ', "");
    let name = plain(site);
    parts(title).iter().any(|p| *p == name || (len(&close) > 1 && p.replace(' ', "").contains(&close)))
}

static PAGE: LazyLock<HashMap<&'static str, (&'static str, bool)>> = LazyLock::new(|| {
    PAGES.iter().flat_map(|(names, page)| names.split('|').map(move |n| (n.strip_suffix('!').unwrap_or(n), (*page, n.ends_with('!'))))).collect()
});

/// `loose`: the name of the page alone will do, as in the Start menu.
fn settings(name: &str, loose: bool) -> Option<Place> {
    let m = re!("^(?:windows )?(.+) settings?(?: page)?$|^settings? (?:for|of) (?:the |my )?(.+)$").get(name);
    let topic = m.and_then(|m| m.any(&[1, 2]));
    let (page, alone) = PAGE.get(topic.unwrap_or(name))?;
    (topic.is_some() || loose || *alone).then(|| Place::Settings { name: format!("the {} settings", topic.unwrap_or(name)), url: format!("ms-settings:{page}") })
}

fn folder(name: &str, said: &str) -> Option<Place> {
    let of = name.strip_suffix(" folder").filter(|n| !n.is_empty());
    let folder = match of.unwrap_or(name) {
        "downloads" | "download" => "downloads",
        "documents" => "documents",
        "pictures" => "pictures",
        "videos" => "videos",
        "music" => "music",
        "desktop" => "desktop",
        _ => return None,
    };
    // "Open videos" could mean anything, "open my videos" and "open the videos folder" do not.
    let sure = of.is_some() || name == "downloads" || plain(said).starts_with("my ");
    sure.then(|| Place::Folder { name: format!("your {folder} folder"), folder })
}

/// Without the words around a name that say nothing: "the Google Docs website, please".
pub fn bare_name(text: &str) -> String {
    let mut t = re!("^[\"“'‘]+|[\"”'’.,!?]+$", "g").put_all(trim(text), "");
    loop {
        let s = re!(r"^(?:up|the|my|a|an|to|this)\s+", "i").put(&t, "");
        let s = re!(r"[\s,]+(?:app|application|program|website|web\s?site|site|web\s?page|homepage|home page|for me|please|now|real quick|quickly|again|thanks|thank you)[.!?]*$", "i").put(&s, "");
        let s = trim(&s).to_string();
        if s == t {
            return t;
        }
        t = s;
    }
}

static MAKES: LazyLock<Vec<Re>> = LazyLock::new(|| NEW.iter().map(|n| Re::new(n.0, "")).collect());

/// A place that goes by exactly this name. With `loose`, a settings page needs no more than its topic.
pub fn find(said: &str, windows: bool, loose: bool, create: bool) -> Option<Place> {
    let name = plain(&bare_name(said));
    let fresh = re!("^(?:(?:new|blank|empty|fresh) )+").get(&name).map(|h| h.end());
    if fresh.is_some() || create {
        let i = MAKES.iter().position(|re| re.is(&name[fresh.unwrap_or(0)..]))?;
        return Some(web(NEW[i].1, NEW[i].2));
    }
    if ["web browser", "webbrowser", "browser", "internet", "the internet", "web"].contains(&name.as_str()) {
        return Some(web("your browser", "https://www.google.com/"));
    }
    if let Some(s) = KNOWN.get(&name) {
        return Some(web(s.name, s.url));
    }
    if windows { settings(&name, loose) } else { None }.or_else(|| folder(&name, said))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let href = |s| read_address(s).map(|a| a.href());
        assert_eq!(href("Example dot com slash news").as_deref(), Some("https://example.com/news"));
        assert_eq!(href("HTTPS://Example.com:443/a/../b?x=1").as_deref(), Some("https://example.com/b?x=1"));
        for no in ["notes.md", "https://me:secret@example.com", "https://example.com:99999", "file:///c:/x", "https://"] {
            assert_eq!(href(no), None, "{no}");
        }
        assert!(read_address("example.com/a").unwrap().is_harmless() && !read_address("example.com/?a=1").unwrap().is_harmless());
    }

    #[test]
    fn places_and_what_a_window_shows() {
        assert!(matches!(find("the Google Docs website, please", true, false, false), Some(Place::Web { name, .. }) if name == "Google Docs"));
        assert!(matches!(find("bluetooth", true, false, false), Some(Place::Settings { url, .. }) if url == "ms-settings:bluetooth"));
        assert_eq!((find("display", true, false, false), find("videos", true, false, false)), (None, None));
        assert_eq!(site_in("Cats - YouTube and 3 more pages - Personal - Microsoft Edge"), Some("YouTube"));
        assert!(shows("Amazon.com. Spend less. - Google Chrome", "Amazon"));
        assert!(matches!(search_for("cats", "youtube"), Some(Place::Web { seek: Some(s), .. }) if s == "cats"));
    }
}
