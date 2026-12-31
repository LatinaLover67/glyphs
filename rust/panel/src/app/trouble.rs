//! What can go wrong with Claude, in words for the user.
use crate::mind::js::{first, re};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Stopped,
    Aborted,
    BadOutput,
    Offline,
    Limit,
    SignedOut,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Stopped => "stopped",
            Kind::Aborted => "aborted",
            Kind::BadOutput => "bad-output",
            Kind::Offline => "offline",
            Kind::Limit => "limit",
            Kind::SignedOut => "signed-out",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trouble {
    pub kind: Kind,
    /// The program's own words, for those who want to know.
    pub detail: String,
}

impl Trouble {
    pub fn new(kind: Kind, detail: &str) -> Trouble {
        Trouble { kind, detail: first(detail, 400).into() }
    }

    /// From the program's own words to the few cases that call for something different.
    pub fn read(said: &str) -> Kind {
        if re!(r"rate_limit|\blimit\b|billing|credit", "i").is(said) {
            Kind::Limit
        } else if re!(r"authenticat|oauth|\/login|log ?in|unauthori[sz]ed|\b40[13]\b|api key", "i").is(said) {
            Kind::SignedOut
        } else if re!(r"connect|network|offline|ENOTFOUND|ECONN|ETIMEDOUT|EAI_AGAIN|fetch failed|timed? ?out|overloaded|server_error|\b5\d\d\b", "i").is(said) {
            Kind::Offline
        } else {
            Kind::Stopped
        }
    }

    pub fn words(&self) -> &'static str {
        match self.kind {
            Kind::Stopped => "The model stopped working.",
            Kind::Aborted => "Stopped.",
            Kind::BadOutput => "The model replied in a form that could not be used.",
            Kind::Offline => "Claude cannot be reached. Glyphs needs the internet to think.",
            Kind::Limit => "Your Claude limit is used up for now.",
            Kind::SignedOut => "Claude is not connected. Sign in once, and Glyphs can think.",
        }
    }
}

impl From<Kind> for Trouble {
    fn from(kind: Kind) -> Trouble {
        Trouble { kind, detail: String::new() }
    }
}
