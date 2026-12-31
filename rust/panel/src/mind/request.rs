//! Reads "open Google Docs in my browser and write a poem" as something to open at once and something left to do. No
//! model is involved: whoever asks for a place by name should not have to wait for one to look at the screen.
use super::{
    js::{len, re},
    places::{bare_name, has_search, is_site, plain},
};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    Open { what: String, browser: Option<String>, create: bool },
    Search { what: String, on: String, browser: Option<String> },
}

impl Target {
    pub fn browser(&mut self) -> &mut Option<String> {
        match self {
            Target::Open { browser, .. } | Target::Search { browser, .. } => browser,
        }
    }
    fn is_search(&self) -> bool {
        matches!(self, Target::Search { .. })
    }
    /// Without what stands around a name. Shown to the user and to the model.
    pub fn name(&self) -> String {
        match self {
            Target::Open { what, .. } => bare_name(what),
            Target::Search { what, .. } => what.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Step<T> {
    pub thing: T,
    pub target: Target,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Plan<T> {
    pub steps: Vec<Step<T>>,
    /// What the opened things do not settle, in the user's own words.
    pub rest: String,
}

/// Who knows what there is on this computer.
pub trait Known {
    type Thing: Clone;
    /// What goes by this name for certain. What it does not know is left to Claude.
    fn find(&mut self, t: &Target) -> Option<Self::Thing>;
    /// Has the last word on names that were asked for in a browser.
    fn guess(&mut self, t: &Target) -> Option<Self::Thing>;
    fn site(&self, thing: &Self::Thing) -> Option<String>;
}

const GREETING: &str = r"^(?:(?:hey|hi|hello|ok|okay|yo|alright|so)[\s,]+)?(?:glyphs?[\s,!.:]+)?(?:(?:can|could|would|will) (?:you|u) )?(?:(?:please|pls|just|now|quickly|go ahead and|i want (?:you|u) to|i need (?:you|u) to)[\s,]+)*";
const OPEN: &str = r"^(?:open(?: up)?|launch|start(?: up)?|run|load(?: up)?|visit|go(?: on)? to|go on(?:to)?|head (?:over )?to|navigate to|take me to|bring up|pull up|show me|switch to|get me to|browse to)\s+(?=\S)";
/// How a new thing to do begins. "Cats and dogs" stays together, "cats and play the first one" does not.
const DOING: &str = r"^(?:open|launch|start|run|go|visit|click|press|play|pick|choose|select|write|type|enter|send|reply|answer|tell|read|show|find|search|look|google|scroll|download|save|copy|paste|add|put|make|create|close|turn|set|change|buy|order|watch|listen|give|get|check|sign|log|delete|remove|rename|move|drag|fill|use|call|email|message|post|share|upload|print|zoom|switch|navigate|take|summari[sz]e|explain|pause|stop|skip|like|subscribe|help|work|do|let|see|try|join|then|please)\b";
const JOINT: &str = r"\s*[,;]\s*(?:and\s+)?(?:then\s+)?|\.\s+(?:then\s+)?|\s+and\s+then\s+|\s+then\s+|\s+and\s+";
const IN_BROWSER: &str = r"[\s,]+(?:in|on|with|using|through|inside)\s+(?:(?:my|the|a|an)\s+)?(?:(?:default|web|new)\s+)*((?:google |microsoft |mozilla )?(?:chrome|edge|firefox|brave|opera|vivaldi|safari)|browser|internet|web)(?:\s+browser)?$";

/// Which browser goes by this name, if any.
pub fn browser_named(text: &str) -> Option<String> {
    re!("(chrome|edge|firefox|brave|opera|vivaldi|safari)$", "i").get(&plain(text)).map(|h| h.all().into())
}

/// "cats on YouTube in Chrome": the browser comes off the end.
pub fn take_browser(text: &str) -> (String, Option<String>) {
    let (mut t, mut browser) = (re!("[.,!?]+$").put(text.trim(), ""), None);
    loop {
        let s = re!(r"[\s,]+(?:please|for me|now|thanks|thank you)$", "i").put(&t, "");
        let mut s = re!(r"[\s,]+in\s+(?:a\s+)?(?:new|another|separate)\s+(?:tab|window)$", "i").put(&s, "");
        if let Some((at, named)) = re!(IN_BROWSER, "i").get(&s).map(|m| (m.at(), m.n(1).and_then(browser_named))) {
            browser = Some(named.unwrap_or_else(|| "default".into()));
            s.truncate(at);
        }
        if s == t {
            return (t.trim().into(), browser);
        }
        t = s;
    }
}

/// `site` is the page that was just opened, where "search for cats" belongs, and `here` the one that was in front
/// already, where only these very words do. Without one, a search has to say that it means the web.
fn read_search(text: &str, browser: &Option<String>, site: Option<&str>, here: Option<&str>) -> Option<Target> {
    let found = |what: &str, on: &str| Some(Target::Search { what: re!(r"\s+online$", "i").put(what.trim(), ""), on: on.into(), browser: browser.clone() });
    if let Some(m) = re!(r"^google\s+(?:for\s+)?(.+)$", "i").get(text) {
        // "Google Docs" and "Google Drive" are names of their own.
        return if is_site(text) { None } else { found(m.n(1)?, "google") };
    }
    if let Some(m) = re!(r"^(?:search|look)\s+(?:on\s+|in\s+|through\s+)?(.+?)\s+for\s+(.+)$", "i").get(text)
        && has_search(m.n(1)?)
    {
        return found(m.n(2)?, m.n(1)?);
    }
    if let Some(m) = re!(r"^(?:search(?:\s+up)?(?:\s+for)?|look\s+(?:up|for)|find(?:\s+me)?|do\s+a\s+search\s+for)\s+(.+)\s+on\s+(.+)$", "i").get(text)
        && has_search(m.n(2)?)
    {
        return found(m.n(1)?, m.n(2)?);
    }
    if let Some(m) = re!(r"^(?:look\s+up|search\s+up|do\s+a\s+(?:google|web)\s+search\s+for|search\s+(?:the\s+)?(?:web|internet)\s+for)\s+(.+)$", "i").get(text) {
        return found(m.n(1)?, site.unwrap_or("google"));
    }
    let m = re!(r"^search(?:\s+for)?\s+(.+)$", "i").get(text)?;
    if browser.is_some() || site.is_some() || re!(r"\s+online$", "i").is(text) {
        return found(m.n(1)?, site.unwrap_or("google"));
    }
    // Words on the page itself are for Claude to find.
    let on_page = re!(r"^(?:the\s+)?(?:words?|phrase|text|letters?)\b|\b(?:page|document|file|folder|here|this|it|that)$|\b(?:in|on|within)\s+(?:this|that|the|my)\s+\S+(?:\s|$)", "i").is(m.n(1)?);
    here.filter(|_| !on_page).and_then(|h| found(m.n(1)?, h))
}

fn read_target(piece: &str, first: bool, site: Option<&str>, here: Option<&str>) -> Option<Target> {
    let (text, browser) = take_browser(&re!(r"^(?:please|also|now)\s+", "i").put(piece, ""));
    if let Some(search) = read_search(&text, &browser, site, here) {
        return Some(search);
    }
    if let Some(make) = re!(r"^(?:create|make|start)\s+(?=\S)", "i").get(&text).map(|m| &text[m.end()..])
        && re!(r"^(?:(?:a|an|me|new|blank|empty)\s+)*google\b", "i").is(make)
    {
        return Some(Target::Open { what: re!(r"^me\s+", "i").put(make, ""), browser, create: true });
    }
    // After "open Gmail and", a bare name goes on with the list.
    let what = match re!(OPEN, "i").get(&text) {
        Some(verb) => &text[verb.end()..],
        None if first => "",
        None => &text,
    };
    (!what.is_empty()).then(|| Target::Open { what: what.into(), browser, create: false })
}

/// Finds everything at the start of a request that can be opened at once. None when nothing can.
pub fn read<K: Known>(text: &str, known: &mut K, here: Option<&str>) -> Option<Plan<K::Thing>> {
    let whole = re!(GREETING, "i").put(text.trim(), "");
    if whole.contains('\n') || len(&whole) > 600 {
        return None;
    }
    let joints: Vec<(usize, usize)> = re!(JOINT, "gi").all(&whole).iter().map(|m| (m.at(), m.end())).collect();
    let starts: Vec<usize> = [0].into_iter().chain(joints.iter().map(|j| j.1)).collect();
    let ends: Vec<usize> = joints.iter().map(|j| j.0).chain([whole.len()]).collect();
    // Whether a new thing to do begins at this part.
    let doing: Vec<bool> = starts.iter().map(|s| re!(DOING, "i").is(&whole[*s..])).collect();
    let turns = |from: usize, to: usize| doing[from + 1..=to].iter().any(|d| *d);

    let mut steps: Vec<Step<K::Thing>> = Vec::new();
    let mut at = 0;
    while at < starts.len() {
        let site = steps.last().and_then(|s| known.site(&s.thing));
        let read = |to: usize| read_target(whole.get(starts[at]..ends[to]).unwrap_or(""), at == 0, site.as_deref(), if at == 0 { here } else { None });
        // The longest name first: "date and time settings" is one thing.
        let mut hit = (at..starts.len()).rev().find_map(|to| {
            let target = read(to).filter(|t| !(t.is_search() && turns(at, to)))?;
            Some((Step { thing: known.find(&target)?, target }, to))
        });
        if hit.is_none() {
            let mut to = starts.len() - 1;
            while to > at && turns(at, to) {
                to -= 1;
            }
            if (at == 0 || re!(OPEN, "i").is(&whole[starts[at]..]))
                && let Some(target) = read(to)
            {
                hit = known.guess(&target).map(|thing| (Step { thing, target }, to));
            }
        }
        let Some((mut step, to)) = hit else { break };
        // "Open YouTube and search for cats" is one page, not two.
        if let (Some(last), Some(site), Target::Search { on, .. }) = (steps.last_mut(), &site, &step.target)
            && plain(on) == plain(site)
        {
            let of = last.target.browser().clone();
            let mine = step.target.browser();
            *mine = mine.take().or(of);
            steps.pop();
        }
        steps.push(step);
        at = to + 1;
    }
    // "Open Gmail and YouTube in Firefox" means both.
    let mut of = steps.last_mut()?.target.browser().clone();
    for s in steps.iter_mut().rev().skip(1) {
        let mine = s.target.browser();
        *mine = mine.take().or(of);
        of = mine.clone();
    }
    let rest = starts.get(at).map_or("", |s| whole[*s..].trim());
    // Politeness at the end of a request is nothing left to do.
    let nothing = ["", "please", "thanks", "thank you", "thx", "for me", "now", "ok", "okay", "thats all", "nothing else"].contains(&plain(rest).as_str());
    Some(Plan { steps, rest: if nothing { String::new() } else { rest.into() } })
}
