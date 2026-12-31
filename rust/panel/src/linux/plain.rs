//! Glyphs for whoever has the screen read to them. What the panel draws says nothing to a screen reader, so this window is
//! made of the usual fields and buttons of GTK, which every one of them knows. The library is the one of the system.
use super::{see, x::X};
use crate::{
    app::{
        pane::Other,
        said::{BUTTONS, Said},
        whole::App,
    },
    mind::ui::Rect,
};
use libloading::Library;
use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char, c_int, c_uint, c_void},
    ptr::null_mut,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

type P = *mut c_void;

macro_rules! gtk {
    ($($lib:ident { $($name:ident($($a:ty),*) $(-> $r:ty)?;)* })*) => {
        struct Gtk { $($($name: unsafe extern "C" fn($($a),*) $(-> $r)?,)*)* _all: Vec<Library> }
        impl Gtk {
            fn open() -> Result<Gtk, String> {
                let open = |name: &str| unsafe { Library::new(name) }.map_err(|e| e.to_string());
                $(let $lib = open(concat!("lib", stringify!($lib), ".so.0").replace("gtk_3", "gtk-3").replace("gdk_3", "gdk-3").replace("gobject", "gobject-2.0").replace("glib", "glib-2.0").as_str())?;)*
                // SAFETY: these are what the headers of those libraries say.
                unsafe { Ok(Gtk { $($($name: *$lib.get(concat!(stringify!($name), "\0").as_bytes()).map_err(|e| e.to_string())?,)*)* _all: vec![$($lib),*] }) }
            }
        }
    };
}
gtk! {
    gtk_3 {
        gtk_init_check(P, P) -> c_int;
        gtk_main();
        gtk_window_new(c_int) -> P;
        gtk_window_set_title(P, *const c_char);
        gtk_window_set_default_size(P, c_int, c_int);
        gtk_window_present(P);
        gtk_window_is_active(P) -> c_int;
        gtk_grid_new() -> P;
        gtk_grid_attach(P, P, c_int, c_int, c_int, c_int);
        gtk_container_add(P, P);
        gtk_container_set_border_width(P, c_uint);
        gtk_label_new_with_mnemonic(*const c_char) -> P;
        gtk_label_set_text(P, *const c_char);
        gtk_label_set_line_wrap(P, c_int);
        gtk_label_set_mnemonic_widget(P, P);
        gtk_scrolled_window_new(P, P) -> P;
        gtk_text_view_new() -> P;
        gtk_text_view_set_editable(P, c_int);
        gtk_text_view_set_wrap_mode(P, c_int);
        gtk_text_view_get_buffer(P) -> P;
        gtk_text_buffer_set_text(P, *const c_char, c_int);
        gtk_text_buffer_get_end_iter(P, P);
        gtk_text_buffer_insert(P, P, *const c_char, c_int);
        gtk_entry_new() -> P;
        gtk_entry_get_text(P) -> *const c_char;
        gtk_entry_set_text(P, *const c_char);
        gtk_button_new_with_mnemonic(*const c_char) -> P;
        gtk_widget_set_sensitive(P, c_int);
        gtk_widget_set_hexpand(P, c_int);
        gtk_widget_set_vexpand(P, c_int);
        gtk_widget_show_all(P);
        gtk_widget_show(P);
        gtk_widget_hide(P);
        gtk_widget_get_visible(P) -> c_int;
        gtk_widget_get_window(P) -> P;
        gtk_widget_grab_focus(P);
        gtk_widget_get_accessible(P) -> P;
    }
    gdk_3 {
        gdk_set_allowed_backends(*const c_char);
        gdk_x11_window_get_xid(P) -> std::ffi::c_ulong;
    }
    gobject {
        g_signal_connect_data(P, *const c_char, *const c_void, P, P, c_int) -> std::ffi::c_ulong;
        g_signal_lookup(*const c_char, usize) -> c_uint;
        g_type_from_name(*const c_char) -> usize;
    }
    glib {
        g_timeout_add(c_uint, extern "C" fn(P) -> c_int, P) -> c_uint;
    }
}
type Emit = unsafe extern "C" fn(P, *const c_char, ...);

struct Here {
    g: Gtk,
    s: Said,
    x: Option<X>,
    win: P,
    status: P,
    said: P,
    text: P,
    buttons: Vec<P>,
    told: String,
    emit: Option<Emit>,
    marked: u32,
}

