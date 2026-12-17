use crate::platform::{self, WindowError};
use desk_geometry::{Point, Rect};
use std::{
    ffi::c_void,
    mem::size_of,
    ptr::{NonNull, null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};
use windows_sys::w;

pub const MAGENTA: u32 = 0x00fc_66ee;
pub const WHITE: u32 = 0x00ff_ffff;
pub const INK: u32 = 0x0033_202b;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Background {
    pub grid_step: Option<usize>,
    pub rulers: bool,
}

#[derive(Default)]
struct BackgroundCache {
    key: Background,
    grid_row: Vec<u32>,
    ruler_top: Vec<u32>,
    ruler_left: Vec<u32>,
    ruler_width: usize,
    ruler_height: usize,
}

pub fn register(proc: WNDPROC) -> Result<(), WindowError> {
    // SAFETY: Class name is static, the window procedure uses the Win32 ABI, and the rest is zero-initialized.
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: proc,
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: w!("Deskframe.Native"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(platform::error("RegisterClassW"));
        }
    }
    Ok(())
}

pub fn create_controller() -> Result<HWND, WindowError> {
    // SAFETY: A hidden top-level window receives system broadcasts and tray messages.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("Deskframe.Native"),
            w!("Deskframe"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    };
    if hwnd.is_null() {
        Err(platform::error("CreateWindowExW (controller)"))
    } else {
        Ok(hwnd)
    }
}

