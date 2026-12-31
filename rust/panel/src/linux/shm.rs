//! What a window shows where only Wayland is there: a picture in memory that the desktop can read as well.
use std::{
    fs::File,
    os::{
        fd::{AsFd, FromRawFd},
        unix::fs::FileExt,
    },
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tiny_skia::Pixmap;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::{Backend, ObjectId},
    delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_buffer, wl_compositor, wl_region, wl_registry, wl_shm, wl_shm_pool, wl_surface},
};
use winit::{
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle},
    window::Window,
};

struct Nobody;

struct Page {
    file: File,
    pool: wl_shm_pool::WlShmPool,
    buffer: wl_buffer::WlBuffer,
    size: (i32, i32),
    /// The desktop no longer reads it.
    free: Arc<AtomicBool>,
}

impl Page {
    fn new(shm: &wl_shm::WlShm, size: (i32, i32), qh: &QueueHandle<Nobody>) -> Result<Page, String> {
        // SAFETY: the name ends with a zero, and the file that comes back belongs to nobody else.
        let file = unsafe {
            let fd = libc::memfd_create(c"glyphs".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            File::from_raw_fd(fd)
        };
        let bytes = size.0 * size.1 * 4;
        file.set_len(bytes as u64).map_err(|e| e.to_string())?;
        let pool = shm.create_pool(file.as_fd(), bytes, qh, ());
        let free = Arc::new(AtomicBool::new(true));
        let buffer = pool.create_buffer(0, size.0, size.1, size.0 * 4, wl_shm::Format::Argb8888, qh, free.clone());
        Ok(Page { file, pool, buffer, size, free })
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.buffer.destroy();
        self.pool.destroy();
    }
}

/// It has to go before the window does.
pub struct Sheet {
    line: Connection,
    queue: EventQueue<Nobody>,
    surface: wl_surface::WlSurface,
    compositor: wl_compositor::WlCompositor,
    shm: wl_shm::WlShm,
    pages: Vec<Page>,
}

impl Sheet {
    pub fn new(win: &Window) -> Result<Sheet, String> {
        let wrong = |e: &dyn std::fmt::Display| e.to_string();
        let (display, handle) = (win.display_handle().map_err(|e| wrong(&e))?, win.window_handle().map_err(|e| wrong(&e))?);
        let (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) = (display.as_raw(), handle.as_raw()) else { return Err("There is no desktop to draw on.".into()) };
        // SAFETY: both belong to a window that is there for longer than this.
        let (line, id) = unsafe { (Connection::from_backend(Backend::from_foreign_display(d.display.as_ptr().cast())), ObjectId::from_ptr(wl_surface::WlSurface::interface(), w.surface.as_ptr().cast()).map_err(|e| wrong(&e))?) };
        let surface = wl_surface::WlSurface::from_id(&line, id).map_err(|e| wrong(&e))?;
        let (globals, queue) = registry_queue_init::<Nobody>(&line).map_err(|e| wrong(&e))?;
        let qh = queue.handle();
        let shm = globals.bind(&qh, 1..=1, ()).map_err(|e| wrong(&e))?;
        let compositor = globals.bind(&qh, 1..=4, ()).map_err(|e| wrong(&e))?;
        Ok(Sheet { line, queue, surface, compositor, shm, pages: Vec::new() })
    }

    pub fn lay(&mut self, p: &Pixmap, solid: f32) -> Result<(), String> {
        self.put(&super::x::turned(p, solid, None), (p.width() as i32, p.height() as i32))
    }

    fn put(&mut self, data: &[u8], size: (i32, i32)) -> Result<(), String> {
        let _ = self.queue.dispatch_pending(&mut Nobody);
        self.pages.retain(|p| p.size == size || !p.free.load(Ordering::SeqCst));
        let at = match self.pages.iter().position(|p| p.size == size && p.free.load(Ordering::SeqCst)) {
            Some(i) => i,
            // The desktop is far behind. The next picture will do.
            None if self.pages.len() > 4 => return Ok(()),
            None => {
                self.pages.push(Page::new(&self.shm, size, &self.queue.handle())?);
                self.pages.len() - 1
            }
        };
        let page = &self.pages[at];
        page.file.write_all_at(data, 0).map_err(|e| e.to_string())?;
        page.free.store(false, Ordering::SeqCst);
        self.surface.attach(Some(&page.buffer), 0, 0);
        self.surface.damage(0, 0, i32::MAX, i32::MAX);
        self.surface.commit();
        self.line.flush().map_err(|e| e.to_string())
    }

    /// Where it takes clicks, in the measure of the desktop. It counts from the next picture on.
    pub fn takes(&self, boxes: &[[i32; 4]]) {
        let region = self.compositor.create_region(&self.queue.handle(), ());
        for b in boxes {
            region.add(b[0], b[1], b[2], b[3]);
        }
        self.surface.set_input_region(Some(&region));
        self.surface.commit();
        region.destroy();
        let _ = self.line.flush();
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Nobody {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_buffer::WlBuffer, Arc<AtomicBool>> for Nobody {
    fn event(_: &mut Self, _: &wl_buffer::WlBuffer, e: wl_buffer::Event, free: &Arc<AtomicBool>, _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = e {
            free.store(true, Ordering::SeqCst);
        }
    }
}
delegate_noop!(Nobody: ignore wl_shm::WlShm);
delegate_noop!(Nobody: ignore wl_surface::WlSurface);
delegate_noop!(Nobody: wl_compositor::WlCompositor);
delegate_noop!(Nobody: wl_region::WlRegion);
delegate_noop!(Nobody: wl_shm_pool::WlShmPool);