thread_local! {
    static HERE: RefCell<Option<Here>> = const { RefCell::new(None) };
}
static ON: AtomicBool = AtomicBool::new(false);
/// How it is to be shown, and who waits for that.
static WISHES: Mutex<Vec<(Other, mpsc::Sender<()>)>> = Mutex::new(Vec::new());

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}
fn with(f: impl FnOnce(&mut Here)) {
    HERE.with(|h| {
        if let Ok(mut h) = h.try_borrow_mut()
            && let Some(h) = &mut *h
        {
            f(h);
        }
    });
}

impl Here {
    // SAFETY, for all of these: our own fields, on the thread that has made them.
    fn press(&mut self, n: usize) {
        let text = unsafe { CStr::from_ptr((self.g.gtk_entry_get_text)(self.text)) }.to_string_lossy().into_owned();
        if self.s.press(n, &text) {
            unsafe { (self.g.gtk_entry_set_text)(self.text, c"".as_ptr()) };
        }
    }

    fn show(&mut self, how: &Other) {
        unsafe {
            match how {
                Other::Hide => (self.g.gtk_widget_hide)(self.win),
                Other::Show(false) => (self.g.gtk_widget_show)(self.win),
                Other::Show(true) => {
                    (self.g.gtk_window_present)(self.win);
                    (self.g.gtk_widget_grab_focus)(self.text);
                }
            }
        }
    }

    /// Several times a second.
    fn follow(&mut self) {
        let change = self.s.changes();
        unsafe {
            if let Some(said) = change.said {
                let buffer = (self.g.gtk_text_view_get_buffer)(self.said);
                // What is only longer now keeps its place for whoever reads in it.
                if let Some(more) = said.strip_prefix(&self.told).filter(|_| !self.told.is_empty()) {
                    let mut end = [0u64; 16];
                    (self.g.gtk_text_buffer_get_end_iter)(buffer, end.as_mut_ptr().cast());
                    (self.g.gtk_text_buffer_insert)(buffer, end.as_mut_ptr().cast(), c(more).as_ptr(), -1);
                } else {
                    (self.g.gtk_text_buffer_set_text)(buffer, c(&said).as_ptr(), -1);
                }
                self.told = said;
            }
            if let Some(now) = change.status {
                let now = c(&now);
                (self.g.gtk_label_set_text)(self.status, now.as_ptr());
                if let Some(emit) = self.emit {
                    emit((self.g.gtk_widget_get_accessible)(self.win), c"announcement".as_ptr(), now.as_ptr());
                }
            }
            for (i, on) in change.may {
                (self.g.gtk_widget_set_sensitive)(self.buttons[i], on as c_int);
            }
        }
        self.place();
    }

    fn place(&mut self) {
        let (there, front) = unsafe { ((self.g.gtk_widget_get_visible)(self.win) != 0, (self.g.gtk_window_is_active)(self.win) != 0) };
        let mut boxes = Vec::new();
        if let (Some(x), true) = (&self.x, there) {
            let id = unsafe { (self.g.gdk_x11_window_get_xid)((self.g.gtk_widget_get_window)(self.win)) } as u32;
            if let Some(p) = x.place(id) {
                boxes.push(Rect { x: p.x as f64, y: p.y as f64, width: p.w as f64, height: p.h as f64 });
                if self.marked != id && !self.s.app.settings.get().privacy.visible_in_recordings {
                    see::hide(x, id, Some(&[[0, 0, 1 << 14, 1 << 14]]));
                    x.flush();
                    self.marked = id;
                }
            }
        }
        self.s.app.pane.place(boxes, there && front);
    }
}

extern "C" fn pressed(_: P, n: P) {
    with(|h| h.press(n as usize));
}
/// Yes: it has been dealt with, and the window stays.
extern "C" fn closed(_: P, _: P, _: P) -> c_int {
    with(|h| h.s.ask("panel:hide", Vec::new()));
    1
}
extern "C" fn soon(_: P) -> c_int {
    let wishes = std::mem::take(&mut *WISHES.lock().unwrap());
    with(|h| {
        for (how, done) in wishes {
            h.show(&how);
            let _ = done.send(());
        }
    });
    1
}
extern "C" fn often(_: P) -> c_int {
    with(Here::follow);
    1
}