pub struct Surface {
    pub hwnd: HWND,
    pub work: Rect,
    pub scale: f32,
    dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    pixels: NonNull<u32>,
    font: HFONT,
    old_font: HGDIOBJ,
    background: BackgroundCache,
    initialized: bool,
    partial_updates: bool,
}
impl Surface {
    pub fn new(work: Rect) -> Result<Self, WindowError> {
        if !work.valid() || i64::from(work.width()) * i64::from(work.height()) > 40_000_000 {
            return Err(WindowError::InvalidFrame);
        }
        // SAFETY: All resources belong to this message-loop thread. Clean up in reverse order on failure.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                w!("Deskframe.Native"),
                w!("Deskframe Editing Surface"),
                WS_POPUP,
                work.left,
                work.top,
                work.width(),
                work.height(),
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if hwnd.is_null() {
                return Err(platform::error("CreateWindowExW (overlay)"));
            }
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                let error = platform::error("CreateCompatibleDC");
                DestroyWindow(hwnd);
                return Err(error);
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: work.width(),
                    biHeight: -work.height(),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let Some(pixels) = NonNull::new(bits.cast()) else {
                let error = platform::error("CreateDIBSection");
                DeleteDC(dc);
                DestroyWindow(hwnd);
                return Err(error);
            };
            let old_bitmap = SelectObject(dc, bitmap);
            let scale = (GetDpiForWindow(hwnd).max(96) as f32) / 96.0;
            let font = CreateFontW(
                -(14.0 * scale).round() as i32,
                0,
                0,
                0,
                500,
                0,
                0,
                0,
                DEFAULT_CHARSET.into(),
                OUT_DEFAULT_PRECIS.into(),
                CLIP_DEFAULT_PRECIS.into(),
                ANTIALIASED_QUALITY.into(),
                DEFAULT_PITCH.into(),
                w!("Segoe UI"),
            );
            let old_font = if font.is_null() {
                null_mut()
            } else {
                SelectObject(dc, font)
            };
            SetBkMode(dc, TRANSPARENT as i32);
            Ok(Self {
                hwnd,
                work,
                scale,
                dc,
                bitmap,
                old_bitmap,
                pixels,
                font,
                old_font,
                background: BackgroundCache::default(),
                initialized: false,
                partial_updates: true,
            })
        }
    }
    pub fn px(&self, logical: i32) -> i32 {
        (logical as f32 * self.scale).round() as i32
    }
    pub fn present(&mut self, draw: impl Fn(&Canvas<'_>)) -> Result<(), WindowError> {
        self.present_scene(Background::default(), None, draw)
    }
    pub fn present_scene(
        &mut self,
        background: Background,
        damage: Option<Rect>,
        draw: impl Fn(&Canvas<'_>),
    ) -> Result<(), WindowError> {
        let changed = self.background.key != background;
        if changed {
            self.cache_background(background);
        }
        if self.initialized
            && self.partial_updates
            && !changed
            && let Some(damage) = damage
        {
            let clipped = RECT {
                left: damage.left.max(self.work.left) - self.work.left,
                top: damage.top.max(self.work.top) - self.work.top,
                right: damage.right.min(self.work.right) - self.work.left,
                bottom: damage.bottom.min(self.work.bottom) - self.work.top,
            };
            if clipped.right <= clipped.left || clipped.bottom <= clipped.top {
                return Ok(());
            }
            if self.paint(clipped, true, &draw).is_ok() {
                return Ok(());
            }
            self.partial_updates = false;
            tracing::debug!("Using full layered updates for this surface");
        }
        let whole = RECT {
            left: 0,
            top: 0,
            right: self.work.width(),
            bottom: self.work.height(),
        };
        self.paint(whole, false, &draw)?;
        self.initialized = true;
        Ok(())
    }
    fn cache_background(&mut self, key: Background) {
        let width = self.work.width() as usize;
        let height = self.work.height() as usize;
        let mut cache = BackgroundCache {
            key,
            ..Default::default()
        };
        if let Some(step) = key.grid_step {
            cache.grid_row.resize(width, 0);
            let dot = self.px(1).max(1) as usize;
            for x in (0..width).step_by(step) {
                cache.grid_row[x..(x + dot).min(width)].fill(0x0061_425c);
            }
        }
        if key.rulers {
            let ruler = self.px(22) as usize;
            // The vertical tick labels can extend past the ruler background.
            cache.ruler_width = (self.px(64) as usize).min(width);
            cache.ruler_height = ruler.min(height);
            // SAFETY: The DIB is owned by this surface and flushed before direct access.
            unsafe {
                GdiFlush();
                std::slice::from_raw_parts_mut(self.pixels.as_ptr(), width * height).fill(0);
            }
            Canvas(self).draw_rulers();
            // SAFETY: Reads happen after drawing, and all slices stay inside the DIB.
            let pixels = unsafe {
                GdiFlush();
                std::slice::from_raw_parts(self.pixels.as_ptr(), width * height)
            };
            cache
                .ruler_top
                .extend_from_slice(&pixels[..width * cache.ruler_height]);
            for row in pixels.chunks_exact(width).skip(cache.ruler_height) {
                cache
                    .ruler_left
                    .extend_from_slice(&row[..cache.ruler_width]);
            }
        }
        self.background = cache;
    }
    fn paint(
        &self,
        region: RECT,
        partial: bool,
        draw: &impl Fn(&Canvas<'_>),
    ) -> Result<(), WindowError> {
        let stride = self.work.width() as usize;
        let height = self.work.height() as usize;
        let left = region.left as usize;
        let right = region.right as usize;
        let top = region.top as usize;
        let bottom = region.bottom as usize;
        let cache = &self.background;
        let dot = self.px(1).max(1) as usize;
        // SAFETY: The region is inside the owned DIB. GDI is flushed before pixel access.
        unsafe {
            GdiFlush();
            let pixels = std::slice::from_raw_parts_mut(self.pixels.as_ptr(), stride * height);
            for y in top..bottom {
                let row = &mut pixels[y * stride + left..y * stride + right];
                if y < cache.ruler_height {
                    row.copy_from_slice(&cache.ruler_top[y * stride + left..y * stride + right]);
                    continue;
                }
                if cache.key.grid_step.is_some_and(|step| y % step < dot) {
                    row.copy_from_slice(&cache.grid_row[left..right]);
                } else {
                    row.fill(0);
                }
                let ruler_end = cache.ruler_width.min(right);
                if left < ruler_end {
                    let start = (y - cache.ruler_height) * cache.ruler_width;
                    for (pixel, &ruler) in row
                        .iter_mut()
                        .zip(&cache.ruler_left[start + left..start + ruler_end])
                    {
                        if ruler & 0x00ff_ffff != 0 {
                            *pixel = ruler;
                        }
                    }
                }
            }
        }
        // SAFETY: Clip changes apply to this DIB DC only. Restore the previous clip after drawing.
        let saved = if partial {
            unsafe { SaveDC(self.dc) }
        } else {
            0
        };
        if partial && saved == 0 {
            return Err(platform::error("SaveDC (overlay)"));
        }
        if partial {
            // SAFETY: The clip coordinates are inside the DIB.
            if unsafe {
                IntersectClipRect(
                    self.dc,
                    region.left,
                    region.top,
                    region.right,
                    region.bottom,
                )
            } == RGN_ERROR
            {
                unsafe { RestoreDC(self.dc, saved) };
                return Err(platform::error("IntersectClipRect (overlay)"));
            }
        }
        draw(&Canvas(self));
        // SAFETY: Drawing is complete and the upload structures live through the Win32 call.
        unsafe {
            if partial {
                RestoreDC(self.dc, saved);
            }
            GdiFlush();
            let pixels = std::slice::from_raw_parts_mut(self.pixels.as_ptr(), stride * height);
            for row in pixels[top * stride..bottom * stride].chunks_exact_mut(stride) {
                for pixel in &mut row[left..right] {
                    *pixel = if *pixel & 0x00ff_ffff == 0 {
                        0x0100_0000
                    } else {
                        *pixel | 0xff00_0000
                    };
                }
            }
            let destination = POINT {
                x: self.work.left,
                y: self.work.top,
            };
            let source = POINT::default();
            let size = SIZE {
                cx: self.work.width(),
                cy: self.work.height(),
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let applied = if partial {
                let update = UPDATELAYEREDWINDOWINFO {
                    cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                    pptDst: &destination,
                    psize: &size,
                    hdcSrc: self.dc,
                    pptSrc: &source,
                    pblend: &blend,
                    dwFlags: ULW_ALPHA | ULW_EX_NORESIZE,
                    prcDirty: &region,
                    ..Default::default()
                };
                UpdateLayeredWindowIndirect(self.hwnd, &update)
            } else {
                UpdateLayeredWindow(
                    self.hwnd,
                    null_mut(),
                    &destination,
                    &size,
                    self.dc,
                    &source,
                    0,
                    &blend,
                    ULW_ALPHA,
                )
            };
            if applied == 0 {
                return Err(platform::error("UpdateLayeredWindow"));
            }
        }
        Ok(())
    }
    pub fn show(&self) {
        // SAFETY: The surface owns the overlay HWND; this display command does not activate it.
        unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
    }
    pub(crate) fn diagnostic_pixel(&self, x: usize, y: usize) -> u32 {
        let stride = self.work.width() as usize;
        assert!(x < stride && y < self.work.height() as usize);
        // SAFETY: The pixel is in this surface, and all pending GDI operations are flushed.
        unsafe {
            GdiFlush();
            *self.pixels.as_ptr().add(y * stride + x)
        }
    }
    pub(crate) fn supports_partial_updates(&self) -> bool {
        self.partial_updates
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: Deselect the bitmap and font before destroying the owned GDI resources.
        unsafe {
            DestroyWindow(self.hwnd);
            SelectObject(self.dc, self.old_bitmap);
            DeleteObject(self.bitmap);
            if !self.font.is_null() && !self.old_font.is_null() {
                SelectObject(self.dc, self.old_font);
                DeleteObject(self.font);
            }
            DeleteDC(self.dc);
        }
    }
}
pub struct Canvas<'a>(&'a Surface);
impl Canvas<'_> {
    pub fn area(&self) -> Rect {
        self.0.work
    }
    pub fn px(&self, logical: i32) -> i32 {
        self.0.px(logical)
    }
    pub fn draw_grid(&self, step: usize, dot: usize, color: u32) {
        let width = self.0.work.width() as usize;
        let height = self.0.work.height() as usize;
        let rgb = ((color & 0xff) << 16) | (color & 0xff00) | ((color >> 16) & 0xff);
        // SAFETY: This canvas is used on the thread owning the DIB. Flush GDI before writing its pixels.
        let pixels = unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.0.pixels.as_ptr(), width * height)
        };
        for y in (0..height).step_by(step) {
            for row in pixels[y * width..(y + dot).min(height) * width].chunks_exact_mut(width) {
                for x in (0..width).step_by(step) {
                    row[x..(x + dot).min(width)].fill(rgb);
                }
            }
        }
    }
    fn draw_rulers(&self) {
        let work = self.area();
        let height = self.px(22);
        self.fill(Rect::new(work.left, work.top, work.width(), height), INK);
        self.fill(Rect::new(work.left, work.top, height, work.height()), INK);
        for x in (work.left + height..work.right).step_by(self.px(64) as usize) {
            self.label(
                Rect::new(x, work.top, self.px(45), height),
                &(x - work.left).to_string(),
                WHITE,
            );
        }
        for y in (work.top + height..work.bottom).step_by(self.px(64) as usize) {
            self.label(
                Rect::new(work.left, y, height, height),
                &(y - work.top).to_string(),
                WHITE,
            );
        }
    }
    pub fn fill(&self, r: Rect, color: u32) {
        if !r.valid() {
            return;
        }
        let work = self.0.work;
        let r = RECT {
            left: r.left - work.left,
            top: r.top - work.top,
            right: r.right - work.left,
            bottom: r.bottom - work.top,
        };
        // SAFETY: The temporary brush is used synchronously on the live canvas DC.
        unsafe {
            let brush = CreateSolidBrush(color);
            if !brush.is_null() {
                FillRect(self.0.dc, &r, brush);
                DeleteObject(brush);
            }
        }
    }
    pub fn outline(&self, r: Rect, color: u32, width: i32) {
        self.fill(Rect::new(r.left, r.top, r.width(), width), color);
        self.fill(Rect::new(r.left, r.bottom - width, r.width(), width), color);
        self.fill(Rect::new(r.left, r.top, width, r.height()), color);
        self.fill(Rect::new(r.right - width, r.top, width, r.height()), color);
    }
    pub fn label(&self, r: Rect, value: &str, color: u32) {
        self.fill(r, INK);
        // SAFETY: The UTF-16 input buffer lives throughout TextOutW and the DC is owned by the surface.
        unsafe {
            let data: Vec<u16> = value.encode_utf16().collect();
            SetTextColor(self.0.dc, color);
            TextOutW(
                self.0.dc,
                r.left - self.0.work.left + self.px(7),
                r.top - self.0.work.top + self.px(2),
                data.as_ptr(),
                data.len() as i32,
            );
        }
    }
    pub fn line(&self, start: Point, end: Point, color: u32) {
        let width = self.px(1).max(1);
        if start.x == end.x {
            self.fill(
                Rect::new(
                    start.x,
                    start.y.min(end.y),
                    width,
                    (end.y - start.y).abs().max(width),
                ),
                color,
            );
        } else {
            self.fill(
                Rect::new(
                    start.x.min(end.x),
                    start.y,
                    (end.x - start.x).abs().max(width),
                    width,
                ),
                color,
            );
        }
    }
}
