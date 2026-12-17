// All painting stays on a single UI thread. Video frames go straight into
// a presentation-size D3D texture; no GDI screenshots or CPU readback.
use crate::{model::*, movie::*, photo::Frame};
use windows::{
    core::*,
    Foundation::Numerics::Matrix3x2,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::*,
            Direct3D11::*,
            DirectWrite::*,
            Dxgi::{Common::*, *},
            Imaging::*,
        },
        System::Com::*,
        UI::Shell::SHCreateMemStream,
    },
};

fn rect(b: Box2) -> D2D_RECT_F {
    D2D_RECT_F {
        left: b.x,
        top: b.y,
        right: b.x + b.w,
        bottom: b.y + b.h,
    }
}
fn rr(b: Box2, r: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: rect(b),
        radiusX: r,
        radiusY: r,
    }
}
fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (rgb >> 16) as f32 / 255.,
        g: ((rgb >> 8) & 255) as f32 / 255.,
        b: (rgb & 255) as f32 / 255.,
        a,
    }
}
fn props(flags: D2D1_BITMAP_OPTIONS, alpha: D2D1_ALPHA_MODE) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: alpha,
        },
        dpiX: 96.,
        dpiY: 96.,
        bitmapOptions: flags,
        ..Default::default()
    }
}
fn translate(x: f32, y: f32) -> Matrix3x2 {
    Matrix3x2 {
        M11: 1.,
        M22: 1.,
        M31: x,
        M32: y,
        ..Default::default()
    }
}
struct VideoSurface {
    surface: IDXGISurface,
    map: ID2D1Bitmap1,
    w: u32,
    h: u32,
}
struct Glass {
    bmp: ID2D1Bitmap1,
    blur: ID2D1Effect,
    brush: ID2D1ImageBrush,
    w: u32,
    h: u32,
}
impl Glass {
    unsafe fn new(dc: &ID2D1DeviceContext, w: u32, h: u32) -> Result<Self> {
        let bmp = dc.CreateBitmap(
            D2D_SIZE_U {
                width: w,
                height: h,
            },
            None,
            0,
            &props(D2D1_BITMAP_OPTIONS_TARGET, D2D1_ALPHA_MODE_PREMULTIPLIED),
        )?;
        let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur)?;
        blur.SetInput(0, &bmp, true);
        blur.SetValue(
            D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
            D2D1_PROPERTY_TYPE_FLOAT,
            &8f32.to_ne_bytes(),
        )?;
        let brush = dc.CreateImageBrush(
            &blur.GetOutput()?,
            &D2D1_IMAGE_BRUSH_PROPERTIES {
                sourceRectangle: rect(Box2::new(0., 0., w as f32, h as f32)),
                interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
            },
            None,
        )?;
        Ok(Self {
            bmp,
            blur,
            brush,
            w,
            h,
        })
    }
}
pub struct Render {
    pub d: ID3D11Device,
    swap: IDXGISwapChain,
    dc: ID2D1DeviceContext,
    back: Option<ID2D1Bitmap1>,
    photo: Option<ID2D1Bitmap1>,
    home_mark: std::cell::OnceCell<Option<ID2D1Bitmap1>>,
    home_backdrop: std::cell::OnceCell<Option<ID2D1Bitmap1>>,
    video: Option<VideoSurface>,
    glass: Option<Glass>,
    glass_enabled: bool,
    ink: ID2D1SolidColorBrush,
    end_stop_triangle: ID2D1PathGeometry,
    fonts: Vec<IDWriteTextFormat>,
    text_factory: IDWriteFactory,
    pub w: f32,
    pub h: f32,
    pub dpi: f32,
}
pub struct View<'a> {
    pub layout: &'a Layout,
    pub home: Option<&'a HomeLayout>,
    pub image: Option<Box2>,
    pub movie: Option<&'a Movie>,
    pub hover: Option<Action>,
    pub alpha: f32,
    pub zoom: f32,
    pub full: bool,
    pub status: &'a str,
    pub hint: &'a str,
    pub end_mode: EndMode,
    pub focus: Option<Action>,
    pub volume_open: bool,
    pub volume: f64,
}
impl Render {
    pub unsafe fn new(hwnd: HWND) -> Result<Self> {
        let desc = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ..Default::default()
            },
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            OutputWindow: hwnd,
            Windowed: TRUE,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            ..Default::default()
        };
        let (mut dev, mut chain, mut ctx) = (None, None, None);
        let mut hw = true;
        for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            hw = driver == D3D_DRIVER_TYPE_HARDWARE;
            let flags = if hw {
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT
            } else {
                D3D11_CREATE_DEVICE_BGRA_SUPPORT
            };
            let result = D3D11CreateDeviceAndSwapChain(
                None,
                driver,
                None,
                flags,
                None,
                D3D11_SDK_VERSION,
                Some(&desc),
                Some(&mut chain),
                Some(&mut dev),
                None,
                Some(&mut ctx),
            );
            if result.is_ok() {
                break;
            }
            if !hw {
                result?;
            }
        }
        let d = dev.unwrap();
        let swap = chain.unwrap();
        let multi: ID3D11Multithread = ctx.unwrap().cast()?;
        let _ = multi.SetMultithreadProtected(true);
        let dx: IDXGIDevice = d.cast()?;
        let f: IDXGIFactory = swap.GetParent()?;
        let _ = f.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
        let dc =
            D2D1CreateDevice(&dx, None)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let ink = dc.CreateSolidColorBrush(&color(0xffffff, 1.), None)?;
        // Cache the outlined play triangle. Alternate-fill leaves its center
        // transparent (including against any video/blur under the controls).
        let end_stop_triangle = dc.GetFactory()?.CreatePathGeometry()?;
        let sink = end_stop_triangle.Open()?;
        sink.SetFillMode(D2D1_FILL_MODE_ALTERNATE);
        for contour in [END_STOP_TRIANGLE, END_STOP_HOLE] {
            let [base, tip, last] = contour.map(|(x, y)| D2D_POINT_2F { x, y });
            sink.BeginFigure(base, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&[tip, last]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        }
        sink.Close()?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut fonts = vec![];
        for (idx, (face, size, weight)) in [
            (w!("Segoe UI"), 12., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            (w!("Segoe UI"), 14., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            (w!("Segoe MDL2 Assets"), 17., DWRITE_FONT_WEIGHT_NORMAL),
            (w!("Segoe MDL2 Assets"), 24., DWRITE_FONT_WEIGHT_NORMAL),
            (w!("Segoe UI"), 30., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            (w!("Microsoft YaHei UI"), 14., DWRITE_FONT_WEIGHT_NORMAL),
            (w!("Microsoft YaHei UI"), 14., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            (w!("Segoe MDL2 Assets"), 14., DWRITE_FONT_WEIGHT_NORMAL),
            (w!("Microsoft YaHei UI"), 11.5, DWRITE_FONT_WEIGHT_NORMAL),
            (w!("Microsoft YaHei UI"), 13., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            (w!("Microsoft YaHei UI"), 13., DWRITE_FONT_WEIGHT_NORMAL),
            (w!("Microsoft YaHei UI"), 11.5, DWRITE_FONT_WEIGHT_NORMAL),
            (w!("Segoe UI"), 24., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            (w!("Microsoft YaHei UI"), 10., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            (w!("Microsoft YaHei UI"), 11., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            (w!("Segoe UI"), 39., DWRITE_FONT_WEIGHT_BOLD),
            (w!("Microsoft YaHei UI"), 16., DWRITE_FONT_WEIGHT_NORMAL),
            (w!("Microsoft YaHei UI"), 17., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            (w!("Microsoft YaHei UI"), 14., DWRITE_FONT_WEIGHT_NORMAL),
            (w!("Microsoft YaHei UI"), 16., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            (w!("Microsoft YaHei UI"), 12., DWRITE_FONT_WEIGHT_SEMI_BOLD),
            (w!("Microsoft YaHei UI"), 10.5, DWRITE_FONT_WEIGHT_NORMAL),
        ]
        .into_iter()
        .enumerate()
        {
            let fmt = dw.CreateTextFormat(
                face,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("zh-CN"),
            )?;
            fmt.SetTextAlignment(if (8..=10).contains(&idx) || matches!(idx, 17 | 18 | 21) {
                DWRITE_TEXT_ALIGNMENT_LEADING
            } else {
                DWRITE_TEXT_ALIGNMENT_CENTER
            })?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            fonts.push(fmt);
        }
        Ok(Self {
            d,
            swap,
            dc,
            back: None,
            photo: None,
            home_mark: Default::default(),
            home_backdrop: Default::default(),
            video: None,
            glass: None,
            glass_enabled: hw && std::env::var_os("LUMIV_NO_BLUR").is_none(),
            ink,
            end_stop_triangle,
            fonts,
            text_factory: dw,
            w: 0.,
            h: 0.,
            dpi: 1.,
        })
    }
    pub unsafe fn resize(&mut self, w: u32, h: u32, dpi: f32) -> Result<()> {
        if w == 0 || h == 0 {
            return Ok(());
        }
        self.dc.SetTarget(None);
        self.back = None;
        self.swap
            .ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
        let buf: IDXGISurface = self.swap.GetBuffer(0)?;
        let back = self.dc.CreateBitmapFromDxgiSurface(
            &buf,
            Some(&props(
                D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                D2D1_ALPHA_MODE_IGNORE,
            )),
        )?;
        self.dc.SetTarget(&back);
        self.back = Some(back);
        self.dpi = dpi;
        self.w = w as f32 / dpi;
        self.h = h as f32 / dpi;
        self.dc.SetDpi(dpi * 96., dpi * 96.);
        Ok(())
    }
    pub fn clear(&mut self) {
        self.photo = None;
        self.video = None;
        self.glass = None;
    }
    pub unsafe fn upload(&mut self, f: &Frame) -> Result<()> {
        self.photo = Some(self.dc.CreateBitmap(
            D2D_SIZE_U {
                width: f.width,
                height: f.height,
            },
            Some(f.data.as_ptr().cast()),
            f.width * 4,
            &props(D2D1_BITMAP_OPTIONS_NONE, D2D1_ALPHA_MODE_PREMULTIPLIED),
        )?);
        Ok(())
    }
    fn fit(&self, aspect: f32) -> Box2 {
        let width = self.w.min(self.h * aspect);
        let height = width / aspect;
        Box2::new((self.w - width) / 2., (self.h - height) / 2., width, height)
    }
    pub unsafe fn tick(&mut self, m: &mut Movie) -> Result<bool> {
        if !m.ready || self.w <= 0. {
            return Ok(false);
        }
        let dst = self.fit(m.aspect);
        let w = ((dst.w * self.dpi).round() as u32).max(2);
        let h = ((dst.h * self.dpi).round() as u32).max(2);
        let changed = self.video.as_ref().is_none_or(|v| v.w != w || v.h != h);
        // Hold the previous presentation texture on resize until MF delivers a
        // real frame. Paused media can then be safely scaled without a re-seek.
        if changed
            && self.video.is_some()
            && !m.playing
            && m.scrub.target.is_none()
            && !m.engine.IsSeeking().as_bool()
        {
            let old = self.video.as_ref().unwrap();
            return m.transfer(&old.surface, old.w as i32, old.h as i32);
        }
        if changed {
            let mut tex = None;
            self.d.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut tex),
            )?;
            let tex = tex.unwrap();
            let surface: IDXGISurface = tex.cast()?;
            let map = self.dc.CreateBitmapFromDxgiSurface(
                &surface,
                Some(&props(D2D1_BITMAP_OPTIONS_NONE, D2D1_ALPHA_MODE_IGNORE)),
            )?;
            let rendered = m.transfer(&surface, w as i32, h as i32)?;
            if rendered || self.video.is_none() {
                self.video = Some(VideoSurface { surface, map, w, h });
            }
            return Ok(rendered);
        }
        m.transfer(&self.video.as_ref().unwrap().surface, w as i32, h as i32)
    }
    pub fn can_draw(&self) -> bool {
        self.back.is_some()
    }
    unsafe fn text(&self, s: &str, b: Box2, font: usize, c: u32, a: f32) {
        self.ink.SetColor(&color(c, a));
        self.dc.DrawText(
            &s.encode_utf16().collect::<Vec<_>>(),
            &self.fonts[font],
            &rect(b),
            &self.ink,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
    unsafe fn fill(&self, b: Box2, r: f32, c: u32, a: f32) {
        self.ink.SetColor(&color(c, a));
        self.dc.FillRoundedRectangle(&rr(b, r), &self.ink);
    }
    unsafe fn stroke(&self, b: Box2, r: f32, c: u32, a: f32) {
        self.ink.SetColor(&color(c, a));
        self.dc.DrawRoundedRectangle(&rr(b, r), &self.ink, 1., None);
    }
    unsafe fn bitmap(&self, bmp: &ID2D1Bitmap1, b: Box2) {
        self.dc.DrawBitmap(
            bmp,
            Some(&rect(b)),
            1.,
            D2D1_INTERPOLATION_MODE_LINEAR,
            None,
            None,
        );
    }
    // Only the footprint of the bar + a 24 DIP kernel margin is blurred.
    // At high DPI the blur intermediate remains at 96dpi to limit fill rate.
    unsafe fn frosted(&mut self, bmp: &ID2D1Bitmap1, dst: Box2, b: Box2, alpha: f32) -> bool {
        if !self.glass_enabled {
            return false;
        }
        let (w, h) = (b.w.ceil() as u32 + 48, b.h.ceil() as u32 + 48);
        if self.glass.as_ref().is_none_or(|g| (g.w, g.h) != (w, h)) {
            self.glass = Glass::new(&self.dc, w, h).ok();
        }
        let Some(g) = &self.glass else {
            self.glass_enabled = false;
            return false;
        };
        let (x, y) = (b.x - 24., b.y - 24.);
        self.dc.SetTarget(&g.bmp);
        self.dc.SetDpi(96., 96.);
        self.dc.Clear(Some(&color(0x08090b, 1.)));
        self.bitmap(bmp, Box2::new(dst.x - x, dst.y - y, dst.w, dst.h));
        self.dc.SetTarget(self.back.as_ref().unwrap());
        self.dc.SetDpi(self.dpi * 96., self.dpi * 96.);
        g.blur.SetInput(0, &g.bmp, true);
        g.brush.SetTransform(&translate(x, y));
        g.brush.SetOpacity(alpha);
        self.dc.FillRoundedRectangle(&rr(b, 22.), &g.brush);
        true
    }
    unsafe fn end_stop_icon(&self, b: Box2, alpha: f32) {
        let ((x, y), bars) = end_stop_geometry(b, self.dpi);
        let mut before = Matrix3x2::default();
        self.dc.GetTransform(&mut before);
        self.dc.SetTransform(&translate(x, y));
        self.ink.SetColor(&color(0xffffff, alpha));
        self.dc
            .FillGeometry(&self.end_stop_triangle, &self.ink, None::<&ID2D1Brush>);
        self.dc.SetTransform(&before);
        for bar in bars {
            self.fill(bar, bar.w * 0.5, 0xffffff, alpha);
        }
    }
    unsafe fn controls(&self, v: &View, blur: bool) {
        use Action::*;
        let b = v.layout.bar;
        let a = v.alpha;
        self.fill(b, 22., 0x13151b, if blur { 0.57 * a } else { 0.82 * a });
        self.stroke(b, 22., 0xffffff, 0.24 * a);
        for &(action, x) in &v.layout.buttons {
            if action == Seek {
                continue;
            }
            let on = v.hover == Some(action);
            let focused = v.focus == Some(action);
            if on {
                self.fill(
                    Box2::new(x.x + 2., x.y + 3., x.w - 4., x.h - 6.),
                    13.,
                    0xffffff,
                    0.16 * a,
                );
            }
            if focused {
                self.stroke(
                    Box2::new(x.x + 2., x.y + 2., x.w - 4., x.h - 4.),
                    13.,
                    0xffffff,
                    0.54 * a,
                );
            }
            if action == Action::EndMode && v.end_mode == crate::model::EndMode::Stop {
                self.end_stop_icon(x, a);
                continue;
            }
            let (glyph, font) = match action {
                Prev => ("\u{e892}".to_owned(), 2),
                Next => ("\u{e893}".to_owned(), 2),
                Play => (
                    (if v.movie.is_some_and(|m| m.playing) {
                        "\u{e769}"
                    } else {
                        "\u{e768}"
                    })
                    .into(),
                    3,
                ),
                Rate => (format!("{}×", v.movie.map_or(1., |m| m.effective_rate)), 1),
                Mute => (
                    (if v.volume <= 0. || v.movie.is_some_and(|m| m.muted) {
                        "\u{e74f}"
                    } else {
                        "\u{e767}"
                    })
                    .into(),
                    2,
                ),
                Minus => ("\u{e738}".into(), 2),
                Plus => ("\u{e710}".into(), 2),
                Fit => (format!("{:.0}%", v.zoom * 100.), 1),
                Full => ((if v.full { "\u{e73f}" } else { "\u{e740}" }).into(), 2),
                Action::EndMode => (
                    match v.end_mode {
                        crate::model::EndMode::Stop => unreachable!(),
                        crate::model::EndMode::Loop => "\u{e8ed}",
                        crate::model::EndMode::Next => "\u{e893}",
                    }
                    .into(),
                    7,
                ),
                _ => continue,
            };
            self.text(&glyph, x, font, 0xffffff, a);
        }
        if v.volume_open {
            if let Some(rail) = v.layout.volume_rail() {
                let track = volume_track(rail);
                let y = track.y + track.h / 2.;
                let f = v.volume.clamp(0., 1.) as f32;
                self.fill(
                    Box2::new(track.x, y - 1.5, track.w, 3.),
                    1.5,
                    0xffffff,
                    0.26 * a,
                );
                self.fill(
                    Box2::new(track.x, y - 1.5, track.w * f, 3.),
                    1.5,
                    0xffffff,
                    0.94 * a,
                );
                self.fill(Box2::new(track.at(f) - 4., y - 4., 8., 8.), 4., 0xffffff, a);
            }
        }
        if let Some(m) = v.movie {
            let track = v.layout.track();
            let total = m.duration();
            let t = m.time();
            let f = if total > 0. {
                (t / total).clamp(0., 1.) as f32
            } else {
                0.
            };
            let y = track.y + track.h / 2.;
            self.text(
                &clock(t),
                Box2::new(b.x + 5., y - 11., 68., 22.),
                0,
                0xffffff,
                a,
            );
            self.text(
                &clock(total),
                Box2::new(track.x + track.w + 2., y - 11., 68., 22.),
                0,
                0xffffff,
                0.8 * a,
            );
            self.fill(
                Box2::new(track.x, y - 2., track.w, 4.),
                2.,
                0xffffff,
                0.32 * a,
            );
            self.fill(Box2::new(track.x, y - 2., track.w * f, 4.), 2., 0xffffff, a);
            let r = if v.hover == Some(Seek) || m.scrub.target.is_some() {
                6.
            } else {
                4.
            };
            self.fill(
                Box2::new(track.at(f) - r, y - r, 2. * r, 2. * r),
                r,
                0xffffff,
                a,
            );
        }
    }
    unsafe fn line(&self, a: (f32, f32), b: (f32, f32), width: f32, rgb: u32, alpha: f32) {
        self.ink.SetColor(&color(rgb, alpha));
        self.dc.DrawLine(
            D2D_POINT_2F { x: a.0, y: a.1 },
            D2D_POINT_2F { x: b.0, y: b.1 },
            &self.ink,
            width,
            None,
        );
    }
    unsafe fn home_symbol(&self, b: Box2, kind: usize, opacity: f32) {
        let pt = |x: f32, y: f32| (b.x + b.w * x, b.y + b.h * y);
        let accent = if kind == 0 { 0x102750 } else { 0x9aaef8 };
        let weight = (b.w * 0.077).clamp(1., 1.65);
        let draw = |a: (f32, f32), z: (f32, f32)| {
            self.line(pt(a.0, a.1), pt(z.0, z.1), weight, accent, opacity * 0.99)
        };
        let border = if kind == 0 {
            Box2::new(b.x + b.w * 0.055, b.y + b.h * 0.35, b.w * 0.89, b.h * 0.53)
        } else {
            Box2::new(b.x + b.w * 0.07, b.y + b.h * 0.09, b.w * 0.86, b.h * 0.79)
        };
        self.ink.SetColor(&color(accent, opacity * 0.99));
        self.dc
            .DrawRoundedRectangle(&rr(border, b.w * 0.13), &self.ink, weight, None);
        match kind {
            0 => {
                draw((0.055, 0.37), (0.055, 0.2));
                draw((0.055, 0.2), (0.38, 0.2));
                draw((0.38, 0.2), (0.50, 0.35));
                draw((0.06, 0.49), (0.93, 0.49));
            }
            1 => {
                draw((0.1, 0.72), (0.34, 0.48));
                draw((0.34, 0.48), (0.66, 0.80));
                draw((0.56, 0.70), (0.71, 0.54));
                draw((0.71, 0.54), (0.9, 0.73));
                let (x, y) = pt(0.31, 0.32);
                let e = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x, y },
                    radiusX: weight * 0.73,
                    radiusY: weight * 0.73,
                };
                self.dc.FillEllipse(&e, &self.ink);
            }
            _ => {
                draw((0.37, 0.33), (0.69, 0.485));
                draw((0.69, 0.485), (0.37, 0.64));
                draw((0.37, 0.64), (0.37, 0.33));
            }
        }
    }
    unsafe fn home(&self, v: &View, ui: &HomeLayout) {
        // The original vector is rasterized at build time. One small embedded
        // JPEG + one WIC decode, not an animated glow, shader, or full-frame blur.
        self.dc.Clear(Some(&color(0x0d1128, 1.)));
        if let Some(bg) = self.home_backdrop.get_or_init(|| {
            self.home_bitmap(include_bytes!("../assets/lumiv-home.jpg"), 4 * 1024 * 1024)
                .ok()
        }) {
            let opacity = [0.66, 0.88, 1.][ui.density];
            let area = Box2::new(0., 0., self.w, self.h);
            if let Some((source_at, target_at)) = ui.backdrop_split() {
                let img = bg.GetSize();
                // Snap the shared boundary to a device pixel: no light line
                // from double-blending or a filtering seam on fractional DPI.
                let split = (self.h * target_at * self.dpi).round() / self.dpi;
                let source_split = img.height * source_at;
                let upper = Box2::new(0., 0., img.width, source_split);
                let lower = Box2::new(0., source_split, img.width, img.height - source_split);
                for (src, dst) in [
                    (upper, Box2::new(0., 0., area.w, split)),
                    (lower, Box2::new(0., split, area.w, area.h - split)),
                ] {
                    self.dc.DrawBitmap(
                        bg,
                        Some(&rect(dst)),
                        opacity,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        Some(&rect(src)),
                        None,
                    );
                }
            } else {
                self.dc.DrawBitmap(
                    bg,
                    Some(&rect(area)),
                    opacity,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
            }
        }
        if let Some(brand) = self.home_mark.get_or_init(|| {
            self.home_bitmap(include_bytes!("../assets/lumiv-mark.png"), 256 * 256 * 4)
                .ok()
        }) {
            let snap = |value: f32| (value * self.dpi).round() / self.dpi;
            let q = ui.mark;
            self.dc.DrawBitmap(
                brand,
                Some(&D2D_RECT_F {
                    left: snap(q.x),
                    top: snap(q.y),
                    right: snap(q.at(1.)),
                    bottom: snap(q.y + q.h),
                }),
                1.,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        }
        let density = ui.density;
        self.text(HOME_TITLE, ui.title, [12, 4, 15][density], 0xfafaff, 1.);
        self.text(
            if v.status.is_empty() {
                HOME_TAGLINE
            } else {
                v.status
            },
            ui.subtitle,
            [11, 5, 16][density],
            0xe5e8f8,
            1.,
        );
        let b = v.layout.bar;
        let hot = v.hover == Some(Action::Open);
        self.fill(b, ui.open_radius, if hot { 0xa3caff } else { 0x87b6fa }, 1.);
        self.stroke(
            b,
            ui.open_radius,
            0xd2e7ff,
            if v.focus == Some(Action::Open) {
                0.86
            } else {
                0.19
            },
        );
        let (folder, label) = ui.open_content();
        self.home_symbol(folder, 0, 1.);
        self.text("打开文件", label, [6, 6, 19][density], 0x102750, 1.);
        let q = ui.divider;
        let b = ui.toggle;
        let y = q.y + q.h * 0.5;
        let active = v.hover == Some(Action::ToggleShortcuts);
        let focused = v.focus == Some(Action::ToggleShortcuts);
        let opacity = (ui.progress * 1.4).min(1.);
        let radius = [6., 7., 9.][density];
        self.fill(b, radius, 0x5779c8, if active { 0.23 } else { 0.1 });
        if focused {
            self.stroke(b, radius, 0xc4d4ff, 0.88);
        } else {
            self.stroke(b, radius, 0x7793d8, if active { 0.58 } else { 0.25 });
        }
        if opacity > 0. {
            let gap = [7., 10., 14.][density];
            self.line((q.x, y), (b.x - gap, y), 1., 0x5773ac, 0.62 * opacity);
            self.line(
                (b.at(1.) + gap, y),
                (q.at(1.), y),
                1.,
                0x5773ac,
                0.62 * opacity,
            );
        }
        let (label, [a, c, z]) = ui.toggle_content();
        let fg = if active || focused {
            0xf8faff
        } else {
            0xe0e7ff
        };
        self.text("快捷键", label, [11, 5, 16][density], fg, 1.);
        self.line(a, c, 1.15, fg, 0.88);
        self.line(c, z, 1.15, fg, 0.88);
        if ui.guide_clip.h <= 0. {
            return;
        }
        self.dc
            .PushAxisAlignedClip(&rect(ui.guide_clip), D2D1_ANTIALIAS_MODE_ALIASED);
        let (body, cap) = ([8, 10, 18][density], [13, 14, 20][density]);
        for (column, (heading, list)) in [("图片", PHOTO_SHORTCUTS), ("视频", VIDEO_SHORTCUTS)]
            .into_iter()
            .enumerate()
        {
            let g = ui.guides[column];
            self.fill(g, ui.card_radius, 0x264479, 0.28 * opacity);
            self.stroke(g, ui.card_radius, 0x5478ce, 0.45 * opacity);
            let (badge, head, line) = ui.card_heading(column);
            self.home_symbol(badge, column + 1, opacity);
            self.text(heading, head, [9, 9, 17][density], 0xf0f2fb, opacity);
            self.line(
                (line.x, line.y),
                (line.at(1.), line.y),
                1.,
                0x5879c7,
                0.38 * opacity,
            );
            for (row, (name, keys)) in list.into_iter().enumerate() {
                let (label, caps) = ui.guide_row(column, row, keys);
                self.text(name, label, body, 0xe0e5f6, opacity);
                for (key, box_) in caps {
                    self.fill(box_, [3., 4., 5.][density], 0xc4cdff, 0.16 * opacity);
                    self.text(key, box_, cap, 0xf5f6ff, opacity);
                }
            }
        }
        let common = ui.common_keys();
        for (i, (key, chip, label, label_box)) in common.into_iter().enumerate() {
            self.fill(chip, chip.h * 0.43, 0xc4d0ff, 0.17 * opacity);
            self.text(key, chip, cap, 0xf0f2ff, opacity);
            self.text(label, label_box, [21, 8, 10][density], 0xd3dbee, opacity);
            if let Some((_, next, _, _)) = common.get(i + 1) {
                let x = (label_box.at(1.) + next.x) * 0.5;
                let y = ui.footer.y + ui.footer.h * 0.5;
                let r = [3., 4., 5.][density];
                self.line((x, y - r), (x, y + r), 1., 0x6787cf, 0.61 * opacity);
            }
        }
        self.dc.PopAxisAlignedClip();
    }
    unsafe fn toast(&self, text: &str, bar: Box2) -> Result<()> {
        let words = text.encode_utf16().collect::<Vec<_>>();
        let layout = self
            .text_factory
            .CreateTextLayout(&words, &self.fonts[5], 4096., 90.)?;
        layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let mut size = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut size)?;
        let max_width = (self.w - 28.).max(28.);
        let content = size
            .widthIncludingTrailingWhitespace
            .ceil()
            .clamp(2., max_width - 26.);
        layout.SetMaxWidth(content)?;
        layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
        layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        layout.GetMetrics(&mut size)?;
        let b = toast_box(self.w, bar, content, size.height);
        layout.SetMaxHeight((b.h - 14.).max(1.))?;
        // Width shrink makes common short messages unobtrusive; longer
        // messages wrap at the same margins as the video control.
        self.fill(b, (b.h / 2.).min(14.), 0x181b22, 0.91);
        self.stroke(b, (b.h / 2.).min(14.), 0xffffff, 0.12);
        self.ink.SetColor(&color(0xffffff, 0.95));
        self.dc.DrawTextLayout(
            D2D_POINT_2F {
                x: b.x + 13.,
                y: b.y + (b.h - size.height.min(b.h - 14.)) / 2.,
            },
            &layout,
            &self.ink,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
        Ok(())
    }
    unsafe fn home_bitmap(&self, bytes: &'static [u8], budget: usize) -> Result<ID2D1Bitmap1> {
        // Only known embedded bytes, decoded lazily on the empty screen.
        let stream = SHCreateMemStream(Some(bytes)).ok_or_else(|| Error::from(E_OUTOFMEMORY))?;
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder =
            wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?;
        let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &decoder.GetFrame(0)?)?;
        let (mut w, mut h) = (0, 0);
        source.GetSize(&mut w, &mut h)?;
        let size = pixels(w, h, budget).ok_or_else(|| Error::from(E_INVALIDARG))?;
        let mut data = vec![0; size];
        source.CopyPixels(std::ptr::null(), w * 4, &mut data)?;
        self.dc.CreateBitmap(
            D2D_SIZE_U {
                width: w,
                height: h,
            },
            Some(data.as_ptr().cast()),
            w * 4,
            &props(D2D1_BITMAP_OPTIONS_NONE, D2D1_ALPHA_MODE_PREMULTIPLIED),
        )
    }
    pub unsafe fn draw(&mut self, v: View) -> Result<()> {
        if self.back.is_none() {
            return Ok(());
        }
        self.dc.BeginDraw();
        self.dc.Clear(Some(&color(0x090a0d, 1.)));
        let b = v.layout.bar;
        let mut src = None;
        let t = self.h * 0.5;
        if let (Some(photo), Some(dst)) = (&self.photo, v.image) {
            self.bitmap(photo, dst);
            src = Some((photo.clone(), dst));
        } else if let (Some(video), Some(movie)) = (&self.video, v.movie) {
            if movie.has_frame {
                let dst = self.fit(movie.aspect);
                self.bitmap(&video.map, dst);
                src = Some((video.map.clone(), dst));
            }
        }
        if src.is_none() {
            if v.status == "正在打开图片…" {
                self.text(
                    v.status,
                    Box2::new(0., t - 15., self.w, 30.),
                    5,
                    0xe6e8ed,
                    1.,
                );
            } else if let Some(home) = v.home {
                self.home(&v, home);
            } else {
                self.text(
                    "正在打开视频…",
                    Box2::new(0., t - 15., self.w, 30.),
                    5,
                    0xe6e8ed,
                    1.,
                );
            }
        } else if v.alpha > 0. {
            let (bmp, dst) = src.as_ref().unwrap();
            let blur = self.frosted(bmp, *dst, b, v.alpha);
            self.controls(&v, blur);
        }
        if !v.hint.is_empty() {
            let _ = self.toast(v.hint, b);
        } else if v.alpha > 0.
            && v.movie.is_some()
            && src.is_some()
            && (v.hover == Some(Action::EndMode) || v.focus == Some(Action::EndMode))
        {
            let _ = self.toast(v.end_mode.label(), b);
        }
        if let Err(e) = self.dc.EndDraw(None, None) {
            if self.glass_enabled {
                self.glass_enabled = false;
                self.glass = None;
                return self.draw(v);
            }
            return Err(e);
        }
        self.swap.Present(1, DXGI_PRESENT(0)).ok()
    }
}
