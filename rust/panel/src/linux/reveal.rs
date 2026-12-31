//! In Sway and KDE an app that fills the screen covers everything, also the panel. When the user has to decide something,
//! they have to see it. This puts the panel in front, and what comes back makes the screen as it was, because the next click
//! counts on that.
use super::{
    tiles::{is_sway, sway},
    x::{kde, wayland},
};
use crate::{app::part::is_ours, mind::ui::Window};
use serde_json::Value;
use std::{thread::sleep, time::Duration};

pub type Undo = Box<dyn FnOnce() + Send>;

/// The one that fills the screen.
fn full(n: &Value) -> Option<u64> {
    if n["fullscreen_mode"].as_u64().unwrap_or(0) > 0 && n["pid"].as_u64().unwrap_or(0) > 0 && n["visible"] != false {
        return n["id"].as_u64();
    }
    ["nodes", "floating_nodes"].iter().filter_map(|k| n[*k].as_array()).flatten().find_map(full)
}

pub fn reveal(windows: impl Fn() -> Vec<Window>, focus: impl Fn(&str) -> bool + Send + 'static) -> Undo {
    if !wayland() {
        return Box::new(|| {});
    }
    if is_sway()
        && let Some(id) = sway(4, "").as_ref().and_then(full)
    {
        // Whatever gets the keyboard there comes out from under it.
        sway(0, "[class=\"^Glyphs$\" title=\"^Glyphs$\"] focus");
        return Box::new(move || {
            sway(0, &format!("[con_id={id}] focus"));
            sway(0, &format!("[con_id={id}] fullscreen enable"));
            sleep(Duration::from_millis(150));
        });
    }
    if kde() {
        let all = windows();
        if let (Some(f), Some(own)) = (all.iter().find(|w| w.focused && w.full), all.iter().find(|w| is_ours(w.pid) && w.title == "Glyphs"))
            && focus(&own.id)
        {
            let id = f.id.clone();
            return Box::new(move || {
                focus(&id);
                sleep(Duration::from_millis(100));
            });
        }
    }
    Box::new(|| {})
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn the_one_that_fills_the_screen_is_found() {
        let w = |id: u32, full: u32| json!({ "id": id, "pid": 7, "visible": true, "fullscreen_mode": full });
        assert_eq!(super::full(&json!({ "fullscreen_mode": 1, "nodes": [{ "nodes": [w(3, 0)], "floating_nodes": [w(4, 1)] }] })), Some(4));
        assert_eq!(super::full(&json!({ "nodes": [w(3, 0)] })), None);
    }
}
