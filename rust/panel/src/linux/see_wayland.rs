//! Pictures of the screen from a Wayland desktop.
use crate::{
    still::Box2,
    watch::{Seen, Source},
};

pub fn open(_: Box2) -> Seen<Box<dyn Source>> {
    Err("This desktop does not hand out pictures of the screen.".into())
}

pub fn screens() -> Vec<crate::app::desktop::Display> {
    Vec::new()
}
