//! A picture in memory that GDI draws on: shown in a window, made into an icon, or saved as a PNG.

use std::ffi::c_void;
use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn contains(&self, point: (i32, i32)) -> bool {
        point.0 >= self.x && point.0 < self.x + self.w && point.1 >= self.y && point.1 < self.y + self.h
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    fn gdi(&self) -> RECT {
        RECT { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Body,
    Strong,
    Small,
    /// For the number in the icon: as high as the icon allows.
    Icon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Colours are 0xRRGGBB.
pub struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u32,
    fonts: [HFONT; 4],
    pub width: i32,
    pub height: i32,
    pub dpi: u32,
}

fn colorref(color: u32) -> u32 {
    (color & 0xff) << 16 | (color & 0xff00) | (color >> 16) & 0xff
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

impl Canvas {
    /// `width` and `height` in pixels; `dpi` only sizes the fonts.
    pub fn new(width: i32, height: i32, dpi: u32) -> Canvas {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width;
            info.bmiHeader.biHeight = -height; // the first row is the top one
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut bits: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            assert!(!bitmap.is_null() && !bits.is_null(), "no memory for a picture of {width} x {height}");
            let before = SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT as _);
            let font = |points: i32, weight: i32, face: &str| {
                CreateFontW(
                    -(points * dpi as i32 + 36) / 72,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as _,
                    OUT_DEFAULT_PRECIS as _,
                    CLIP_DEFAULT_PRECIS as _,
                    CLEARTYPE_QUALITY as _,
                    0,
                    wide(face).as_ptr(),
                )
            };
            let icon = CreateFontW(
                -(height * 3 / 4),
                0,
                0,
                0,
                700,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                ANTIALIASED_QUALITY as _,
                0,
                wide("Segoe UI").as_ptr(),
            );
            let fonts = [font(9, 400, "Segoe UI"), font(9, 600, "Segoe UI"), font(8, 400, "Segoe UI"), icon];
            Canvas { dc, bitmap, before, bits: bits.cast(), fonts, width, height, dpi }
        }
    }

    /// A length of the design, which is drawn for 96 dots per inch, in pixels.
    pub fn px(&self, length: i32) -> i32 {
        (length * self.dpi as i32 + 48) / 96
    }

    pub fn dc(&self) -> HDC {
        self.dc
    }

    pub fn fill(&mut self, rect: Rect, color: u32) {
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            FillRect(self.dc, &rect.gdi(), brush);
            DeleteObject(brush);
        }
    }

    /// A filled rectangle with round corners, with a line of `border` around it when that is another colour.
    pub fn round(&mut self, rect: Rect, radius: i32, color: u32, border: u32) {
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            let pen = CreatePen(PS_SOLID, 1, colorref(border));
            let (old_brush, old_pen) = (SelectObject(self.dc, brush), SelectObject(self.dc, pen));
            RoundRect(self.dc, rect.x, rect.y, rect.x + rect.w, rect.y + rect.h, radius * 2, radius * 2);
            SelectObject(self.dc, old_brush);
            SelectObject(self.dc, old_pen);
            DeleteObject(brush);
            DeleteObject(pen);
        }
    }

    pub fn line(&mut self, points: &[(i32, i32)], color: u32, width: i32) {
        if points.len() < 2 {
            return;
        }
        unsafe {
            let pen = CreatePen(PS_SOLID, width, colorref(color));
            let old = SelectObject(self.dc, pen);
            let points: Vec<POINT> = points.iter().map(|p| POINT { x: p.0, y: p.1 }).collect();
            Polyline(self.dc, points.as_ptr(), points.len() as i32);
            SelectObject(self.dc, old);
            DeleteObject(pen);
        }
    }

    /// The width and the height of a line of text.
    pub fn measure(&self, text: &str, font: Font) -> (i32, i32) {
        unsafe {
            let old = SelectObject(self.dc, self.fonts[font as usize]);
            let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            let text = wide(text);
            DrawTextW(self.dc, text.as_ptr(), -1, &mut rect, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(self.dc, old);
            (rect.right, rect.bottom)
        }
    }

    /// The height of a text that goes on in the next line at the width of `width`.
    pub fn measure_wrapped(&self, text: &str, font: Font, width: i32) -> i32 {
        unsafe {
            let old = SelectObject(self.dc, self.fonts[font as usize]);
            let mut rect = RECT { left: 0, top: 0, right: width, bottom: 0 };
            let text = wide(text);
            DrawTextW(self.dc, text.as_ptr(), -1, &mut rect, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
            SelectObject(self.dc, old);
            rect.bottom
        }
    }

    /// A line of text in the middle of the height of `rect`; what does not fit ends in "…".
    pub fn text(&mut self, text: &str, rect: Rect, font: Font, color: u32, align: Align) {
        let format = match align {
            Align::Left => DT_LEFT,
            Align::Center => DT_CENTER,
            Align::Right => DT_RIGHT,
        };
        self.draw(text, rect, font, color, format | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
    }

    pub fn text_wrapped(&mut self, text: &str, rect: Rect, font: Font, color: u32) {
        self.draw(text, rect, font, color, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
    }

    fn draw(&mut self, text: &str, rect: Rect, font: Font, color: u32, format: u32) {
        unsafe {
            let old = SelectObject(self.dc, self.fonts[font as usize]);
            SetTextColor(self.dc, colorref(color));
            let text = wide(text);
            DrawTextW(self.dc, text.as_ptr(), -1, &mut rect.gdi(), format);
            SelectObject(self.dc, old);
        }
    }

    /// 0xRRGGBB at a point.
    pub fn pixel(&self, x: i32, y: i32) -> u32 {
        assert!(x >= 0 && y >= 0 && x < self.width && y < self.height);
        unsafe {
            GdiFlush();
            *self.bits.add((y * self.width + x) as usize) & 0xff_ffff
        }
    }

    /// The rows from the top, as 0xAARRGGBB with the alpha that GDI left: nothing.
    pub fn pixels(&self) -> &[u32] {
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.width * self.height) as usize)
        }
    }

    pub fn pixels_mut(&mut self) -> &mut [u32] {
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize)
        }
    }

    pub fn bitmap(&self) -> HBITMAP {
        self.bitmap
    }

    /// Show the upper `height` rows in a window.
    #[allow(clippy::not_unsafe_ptr_arg_deref)] // a device context is a handle, and nothing is read through it
    pub fn show(&self, target: HDC, height: i32) {
        unsafe {
            BitBlt(target, 0, 0, self.width, height.min(self.height), self.dc, 0, 0, SRCCOPY);
        }
    }

    /// Put another picture onto this one.
    pub fn put(&mut self, other: &Canvas, x: i32, y: i32) {
        unsafe {
            BitBlt(self.dc, x, y, other.width, other.height, other.dc, 0, 0, SRCCOPY);
        }
    }

    /// The upper `height` rows as a PNG file.
    pub fn png(&self, height: i32) -> Vec<u8> {
        let height = height.clamp(1, self.height);
        let mut raw = Vec::with_capacity((self.width as usize * 4 + 1) * height as usize);
        for row in self.pixels().chunks(self.width as usize).take(height as usize) {
            raw.push(0);
            for pixel in row {
                raw.extend_from_slice(&[(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8, 255]);
            }
        }
        png(self.width as u32, height as u32, &raw)
    }

    pub fn save(&self, path: &Path, height: i32) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, self.png(height))
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.before);
            DeleteObject(self.bitmap);
            for font in self.fonts {
                DeleteObject(font);
            }
            DeleteDC(self.dc);
        }
    }
}

/// A PNG of rows that each start with a zero and go on with red, green, blue and alpha. Not compressed:
/// it is for a test or a screenshot, and not worth a dependency.
fn png(width: u32, height: u32, raw: &[u8]) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc = 0xffff_ffffu32;
        for byte in &out[start..] {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 { 0xedb8_8320 ^ (crc >> 1) } else { crc >> 1 };
            }
        }
        out.extend_from_slice(&(!crc).to_be_bytes());
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    let mut data = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65535).peekable();
    while let Some(block) = blocks.next() {
        data.push(u8::from(blocks.peek().is_none()));
        data.extend_from_slice(&(block.len() as u16).to_le_bytes());
        data.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        data.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in raw {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    data.extend_from_slice(&(b << 16 | a).to_be_bytes());
    chunk(&mut out, b"IDAT", &data);
    chunk(&mut out, b"IEND", &[]);
    out
}
