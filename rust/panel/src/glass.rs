//! Real glass: Windows blurs what is behind the window.
use crate::paint::Rect;
use windows::{
    System::DispatcherQueueController,
    UI::Composition::{Compositor, Desktop::DesktopWindowTarget, RectangleClip, SpriteVisual},
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute},
        System::WinRT::{Composition::ICompositorDesktopInterop, CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions},
    },
    core::{Interface, Result},
};
use windows_numerics::{Vector2, Vector3};

/// The blur belongs to the system's compositor. No process, this one included, can read it.
pub struct Glass {
    _queue: DispatcherQueueController,
    _target: DesktopWindowTarget,
    visual: SpriteVisual,
    clip: RectangleClip,
}

impl Glass {
    pub fn new(win: HWND) -> Result<Self> {
        unsafe {
            let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?;
            let compositor = Compositor::new()?;
            let on = 1i32;
            DwmSetWindowAttribute(win, DWMWA_USE_HOSTBACKDROPBRUSH, (&raw const on).cast(), 4)?;
            let _target = compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(win, false)?;
            let visual = compositor.CreateSpriteVisual()?;
            visual.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
            let clip = compositor.CreateRectangleClip()?;
            visual.SetClip(&clip)?;
            visual.SetOpacity(0.0)?;
            _target.SetRoot(&visual)?;
            Ok(Self { _queue, _target, visual, clip })
        }
    }

    /// Its places are counted in units, and `k` pixels are one of them.
    pub fn shape(&self, r: Rect, round: f32, k: f32, opacity: f32) -> Result<()> {
        let radius = Vector2 { x: round * k, y: round * k };
        let (w, h) = (r.w * k, r.h * k);
        self.visual.SetOffset(Vector3 { x: r.x * k, y: r.y * k, z: 0.0 })?;
        self.visual.SetSize(Vector2 { x: w, y: h })?;
        self.clip.SetRight(w)?;
        self.clip.SetBottom(h)?;
        self.clip.SetTopLeftRadius(radius)?;
        self.clip.SetTopRightRadius(radius)?;
        self.clip.SetBottomLeftRadius(radius)?;
        self.clip.SetBottomRightRadius(radius)?;
        self.visual.SetOpacity(opacity.clamp(0.0, 1.0))
    }
}
