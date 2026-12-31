//! What the keyboard says, in the numbers that Windows has for keys, because everything here thinks in those.
use winit::{
    event::KeyEvent,
    keyboard::{Key, KeyCode, KeyLocation, ModifiersState, NamedKey, PhysicalKey},
    platform::modifier_supplement::KeyEventExtModifierSupplement,
};

fn named(k: NamedKey) -> u16 {
    use NamedKey as N;
    match k {
        N::Shift => 0x10,
        N::Control => 0x11,
        N::Alt | N::AltGraph => 0x12,
        N::Super | N::Meta => 0x5b,
        N::Backspace => 0x08,
        N::Tab => 0x09,
        N::Enter => 0x0d,
        N::Pause => 0x13,
        N::Escape => 0x1b,
        N::Space => 0x20,
        N::PageUp => 0x21,
        N::PageDown => 0x22,
        N::End => 0x23,
        N::Home => 0x24,
        N::ArrowLeft => 0x25,
        N::ArrowUp => 0x26,
        N::ArrowRight => 0x27,
        N::ArrowDown => 0x28,
        N::Insert => 0x2d,
        N::Delete => 0x2e,
        N::ScrollLock => 0x91,
        N::F1 => 0x70,
        N::F2 => 0x71,
        N::F3 => 0x72,
        N::F4 => 0x73,
        N::F5 => 0x74,
        N::F6 => 0x75,
        N::F7 => 0x76,
        N::F8 => 0x77,
        N::F9 => 0x78,
        N::F10 => 0x79,
        N::F11 => 0x7a,
        N::F12 => 0x7b,
        N::F13 => 0x7c,
        N::F14 => 0x7d,
        N::F15 => 0x7e,
        N::F16 => 0x7f,
        N::F17 => 0x80,
        N::F18 => 0x81,
        N::F19 => 0x82,
        N::F20 => 0x83,
        N::F21 => 0x84,
        N::F22 => 0x85,
        N::F23 => 0x86,
        N::F24 => 0x87,
        _ => 0,
    }
}

/// The letters that belong to shortcuts, by where they are, for keyboards that write others.
fn by_place(k: PhysicalKey) -> char {
    use KeyCode as C;
    match k {
        PhysicalKey::Code(C::KeyA) => 'A',
        PhysicalKey::Code(C::KeyC) => 'C',
        PhysicalKey::Code(C::KeyV) => 'V',
        PhysicalKey::Code(C::KeyX) => 'X',
        PhysicalKey::Code(C::KeyY) => 'Y',
        PhysicalKey::Code(C::KeyZ) => 'Z',
        _ => '\0',
    }
}

/// Its number, 0 for one without, and what it is called in the settings.
pub fn number(e: &KeyEvent) -> (u16, String) {
    let sign = match e.key_without_modifiers() {
        Key::Named(k) => {
            let vk = named(k);
            return (vk, crate::leaf::name_of(vk, e.location == KeyLocation::Right || k == NamedKey::AltGraph).unwrap_or_default());
        }
        Key::Character(s) => s.chars().next().unwrap_or('\0').to_ascii_uppercase(),
        _ => '\0',
    };
    let c = if sign.is_ascii() { sign } else { by_place(e.physical_key) };
    (if c.is_ascii_alphanumeric() { c as u16 } else { 0 }, if c.is_ascii_graphic() { c.into() } else { String::new() })
}

pub fn held(m: ModifiersState, vk: i32) -> bool {
    match vk {
        0x10 => m.shift_key(),
        0x11 => m.control_key(),
        0x12 => m.alt_key(),
        _ => false,
    }
}
