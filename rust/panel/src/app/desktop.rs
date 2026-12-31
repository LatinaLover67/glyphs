//! The screens. Everything is thought of in points, which are as large as they look, whatever the scaling is. Only what
//! the system is told and tells is in pixels.
use crate::mind::{calls::Point, ui::Rect};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Display {
    pub id: String,
    pub primary: bool,
    pub pixels: Rect,
    pub scale: f64,
}

impl Display {
    /// It begins where it begins in pixels, so that two of them never lie on top of each other.
    pub fn bounds(&self) -> Rect {
        let p = self.pixels;
        Rect { x: p.x, y: p.y, width: p.width / self.scale, height: p.height / self.scale }
    }
    pub fn label(&self, n: usize) -> String {
        format!("Screen {n}, {} × {}", self.pixels.width, self.pixels.height)
    }
    fn to(&self, p: Point) -> Point {
        Point { x: self.pixels.x + (p.x - self.pixels.x) * self.scale, y: self.pixels.y + (p.y - self.pixels.y) * self.scale }
    }
    fn from(&self, p: Point) -> Point {
        Point { x: self.pixels.x + (p.x - self.pixels.x) / self.scale, y: self.pixels.y + (p.y - self.pixels.y) / self.scale }
    }
}

/// The main one first, then from left to right.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Desktop(pub Vec<Display>);

fn away(p: Point, r: Rect) -> f64 {
    let out = |v: f64, from: f64, size: f64| (from - v).max(v - (from + size)).max(0.0);
    out(p.x, r.x, r.width).hypot(out(p.y, r.y, r.height))
}

pub fn middle(r: Rect) -> Point {
    Point { x: r.x + r.width / 2.0, y: r.y + r.height / 2.0 }
}

fn both(r: Rect, f: impl Fn(Point) -> Point) -> Rect {
    let (a, b) = (f(Point { x: r.x, y: r.y }), f(Point { x: r.x + r.width, y: r.y + r.height }));
    Rect { x: a.x, y: a.y, width: b.x - a.x, height: b.y - a.y }
}

fn whole(p: Point) -> Point {
    Point { x: p.x.round(), y: p.y.round() }
}

impl Desktop {
    fn nearest(&self, p: Point, of: impl Fn(&Display) -> Rect) -> Option<&Display> {
        // At the edge between two, the one that begins there.
        let inside = |d: &&Display| {
            let r = of(d);
            p.x >= r.x && p.y >= r.y && p.x < r.x + r.width && p.y < r.y + r.height
        };
        self.0.iter().find(inside).or_else(|| self.0.iter().min_by(|a, b| away(p, of(a)).total_cmp(&away(p, of(b)))))
    }
    /// The one a point is on.
    pub fn at(&self, p: Point) -> Option<&Display> {
        self.nearest(p, Display::bounds)
    }
    pub fn pixels(&self, p: Point) -> Point {
        self.at(p).map_or(p, |d| whole(d.to(p)))
    }
    pub fn points(&self, p: Point) -> Point {
        self.nearest(p, |d| d.pixels).map_or(p, |d| d.from(p))
    }
    pub fn rect_to_pixels(&self, r: Rect) -> Rect {
        self.at(middle(r)).map_or(r, |d| both(r, |p| whole(d.to(p))))
    }
    pub fn rect_to_points(&self, r: Rect) -> Rect {
        self.nearest(middle(r), |d| d.pixels).map_or(r, |d| both(r, |p| d.from(p)))
    }
}

#[cfg(windows)]
pub use windows_::{at, cursor, now};

#[cfg(windows)]
mod windows_ {
    use super::{Desktop, Display, Point, Rect};
    use windows::{
        Win32::{
            Foundation::{LPARAM, POINT, RECT, TRUE},
            Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW},
            UI::{
                HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
                WindowsAndMessaging::{GetCursorPos, GetWindowThreadProcessId, MONITORINFOF_PRIMARY, WindowFromPoint},
            },
        },
        core::BOOL,
    };

    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, to: LPARAM) -> BOOL {
        // SAFETY: `now` waits for this and hands over its own list.
        let all = unsafe { &mut *(to.0 as *mut Vec<Display>) };
        let mut i = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
        // SAFETY: the size says which of the two kinds it is.
        if unsafe { GetMonitorInfoW(m, (&raw mut i).cast()) }.as_bool() {
            let (mut dpi, mut same) = (96, 96);
            let _ = unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut same) };
            let r = i.monitorInfo.rcMonitor;
            let end = i.szDevice.iter().position(|c| *c == 0).unwrap_or(i.szDevice.len());
            all.push(Display {
                id: String::from_utf16_lossy(&i.szDevice[..end]),
                primary: i.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                pixels: Rect { x: r.left as f64, y: r.top as f64, width: (r.right - r.left) as f64, height: (r.bottom - r.top) as f64 },
                scale: dpi as f64 / 96.0,
            });
        }
        TRUE
    }

    /// The screens as they are at this moment.
    pub fn now() -> Desktop {
        let mut all: Vec<Display> = Vec::new();
        // SAFETY: it has gone through all of them when it comes back.
        let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut all as isize)) };
        all.sort_by(|a, b| b.primary.cmp(&a.primary).then(a.pixels.x.total_cmp(&b.pixels.x)));
        Desktop(all)
    }

    pub fn cursor() -> Point {
        let mut p = POINT::default();
        // SAFETY: it only writes the point.
        let _ = unsafe { GetCursorPos(&mut p) };
        now().points(Point { x: p.x as f64, y: p.y as f64 })
    }

    /// Which program has the window at that pixel.
    pub fn at(p: Point) -> u32 {
        let mut pid = 0;
        // SAFETY: plain questions, and it only writes the number.
        unsafe { GetWindowThreadProcessId(WindowFromPoint(POINT { x: p.x.round() as i32, y: p.y.round() as i32 }), Some(&mut pid)) };
        pid
    }
}

