//! Pictures of the usual kinds, for `given`, where Windows does not open them for us.
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, RgbImage, imageops::FilterType};
use std::io::Cursor;

/// From here on this program may open nothing anymore: no file, no program and no connection.
pub fn lock_away() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    landlock();
    // SAFETY: it only takes rights away from this very program. What it reads and writes is open already.
    let done = unsafe {
        let none = |what, most: libc::rlim_t| libc::setrlimit(what, &libc::rlimit { rlim_cur: most, rlim_max: most });
        [none(libc::RLIMIT_FSIZE, 0), none(libc::RLIMIT_NOFILE, 3), none(libc::RLIMIT_CORE, 0)]
    };
    if done == [0; 3] { Ok(()) } else { Err("The part that reads files could not be locked away.".into()) }
}

/// Newer kernels can also forbid all files. Where that is not there, the rest has to do.
#[cfg(target_os = "linux")]
fn landlock() {
    // Everything that the first version knows, from running a program to making a link.
    let all: u64 = (1 << 13) - 1;
    // SAFETY: plain calls with numbers, and with one number that outlives them.
    unsafe {
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
        let rules = libc::syscall(libc::SYS_landlock_create_ruleset, &raw const all, size_of::<u64>(), 0);
        if rules >= 0 {
            libc::syscall(libc::SYS_landlock_restrict_self, rules, 0);
            libc::close(rules as i32);
        }
    }
}

pub fn paint(b: &[u8], most: u32, quality: u8) -> Option<Vec<u8>> {
    let p = pixels(b, most)?;
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality).encode(p.as_raw(), p.width() as u16, p.height() as u16, jpeg_encoder::ColorType::Rgb).ok()?;
    Some(out)
}

/// Its first picture, turned the way it was taken, and on white, because JPEG knows no transparency.
fn pixels(b: &[u8], most: u32) -> Option<RgbImage> {
    let mut r = ImageReader::new(Cursor::new(b)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(30_000), Some(30_000), Some(1 << 30));
    r.limits(limits);
    let mut d = r.into_decoder().ok()?;
    let turn = d.orientation().ok();
    let mut p = DynamicImage::from_decoder(d).ok()?;
    if let Some(t) = turn {
        p.apply_orientation(t);
    }
    let p = if p.color().has_alpha() {
        let p = p.to_rgba8();
        RgbImage::from_fn(p.width(), p.height(), |x, y| {
            let [r, g, b, a] = p.get_pixel(x, y).0;
            image::Rgb([r, g, b].map(|v| ((v as u32 * a as u32 + 255 * (255 - a as u32) + 127) / 255) as u8))
        })
    } else {
        p.to_rgb8()
    };
    let (w, h) = p.dimensions();
    let long = w.max(h).max(1);
    if long <= most {
        return Some(p);
    }
    let small = |v: u32| ((v as u64 * most as u64 + long as u64 / 2) / long as u64).max(1) as u32;
    Some(image::imageops::resize(&p, small(w), small(h), FilterType::Triangle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_becomes_small_and_white() {
        let mut p = tiny_skia::Pixmap::new(300, 100).unwrap();
        p.fill_rect(tiny_skia::Rect::from_xywh(0.0, 0.0, 150.0, 100.0).unwrap(), &tiny_skia::Paint::default(), tiny_skia::Transform::identity(), None);
        let png = p.encode_png().unwrap();
        let s = pixels(&png, 96).unwrap();
        assert_eq!((s.dimensions(), s.get_pixel(2, 2).0, s.get_pixel(90, 2).0), ((96, 32), [0; 3], [255; 3]));
        assert!(paint(&png, 96, 80).unwrap().starts_with(&[0xff, 0xd8]) && paint(b"nothing", 96, 80).is_none());
    }
}
