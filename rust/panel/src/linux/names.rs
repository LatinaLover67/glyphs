//! What people call the program behind a window, and which program it is.
use super::apps::{Entry, installed, of_class};
use crate::mind::js::re;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Names {
    apps: Option<(Instant, Vec<Entry>)>,
    names: HashMap<String, String>,
    programs: HashMap<u32, String>,
}

impl Names {
    /// By the class of its window.
    pub fn name(&mut self, class: &str) -> String {
        if let Some(n) = self.names.get(class) {
            return n.clone();
        }
        if self.apps.as_ref().is_none_or(|a| a.0.elapsed() > Duration::from_secs(60)) {
            self.apps = Some((Instant::now(), installed()));
        }
        let known = self.apps.as_ref().and_then(|a| of_class(class, &a.1)).map(|e| e.name.clone());
        let name = known.unwrap_or_else(|| plain(class));
        self.names.insert(class.into(), name.clone());
        name
    }

    /// The file it is run from.
    pub fn program(&mut self, pid: u32, otherwise: &str) -> String {
        if pid == 0 {
            return otherwise.into();
        }
        if self.programs.len() > 200 {
            self.programs.clear();
        }
        let p = self.programs.entry(pid).or_insert_with(|| {
            let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok().and_then(|p| Some(p.file_name()?.to_string_lossy().trim_end_matches(" (deleted)").to_owned())).unwrap_or_default();
            // Many programs are run by one of these, which says nothing about them.
            if re!(r"^(?:python|perl|ruby|node|java|gjs|bash|sh|bwrap|electron)[\d.]*$").is(&exe) { String::new() } else { exe }
        });
        if p.is_empty() { otherwise.into() } else { p.clone() }
    }
}

/// "org.gnome.text-editor" is "Text editor".
fn plain(class: &str) -> String {
    let last = re!("[-_]+").put_all(class.rsplit('.').next().unwrap_or(class), " ");
    let mut c = last.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_get_names() {
        assert_eq!((plain("org.gnome.text-editor").as_str(), plain("xterm").as_str(), plain("").as_str()), ("Text editor", "Xterm", ""));
        let mut n = Names::default();
        assert!(!n.program(std::process::id(), "").is_empty());
        assert_eq!((n.program(0, "x").as_str(), n.program(u32::MAX, "y").as_str()), ("x", "y"));
    }
}
