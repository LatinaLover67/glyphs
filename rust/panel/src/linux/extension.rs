//! GNOME tells no app where windows are. This small extension does, and only to whoever knows the key that lies beside it,
//! which only the user's own programs can read. It is put there when the user presses the button for it.
use super::{apps::place, pc::said};
use crate::mind::js::re;
use std::{io::Read, os::unix::fs::OpenOptionsExt, path::PathBuf};

pub const NAME: &str = "windows@glyphs.app";

const BODY: &str = r#"
const NORMAL = [Meta.WindowType.NORMAL, Meta.WindowType.DIALOG, Meta.WindowType.MODAL_DIALOG, Meta.WindowType.UTILITY];

class Windows {
  constructor(folder) {
    const [, bytes] = GLib.file_get_contents(folder + '/key');
    this._key = new TextDecoder().decode(bytes).trim();
    this._object = Gio.DBusExportedObject.wrapJSObject(`<node><interface name="app.glyphs.Windows">
<method name="Windows"><arg type="s" direction="in"/><arg type="s" direction="out"/></method>
<method name="Focus"><arg type="s" direction="in"/><arg type="s" direction="in"/></method>
<method name="Pointer"><arg type="s" direction="in"/><arg type="i" direction="out"/><arg type="i" direction="out"/></method>
</interface></node>`, this);
    this._object.export(Gio.DBus.session, '/app/glyphs/Windows');
  }
  _check(key) {
    if (!this._key || key !== this._key) throw new Error('This is only for Glyphs.');
  }
  _all() {
    return global.get_window_actors().map((a) => a.meta_window).filter((w) => w && NORMAL.includes(w.get_window_type())).reverse();
  }
  Windows(key) {
    this._check(key);
    const front = global.display.focus_window;
    return JSON.stringify(this._all().map((w) => {
      const r = w.get_frame_rect();
      return {
        id: String(w.get_id()), title: w.get_title() || '', kind: w.get_gtk_application_id() || w.get_wm_class() || '', pid: w.get_pid(),
        box: { x: r.x, y: r.y, width: r.width, height: r.height }, focused: w === front, minimized: w.minimized || !w.showing_on_its_workspace(),
      };
    }));
  }
  Focus(key, id) {
    this._check(key);
    const w = this._all().find((v) => String(v.get_id()) === id);
    if (w) Main.activateWindow(w);
  }
  Pointer(key) {
    this._check(key);
    const [x, y] = global.get_pointer();
    return [Math.round(x), Math.round(y)];
  }
  end() {
    this._object.unexport();
  }
}
"#;

/// GNOME 45 changed how they are written.
fn files(major: u32) -> [(&'static str, String); 2] {
    let modern = major >= 45;
    let versions: Vec<String> = if modern { (45..45 + (major - 41).max(6)).map(|v| v.to_string()).collect() } else { ["42", "43", "44"].map(Into::into).into() };
    let about = serde_json::json!({ "uuid": NAME, "name": "Glyphs", "description": "Tells Glyphs where windows are, so that it can read their buttons.", "url": "https://getglyphs.vercel.app", "version": 1, "shell-version": versions });
    let code = if modern {
        format!(
            "import Gio from 'gi://Gio';\nimport GLib from 'gi://GLib';\nimport Meta from 'gi://Meta';\nimport {{ Extension }} from 'resource:///org/gnome/shell/extensions/extension.js';\nimport * as Main from 'resource:///org/gnome/shell/ui/main.js';\n{BODY}\nexport default class extends Extension {{\n  enable() {{ this._windows = new Windows(this.path); }}\n  disable() {{ this._windows?.end(); this._windows = null; }}\n}}\n"
        )
    } else {
        format!(
            "const {{ Gio, GLib, Meta }} = imports.gi;\nconst Main = imports.ui.main;\nconst Me = imports.misc.extensionUtils.getCurrentExtension();\n{BODY}\nlet windows = null;\nfunction init() {{}}\nfunction enable() {{ windows = new Windows(Me.path); }}\nfunction disable() {{ if (windows) windows.end(); windows = null; }}\n"
        )
    };
    [("metadata.json", format!("{about:#}\n")), ("extension.js", code)]
}

pub fn folder() -> PathBuf {
    place("XDG_DATA_HOME", ".local/share").join("gnome-shell/extensions").join(NAME)
}
pub fn is_there() -> bool {
    folder().join("extension.js").exists()
}
/// What it wants to hear before it answers. Empty when there is none.
pub fn key() -> String {
    std::fs::read_to_string(folder().join("key")).unwrap_or_default().trim().into()
}

/// Changes one of GNOME's settings.
pub fn set(schema: &str, key: &str, value: &str) -> Result<(), String> {
    said("gsettings", &["set", schema, key, value]).map(drop).ok_or_else(|| "GNOME did not take the setting.".into())
}
/// Puts another one into a list of GNOME's settings.
pub fn add_to(schema: &str, key: &str, value: &str) -> Result<(), String> {
    let list = said("gsettings", &["get", schema, key]).ok_or("GNOME did not show its settings.")?;
    match with(&list, value) {
        Some(l) => set(schema, key, &l),
        None => Ok(()),
    }
}
fn with(list: &str, value: &str) -> Option<String> {
    let mut all: Vec<&str> = list.split('\'').skip(1).step_by(2).collect();
    if all.contains(&value) {
        return None;
    }
    all.push(value);
    Some(format!("[{}]", all.iter().map(|v| format!("'{v}'")).collect::<Vec<_>>().join(", ")))
}

/// GNOME finds it at the next login.
pub fn add() -> Result<(), String> {
    let version = said("gnome-shell", &["--version"]).unwrap_or_default();
    let major = re!(r"\d+").get(&version).and_then(|m| m.all().parse().ok()).unwrap_or(0);
    if major < 42 {
        return Err("This GNOME is too old for it.".into());
    }
    let (dir, wrong) = (folder(), |e: std::io::Error| e.to_string());
    std::fs::create_dir_all(&dir).map_err(wrong)?;
    for (name, text) in files(major) {
        std::fs::write(dir.join(name), text).map_err(wrong)?;
    }
    if key().is_empty() {
        let mut b = [0u8; 24];
        std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(wrong)?;
        let words: String = b.iter().map(|b| format!("{b:02x}")).collect();
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(dir.join("key")).map_err(wrong)?;
        std::io::Write::write_all(&mut f, words.as_bytes()).map_err(wrong)?;
    }
    add_to("org.gnome.shell", "enabled-extensions", NAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_fits_the_version() {
        let [(_, about), (_, code)] = files(48);
        assert!(about.contains("\"51\"") && about.contains("\"45\"") && code.starts_with("import Gio") && code.contains("export default class"));
        let [(_, about), (_, code)] = files(44);
        assert!(about.contains("\"42\"") && !about.contains("\"45\"") && code.starts_with("const { Gio"));
    }

    #[test]
    fn it_is_added_to_a_list_once() {
        assert_eq!(with("@as []", "a"), Some("['a']".into()));
        assert_eq!(with("['x', 'y']", "a"), Some("['x', 'y', 'a']".into()));
        assert_eq!(with("['x', 'a']", "a"), None);
    }
}