#[cfg(target_os = "linux")]
pub use linux_::{at, cursor, now};

#[cfg(target_os = "linux")]
mod linux_ {
    use super::{Desktop, Display, Point, Rect};
    use crate::linux::x::X;
    use std::sync::{LazyLock, Mutex};
    use x11rb::protocol::xproto::Window;

    static LINE: LazyLock<Mutex<Option<X>>> = LazyLock::new(|| Mutex::new(X::open()));

    /// The screens as they are at this moment.
    pub fn now() -> Desktop {
        let line = LINE.lock().unwrap();
        // Without an X server, whoever moves the mouse knows them.
        let Some(x) = &*line else { return Desktop(crate::linux::access::screens()) };
        let scale = x.scale();
        Desktop(x.screens().into_iter().map(|s| Display {
            id: s.name,
            primary: s.primary,
            pixels: Rect { x: s.at[0].into(), y: s.at[1].into(), width: s.at[2].into(), height: s.at[3].into() },
            scale,
        }).collect())
    }

    pub fn cursor() -> Point {
        let p = LINE.lock().unwrap().as_ref().and_then(X::pointer).unwrap_or_default();
        now().points(Point { x: p.0.into(), y: p.1.into() })
    }

    /// Which program has the window at that pixel.
    pub fn at(p: Point) -> u32 {
        let line = LINE.lock().unwrap();
        let Some(x) = &*line else { return 0 };
        let over = |w: &Window| x.viewable(*w) && x.place(*w).is_some_and(|r| p.x >= r.x.into() && p.y >= r.y.into() && p.x < (r.x + r.w).into() && p.y < (r.y + r.h).into());
        x.clients().iter().rev().find(|w| over(w)).and_then(|w| x.numbers(*w, "_NET_WM_PID").first().copied()).unwrap_or(0)
    }
}

/// On a Mac everything counts in points, however sharp a screen is.
#[cfg(target_os = "macos")]
pub use mac_::{at, cursor, now};

#[cfg(target_os = "macos")]
mod mac_ {
    use super::{Desktop, Display, Point};
    use crate::mac::cf;

    /// The screens as they are at this moment.
    pub fn now() -> Desktop {
        Desktop(cf::displays().into_iter().enumerate().map(|(i, d)| Display { id: d.id.to_string(), primary: i == 0, pixels: d.at.into(), scale: 1.0 }).collect())
    }
    pub fn cursor() -> Point {
        cf::mouse().into()
    }
    /// Which program has the window at that place.
    pub fn at(p: Point) -> u32 {
        let on = |w: &cf::Seen| w.alpha > 0.0 && p.x >= w.at.x && p.y >= w.at.y && p.x < w.at.x + w.at.width && p.y < w.at.y + w.at.height;
        cf::windows().into_iter().find(on).map_or(0, |w| w.pid as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_and_pixels() {
        let r = |x, y, width, height| Rect { x, y, width, height };
        let d = Desktop(vec![Display { id: "a".into(), primary: true, pixels: r(0.0, 0.0, 3840.0, 2160.0), scale: 2.0 }, Display { id: "b".into(), primary: false, pixels: r(-1920.0, 0.0, 1920.0, 1080.0), scale: 1.0 }]);
        assert_eq!(d.0[0].bounds(), r(0.0, 0.0, 1920.0, 1080.0));
        assert_eq!(d.pixels(Point { x: 100.0, y: 50.0 }), Point { x: 200.0, y: 100.0 });
        assert_eq!(d.pixels(Point { x: -100.0, y: 50.0 }), Point { x: -100.0, y: 50.0 });
        // Every place is found again.
        for p in [(3000.0, 2000.0), (-1900.0, 3.0), (1.0, 1.0)].map(|(x, y)| Point { x, y }) {
            assert_eq!(d.pixels(d.points(p)), p);
        }
        assert_eq!(d.rect_to_points(r(200.0, 100.0, 60.0, 40.0)), r(100.0, 50.0, 30.0, 20.0));
        assert_eq!(d.rect_to_pixels(r(100.0, 50.0, 30.0, 20.0)), r(200.0, 100.0, 60.0, 40.0));
        assert_eq!(d.at(Point { x: 9000.0, y: 0.0 }).unwrap().id, "a");
    }
}
