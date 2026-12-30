//! Vẽ egui lên một `wl_surface` bằng EGL (glutin) + egui_glow: không cần winit, nên dùng được cho
//! layer surface.

use std::ffi::c_void;
use std::num::NonZeroU32;
use std::ptr::NonNull;
use std::sync::Arc;

use glutin::config::{ConfigTemplateBuilder, GlConfig};
use glutin::context::{ContextApi, ContextAttributesBuilder, NotCurrentGlContext, PossiblyCurrentContext, Version};
use glutin::display::{Display, DisplayApiPreference, GlDisplay};
use glutin::surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Proxy};

pub struct Gl {
    surface: Surface<WindowSurface>,
    ctx: PossiblyCurrentContext,
    pub painter: egui_glow::Painter,
    size: [u32; 2],
}

fn nz(v: u32) -> NonZeroU32 {
    NonZeroU32::new(v.max(1)).unwrap()
}

impl Gl {
    /// `size`: cỡ buffer theo điểm ảnh thật.
    pub fn new(conn: &Connection, wl: &WlSurface, size: [u32; 2]) -> Result<Gl, String> {
        let dpy = NonNull::new(conn.backend().display_ptr() as *mut c_void).ok_or("không có wl_display")?;
        let surf = NonNull::new(wl.id().as_ptr() as *mut c_void).ok_or("không có wl_surface")?;
        let rdh = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(dpy));
        let rwh = RawWindowHandle::Wayland(WaylandWindowHandle::new(surf));
        // SAFETY: wl_display sống tới khi `Connection` bị huỷ, sau `Gl` (thứ tự trường của State).
        let display = unsafe { Display::new(rdh, DisplayApiPreference::Egl) }.map_err(|e| format!("EGL: {e}"))?;
        let template = ConfigTemplateBuilder::new().with_alpha_size(8).with_transparency(true).build();
        // SAFETY: như trên.
        let config = unsafe { display.find_configs(template) }
            .map_err(|e| format!("EGL config: {e}"))?
            .filter(|c| c.alpha_size() == 8)
            .min_by_key(|c| c.num_samples())
            .ok_or("không có EGL config có kênh alpha")?;
        let attempts = [
            ContextAttributesBuilder::new().build(Some(rwh)),
            ContextAttributesBuilder::new().with_context_api(ContextApi::Gles(Some(Version::new(3, 0)))).build(Some(rwh)),
            ContextAttributesBuilder::new().with_context_api(ContextApi::Gles(Some(Version::new(2, 0)))).build(Some(rwh)),
        ];
        let mut last = String::new();
        let mut ctx = None;
        for a in &attempts {
            // SAFETY: rwh là wl_surface còn sống.
            match unsafe { display.create_context(&config, a) } {
                Ok(c) => {
                    ctx = Some(c);
                    break;
                }
                Err(e) => last = e.to_string(),
            }
        }
        let ctx = ctx.ok_or_else(|| format!("EGL context: {last}"))?;
        let attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(rwh, nz(size[0]), nz(size[1]));
        // SAFETY: như trên.
        let surface = unsafe { display.create_window_surface(&config, &attrs) }.map_err(|e| format!("EGL surface: {e}"))?;
        let ctx = ctx.make_current(&surface).map_err(|e| format!("EGL make_current: {e}"))?;
        // tự vẽ theo frame callback; eglSwapBuffers không được chờ (dock bị che thì không có frame)
        let _ = surface.set_swap_interval(&ctx, SwapInterval::DontWait);
        // SAFETY: context đang current trên luồng này.
        let gl = unsafe { glow::Context::from_loader_function_cstr(|s| display.get_proc_address(s)) };
        let painter = egui_glow::Painter::new(Arc::new(gl), "", None, false).map_err(|e| format!("egui_glow: {e}"))?;
        Ok(Gl { surface, ctx, painter, size })
    }

    pub fn resize(&mut self, size: [u32; 2]) {
        if size != self.size {
            self.size = size;
            self.surface.resize(&self.ctx, nz(size[0]), nz(size[1]));
        }
    }

    /// `damage_h`: chỉ dải này (điểm ảnh thật, tính từ đáy) có thể đổi so với khung trước; `None` =
    /// cả surface. Chỉ là gợi ý cho compositor (vẫn vẽ cả buffer), để surface cao hết màn hình mà
    /// phần lớn trong suốt không làm compositor vẽ lại cả màn hình.
    pub fn paint(&mut self, ppp: f32, prims: &[egui::ClippedPrimitive], textures: &mut egui::TexturesDelta, damage_h: Option<u32>) {
        egui_glow::painter::clear(self.painter.gl(), self.size, [0.0; 4]);
        self.painter.paint_and_update_textures(self.size, ppp, prims, textures);
        let res = match (&self.surface, &self.ctx, damage_h) {
            (Surface::Egl(s), PossiblyCurrentContext::Egl(c), Some(h)) => {
                // EGL: gốc toạ độ ở góc dưới bên trái
                let r = glutin::surface::Rect { x: 0, y: 0, width: self.size[0] as i32, height: h.min(self.size[1]) as i32 };
                s.swap_buffers_with_damage(c, &[r])
            }
            _ => self.surface.swap_buffers(&self.ctx),
        };
        if let Err(e) = res {
            eprintln!("wdock: swap_buffers: {e}");
        }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        self.painter.destroy();
    }
}