fn work(app: Arc<App>) -> Result<(), String> {
    let g = Gtk::open()?;
    let x = if std::env::var_os("DISPLAY").is_some() { X::open() } else { None };
    let pane = app.pane.clone();
    // SAFETY: plain calls, all on this thread, and all texts outlive them.
    unsafe {
        if x.is_some() {
            // Only there it is known where a window is.
            (g.gdk_set_allowed_backends)(c"x11".as_ptr());
        }
        if (g.gtk_init_check)(null_mut(), null_mut()) == 0 {
            return Err("GTK found no screen.".into());
        }
        let win = (g.gtk_window_new)(0);
        (g.gtk_window_set_title)(win, c"Glyphs".as_ptr());
        (g.gtk_window_set_default_size)(win, 760, 560);
        (g.gtk_container_set_border_width)(win, 8);
        let grid = (g.gtk_grid_new)();
        (g.gtk_container_add)(win, grid);
        let status = (g.gtk_label_new_with_mnemonic)(c"".as_ptr());
        (g.gtk_label_set_line_wrap)(status, 1);
        (g.gtk_grid_attach)(grid, status, 0, 0, 5, 1);
        // The name of a field for whoever listens.
        let name = |text: &CStr, of: P, row: c_int| {
            let l = (g.gtk_label_new_with_mnemonic)(text.as_ptr());
            (g.gtk_label_set_mnemonic_widget)(l, of);
            (g.gtk_grid_attach)(grid, l, 0, row, 5, 1);
        };
        let said = (g.gtk_text_view_new)();
        (g.gtk_text_view_set_editable)(said, 0);
        (g.gtk_text_view_set_wrap_mode)(said, 2);
        name(c"C_onversation", said, 1);
        let scroll = (g.gtk_scrolled_window_new)(null_mut(), null_mut());
        (g.gtk_container_add)(scroll, said);
        (g.gtk_widget_set_vexpand)(scroll, 1);
        (g.gtk_grid_attach)(grid, scroll, 0, 2, 5, 1);
        let text = (g.gtk_entry_new)();
        name(c"Tell _Glyphs what to do", text, 3);
        (g.gtk_grid_attach)(grid, text, 0, 4, 5, 1);
        let on = |of: P, what: &CStr, n: usize| (g.g_signal_connect_data)(of, what.as_ptr(), pressed as *const c_void, n as P, null_mut(), 0);
        on(text, c"activate", 0);
        let mut buttons = Vec::new();
        for (i, (label, _)) in BUTTONS.iter().enumerate() {
            let b = (g.gtk_button_new_with_mnemonic)(c(&label.replace('&', "_")).as_ptr());
            (g.gtk_widget_set_hexpand)(b, 1);
            (g.gtk_grid_attach)(grid, b, i as c_int % 5, 5 + i as c_int / 5, 1, 1);
            on(b, c"clicked", i);
            buttons.push(b);
        }
        (g.g_signal_connect_data)(win, c"delete-event".as_ptr(), closed as *const c_void, null_mut(), null_mut(), 0);
        (g.gtk_widget_show_all)(grid);
        // Newer versions have a word for what is to be read aloud right away.
        let kind = (g.g_type_from_name)(c"AtkObject".as_ptr());
        let emit = g._all.iter().find_map(|l| l.get::<Emit>(b"g_signal_emit_by_name\0").ok().map(|f| *f)).filter(|_| kind != 0 && (g.g_signal_lookup)(c"announcement".as_ptr(), kind) != 0);
        (g.g_timeout_add)(30, soon, null_mut());
        (g.g_timeout_add)(150, often, null_mut());
        let main = g.gtk_main;
        HERE.set(Some(Here { g, s: Said::new(app), x, win, status, said, text, buttons, told: String::new(), emit, marked: 0 }));
        pane.give_way(Box::new(|how| {
            let (done, wait) = mpsc::channel();
            WISHES.lock().unwrap().push((how, done));
            // It has happened when this comes back.
            let _ = wait.recv_timeout(Duration::from_millis(600));
        }));
        main();
    }
    Ok(())
}

/// Takes the place of the panel, from now on.
pub fn open(app: &Arc<App>) {
    if ON.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = work(app) {
            eprintln!("plain: {e}");
        }
    });
}
