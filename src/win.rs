use windows::{core::*, Win32::System::Com::*};
pub const READY: u32 = 0x8100;
pub const MEDIA: u32 = 0x8101;
pub const MEDIA_ERROR: u32 = 0x8102;
pub struct Apartment;
impl Apartment {
    pub unsafe fn init(mode: COINIT) -> Result<Self> {
        CoInitializeEx(None, mode).ok()?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

use crate::{icons, model::*, movie::*, photo::*, render::*};
use std::{
    cell::RefCell, ffi::OsString, mem::size_of, os::windows::ffi::OsStringExt, path::PathBuf,
    time::Instant,
};
use windows::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    Media::MediaFoundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::*,
        Input::{
            Ime::{ImmAssociateContext, ImmGetVirtualKey, HIMC},
            KeyboardAndMouse::*,
        },
        Shell::{Common::COMDLG_FILTERSPEC, *},
        WindowsAndMessaging::*,
    },
};

const WM_MOUSELEAVE: u32 = 0x02a3;
thread_local! {static EVENTS:RefCell<Vec<(u32,usize,isize)>>=const{RefCell::new(Vec::new())};}
// Win32 may synchronously reenter a window procedure. Do not alias App or
// hold any RefCell borrow across calls to Windows or media callbacks.
unsafe extern "system" fn wnd(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_GETICON if w.0 == ICON_SMALL2 as usize => {
            if let Some(icon) = icons::shell_small(hwnd, l.0 as u32) {
                return LRESULT(icon.0 as _);
            }
            return DefWindowProcW(hwnd, msg, w, l);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let _ = ValidateRect(hwnd, None);
        }
        WM_DESTROY => {
            icons::release(hwnd);
            PostQuitMessage(0);
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let r = *(l.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            icons::refresh(hwnd);
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(l.0 as *mut MINMAXINFO);
            let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
            mm.ptMinTrackSize = POINT {
                x: (440. * scale) as i32,
                y: (300. * scale) as i32,
            };
            return LRESULT(0);
        }
        WM_SIZE | WM_TIMER | WM_DROPFILES | READY | MEDIA | MEDIA_ERROR | WM_LBUTTONDOWN
        | WM_MOUSEMOVE | WM_LBUTTONUP | WM_MOUSELEAVE | WM_CAPTURECHANGED | WM_MOUSEWHEEL
        | WM_KEYDOWN | WM_KILLFOCUS | WM_SETTINGCHANGE | WM_CLOSE => (),
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    EVENTS.with(|q| {
        let mut events = q.borrow_mut();
        if matches!(msg, WM_SIZE | WM_TIMER | WM_PAINT | WM_MOUSEMOVE)
            && events.last().is_some_and(|e| e.0 == msg)
        {
            events.pop();
        }
        events.push((msg, w.0, l.0));
    });
    LRESULT(0)
}
unsafe fn choose(hwnd: HWND) -> Result<Option<PathBuf>> {
    let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    dlg.SetOptions(
        dlg.GetOptions()?
            | FOS_FORCEFILESYSTEM
            | FOS_FILEMUSTEXIST
            | FOS_DONTADDTORECENT
            | FOS_NOCHANGEDIR,
    )?;
    dlg.SetFileTypes(&[COMDLG_FILTERSPEC{pszName:w!("图片和视频"),pszSpec:w!("*.jpg;*.jpeg;*.jfif;*.png;*.gif;*.bmp;*.webp;*.tif;*.tiff;*.heic;*.heif;*.avif;*.mp4;*.m4v;*.mov;*.mkv;*.avi;*.webm;*.wmv;*.mpg;*.mpeg")}])?;
    if let Err(e) = dlg.Show(hwnd) {
        if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
            return Ok(None);
        }
        return Err(e);
    }
    let s = dlg.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
    let path = PathBuf::from(OsString::from_wide(s.as_wide()));
    CoTaskMemFree(Some(s.0.cast()));
    Ok(Some(path))
}
unsafe fn dropped(w: usize) -> PathBuf {
    let drop = HDROP(w as _);
    let len = DragQueryFileW(drop, 0, None) as usize;
    let mut s = vec![0; len + 1];
    let n = DragQueryFileW(drop, 0, Some(&mut s)) as usize;
    DragFinish(drop);
    PathBuf::from(OsString::from_wide(&s[..n]))
}
unsafe fn animate_client_area() -> bool {
    let mut setting = BOOL(0);
    SystemParametersInfoW(
        SPI_GETCLIENTAREAANIMATION,
        0,
        Some((&mut setting as *mut BOOL).cast()),
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    )
    .is_ok()
        && setting.as_bool()
}
fn pref_path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("Lumiv")
            .join("playback.txt"),
    )
}
fn read_end_pref() -> EndMode {
    use std::io::Read;
    let Some(f) = pref_path().and_then(|p| std::fs::File::open(p).ok()) else {
        return EndMode::Stop;
    };
    let mut s = String::new();
    if f.take(16).read_to_string(&mut s).is_err() {
        return EndMode::Stop;
    }
    match s.trim() {
        "loop" => EndMode::Loop,
        "next" => EndMode::Next,
        _ => EndMode::Stop,
    }
}
fn write_end_pref(mode: EndMode) -> std::io::Result<()> {
    if let Some(path) = pref_path() {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(
            path,
            match mode {
                EndMode::Stop => {
                    "stop
"
                }
                EndMode::Loop => {
                    "loop
"
                }
                EndMode::Next => {
                    "next
"
                }
            },
        )?;
    }
    Ok(())
}
struct App {
    hwnd: HWND,
    render: Render,
    photos: Photos,
    files: Vec<PathBuf>,
    index: usize,
    current: Option<Kind>,
    epoch: usize,
    photo_size: Option<(u32, u32)>,
    movie: Option<Movie>,
    mf_started: bool,
    muted: bool,
    rate: usize,
    volume: f64,
    end_mode: EndMode,
    status: String,
    hint: String,
    hint_until: u64,
    visible_until: u64,
    alpha: f32,
    mouse: (f32, f32),
    pressed: Option<Action>,
    focus: Option<Action>,
    home_reveal: HomeReveal,
    volume_open: bool,
    panning: bool,
    zoom: Option<f32>,
    offset: (f32, f32),
    full: Option<(WINDOWPLACEMENT, i32)>,
    clock: Instant,
    dirty: bool,
    minimized: bool,
    timer: u32,
    loaded_at: u64,
}
impl Drop for App {
    fn drop(&mut self) {
        self.movie = None;
        if self.mf_started {
            unsafe {
                let _ = MFShutdown();
            }
        }
    }
}
impl App {
    unsafe fn new(hwnd: HWND) -> Result<Self> {
        let render = Render::new(hwnd)?;
        let mut app = Self {
            hwnd,
            render,
            photos: Photos::new(hwnd),
            files: vec![],
            index: 0,
            current: None,
            epoch: 0,
            photo_size: None,
            movie: None,
            mf_started: false,
            muted: false,
            rate: NORMAL_RATE,
            volume: 1.,
            end_mode: read_end_pref(),
            status: String::new(),
            hint: String::new(),
            hint_until: 0,
            visible_until: 0,
            alpha: 1.,
            mouse: (-1., -1.),
            pressed: None,
            focus: None,
            home_reveal: HomeReveal::default(),
            volume_open: false,
            panning: false,
            zoom: None,
            offset: (0., 0.),
            full: None,
            clock: Instant::now(),
            dirty: true,
            minimized: false,
            timer: 0,
            loaded_at: 0,
        };
        app.resize()?;
        Ok(app)
    }
    fn now(&self) -> u64 {
        self.clock.elapsed().as_millis() as u64
    }
    fn reveal(&mut self) {
        self.visible_until = self.now() + 1800;
        if self.alpha != 1. {
            self.dirty = true;
            self.alpha = 1.;
        }
    }
    fn hint(&mut self, msg: &str) {
        self.hint = msg.into();
        self.hint_until = self.now() + 1800;
        self.dirty = true;
    }
    fn error(&mut self, msg: String) {
        self.movie = None;
        self.photo_size = None;
        self.status = msg;
        self.render.clear();
        self.dirty = true;
    }
    fn home_layout(&self) -> Option<HomeLayout> {
        (self.photo_size.is_none() && self.movie.is_none() && self.status != "正在打开图片…")
            .then(|| HomeLayout::new(self.render.w, self.render.h, self.home_reveal.progress))
    }
    fn layout_for(&self, home: Option<&HomeLayout>) -> Layout {
        if let Some(home) = home {
            Layout::for_home(home)
        } else if self.photo_size.is_some() || self.movie.is_some() {
            Layout::new(self.current, self.render.w, self.render.h)
        } else {
            // Do not focus or click invisible welcome controls while decoding.
            Layout {
                bar: Box2::default(),
                buttons: vec![],
            }
        }
    }
    fn layout(&self) -> Layout {
        self.layout_for(self.home_layout().as_ref())
    }
    unsafe fn resize(&mut self) -> Result<()> {
        let mut r = RECT::default();
        GetClientRect(self.hwnd, &mut r)?;
        if self.minimized {
            self.loaded_at = self.now();
        }
        self.minimized = r.right == 0 || r.bottom == 0 || IsIconic(self.hwnd).as_bool();
        if !self.minimized {
            let dpi = GetDpiForWindow(self.hwnd).max(96) as f32 / 96.;
            if (self.render.w * self.render.dpi).round() as i32 != r.right
                || (self.render.h * self.render.dpi).round() as i32 != r.bottom
                || dpi != self.render.dpi
            {
                self.render.resize(r.right as u32, r.bottom as u32, dpi)?;
                self.clamp_pan();
            }
            self.dirty = true;
        }
        Ok(())
    }
    unsafe fn fullscreen(&mut self) -> Result<()> {
        if let Some((p, style)) = self.full.take() {
            SetWindowLongW(self.hwnd, GWL_STYLE, style);
            SetWindowPlacement(self.hwnd, &p)?;
            SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            )?;
        } else {
            let mut p = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            GetWindowPlacement(self.hwnd, &mut p)?;
            let style = GetWindowLongW(self.hwnd, GWL_STYLE);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(
                MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                &mut info,
            )
            .as_bool()
            {
                return Ok(());
            }
            self.full = Some((p, style));
            let r = info.rcMonitor;
            SetWindowLongW(
                self.hwnd,
                GWL_STYLE,
                style & !(WS_OVERLAPPEDWINDOW.0 as i32),
            );
            SetWindowPos(
                self.hwnd,
                HWND_TOP,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_FRAMECHANGED,
            )?;
        }
        self.resize()
    }
    unsafe fn open(&mut self, p: PathBuf, scan: bool) {
        if self.epoch == 0 {
            // Only the initial caption is tinted; returning to media uses the
            // same native Windows caption appearance as before.
            let color = DWMWA_COLOR_DEFAULT;
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_CAPTION_COLOR,
                (&color as *const u32).cast(),
                4,
            );
        }
        self.epoch += 1;
        self.home_reveal = HomeReveal::default();
        // Adjacent photo: retain the last frame until the incoming bitmap is ready.
        // Never flash the empty home screen between shots.
        if scan || self.photo_size.is_none() || kind(&p) != Some(Kind::Photo) {
            self.render.clear();
            self.photo_size = None;
            self.zoom = None;
            self.offset = (0., 0.);
        }
        self.movie = None;
        self.pressed = None;
        self.focus = None;
        self.volume_open = false;
        self.panning = false;
        let _ = ReleaseCapture();
        self.reveal();
        self.hint.clear();
        self.dirty = true;
        self.loaded_at = self.now();
        let p = std::path::absolute(&p).unwrap_or(p);
        let title = format!(
            "{}  ·  Lumiv",
            p.file_name().unwrap_or_default().to_string_lossy()
        );
        let _ = SetWindowTextW(self.hwnd, &HSTRING::from(title));
        if scan {
            self.files = vec![p.clone()];
            self.index = 0;
        }
        self.current = kind(&p);
        let cached = self.photos.start(self.epoch, &p, scan);
        match self.current {
            None => self.error("不支持此文件类型，请选择图片或视频".into()),
            Some(Kind::Photo) => {
                self.status = "正在打开图片…".into();
                if let Some(frame) = cached {
                    self.display_image(&frame);
                }
            }
            Some(Kind::Movie) => {
                self.status.clear();
                if !self.mf_started {
                    self.mf_started = MFStartup(MF_VERSION, MFSTARTUP_FULL).is_ok();
                }
                if !self.mf_started {
                    self.error("无法启动 Windows 媒体功能".into());
                    return;
                }
                match Movie::open(
                    self.hwnd,
                    self.epoch,
                    &self.render.d,
                    &p,
                    self.muted,
                    self.volume,
                    self.rate,
                ) {
                    Ok(m) => self.movie = Some(m),
                    Err(e) => self.error(format!("{:08X} · {}失败", e.code.0, e.stage)),
                }
            }
        }
    }
    unsafe fn display_image(&mut self, f: &Frame) {
        if self.render.upload(f).is_err() {
            self.error("无法显示图片，请检查显存与分辨率".into());
            return;
        }
        self.zoom = None;
        self.offset = (0., 0.);
        self.photo_size = Some((f.width, f.height));
        self.status.clear();
        self.dirty = true;
        self.reveal();
        self.photos.prime(self.epoch, &self.files, self.index);
    }
    unsafe fn drain(&mut self) {
        while let Ok(r) = self.photos.rx.try_recv() {
            match r {
                Response::Directory(id, files) if id == self.epoch => {
                    if let Some(i) = files
                        .iter()
                        .position(|p| self.files.first() == Some(p))
                        .or_else(|| {
                            files.iter().position(|p| {
                                self.files.first().is_some_and(|entry| {
                                    p.to_string_lossy()
                                        .eq_ignore_ascii_case(&entry.to_string_lossy())
                                })
                            })
                        })
                    {
                        self.files = files;
                        self.index = i;
                        if self.photo_size.is_some() && self.status.is_empty() {
                            self.photos.prime(id, &self.files, i);
                        }
                    }
                }
                Response::Current(id, result) if id == self.epoch => match result {
                    Ok(f) => self.display_image(&f),
                    Err(msg) => self.error(msg),
                },
                Response::Warm(id, p, f) if id == self.epoch => self.photos.warm(p, f),
                _ => (),
            }
        }
    }
    fn scale(&self) -> f32 {
        if let Some(z) = self.zoom {
            return z;
        }
        let Some((w, h)) = self.photo_size else {
            return 1.;
        };
        (self.render.w / w as f32)
            .min(self.render.h / h as f32)
            .min(1. / self.render.dpi)
    }
    fn image(&self) -> Option<Box2> {
        let (w, h) = self.photo_size?;
        let z = self.scale();
        let (w, h) = (w as f32 * z, h as f32 * z);
        Some(Box2::new(
            (self.render.w - w) * 0.5 + self.offset.0,
            (self.render.h - h) * 0.5 + self.offset.1,
            w,
            h,
        ))
    }
    fn clamp_pan(&mut self) {
        if let Some(b) = self.image() {
            let x = ((b.w - self.render.w) / 2.).max(0.);
            let y = ((b.h - self.render.h) / 2.).max(0.);
            self.offset = (self.offset.0.clamp(-x, x), self.offset.1.clamp(-y, y));
        }
    }
    fn zoom_by(&mut self, factor: f32, x: f32, y: f32) {
        let Some(b) = self.image() else { return };
        let z = self.scale();
        let next = (z * factor).clamp(0.005 / self.render.dpi, 32. / self.render.dpi);
        let (x, y) = if b.has(x, y) {
            (x, y)
        } else {
            (self.render.w * 0.5, self.render.h * 0.5)
        };
        let ratio = next / z;
        self.offset = (
            (x - self.render.w / 2.) * (1. - ratio) + ratio * self.offset.0,
            (y - self.render.h / 2.) * (1. - ratio) + ratio * self.offset.1,
        );
        self.zoom = Some(next);
        self.clamp_pan();
        self.dirty = true;
    }
    fn control_hit(&self, x: f32, y: f32, ui: &Layout) -> Option<Action> {
        if let Some(r) = ui.volume_rail() {
            if self.volume_open && r.has(x, y) {
                return Some(Action::Volume);
            }
        }
        ui.hit(x, y)
    }
    unsafe fn change_rate(&mut self, idx: usize) {
        let Some(m) = &mut self.movie else { return };
        self.rate = idx;
        m.set_rate(idx);
        let actual = m.effective_rate;
        if m.ready && (actual - RATES[idx]).abs() > 0.001 {
            self.hint(&format!("此片暂用 {actual}×，已保留首选倍速"));
        }
        self.reveal();
        self.dirty = true;
    }
    unsafe fn set_volume(&mut self, next: f64, unmute: bool, hint: bool) -> Result<()> {
        let Some(m) = &mut self.movie else {
            return Ok(());
        };
        let next = (next.clamp(0., 1.) * 100.).round() / 100.;
        if self.volume != next {
            m.engine.SetVolume(next)?;
            self.volume = next;
        }
        if self.muted && unmute && next > 0. {
            m.engine.SetMuted(false)?;
            m.muted = false;
            self.muted = false;
        }
        if hint {
            self.hint(&format!("音量 {:.0}%", next * 100.));
        }
        self.reveal();
        self.dirty = true;
        Ok(())
    }
    unsafe fn change_volume(&mut self, amount: f64) -> Result<()> {
        self.set_volume(self.volume + amount, amount > 0., true)
    }
    unsafe fn action(&mut self, a: Action) -> Result<()> {
        use Action::*;
        self.reveal();
        self.dirty = true;
        match a {
            ToggleShortcuts if self.home_layout().is_some() => {
                self.home_reveal
                    .toggle(self.now(), animate_client_area() && !self.minimized);
                self.focus = Some(ToggleShortcuts);
            }
            Action::EndMode if self.movie.is_some() => {
                self.end_mode = self.end_mode.next();
                let msg = if write_end_pref(self.end_mode).is_err() {
                    format!("{}（仅本次生效）", self.end_mode.label())
                } else {
                    format!("播完后 · {}", self.end_mode.label())
                };
                self.hint(&msg);
            }
            Rate => self.change_rate(step_rate(self.rate, true, true)),
            Open => {
                let selected = choose(self.hwnd)?;
                self.loaded_at = self.now();
                if let Some(p) = selected {
                    self.open(p, true);
                }
            }
            Prev | Next => {
                if let Some(i) =
                    neighbor(self.index, self.files.len(), if a == Prev { -1 } else { 1 })
                {
                    self.index = i;
                    self.open(self.files[i].clone(), false);
                } else {
                    self.hint("当前目录没有其他同类文件");
                }
            }
            Plus | Minus => self.zoom_by(
                if a == Plus { 1.25 } else { 0.8 },
                self.render.w * 0.5,
                self.render.h * 0.5,
            ),
            Fit => {
                self.zoom = None;
                self.offset = (0., 0.);
            }
            Full => self.fullscreen()?,
            _ => {
                if let Some(m) = &mut self.movie {
                    match a {
                        Play => m.toggle()?,
                        Mute => {
                            m.engine.SetMuted(!m.muted)?;
                            m.muted = !m.muted;
                            self.muted = m.muted;
                        }
                        _ => (),
                    }
                }
            }
        }
        Ok(())
    }
    unsafe fn key(&mut self, k: VIRTUAL_KEY) -> Result<()> {
        use Action::*;
        let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
        if GetKeyState(VK_MENU.0 as i32) < 0 {
            return Ok(());
        }
        if k == VK_TAB && !ctrl {
            self.focus = self
                .layout()
                .focus_step(self.focus, GetKeyState(VK_SHIFT.0 as i32) < 0);
            self.reveal();
            self.dirty = true;
            return Ok(());
        }
        if !ctrl && matches!(k, VK_SPACE | VK_RETURN) {
            if let Some(a) = self.focus {
                return self.action(a);
            }
        }
        if let Some(command) = media_key(k.0, self.current == Some(Kind::Movie), ctrl) {
            match command {
                MediaKey::Volume(d) => self.change_volume(0.05 * f64::from(d))?,
                MediaKey::Seek(d) => {
                    if let Some(m) = &mut self.movie {
                        m.seek(m.time() + f64::from(d), true);
                    }
                    self.reveal();
                    self.dirty = true;
                }
                MediaKey::Item(d) => self.action(if d < 0 { Prev } else { Next })?,
                MediaKey::Zoom(inward) => self.action(if inward { Plus } else { Minus })?,
                MediaKey::Rate => self.action(Rate)?,
                MediaKey::RateStep(up) => self.change_rate(step_rate(self.rate, up, false)),
            }
            return Ok(());
        }
        match k {
            VK_O if ctrl => self.action(Open)?,
            VK_ESCAPE if self.full.is_some() => self.action(Full)?,
            VK_F11 => self.action(Full)?,
            VK_SPACE => self.action(if self.current.is_none() { Open } else { Play })?,
            VK_M => self.action(Mute)?,
            VK_0 | VK_NUMPAD0 => self.action(Fit)?,
            VK_ADD | VK_OEM_PLUS => self.action(Plus)?,
            VK_SUBTRACT | VK_OEM_MINUS => self.action(Minus)?,
            _ => (),
        }
        Ok(())
    }
    unsafe fn mouse(&mut self, msg: u32, l: isize, w: usize) -> Result<()> {
        use Action::*;
        let d = self.render.dpi;
        let (mut x, mut y) = ((l as i16) as f32 / d, ((l >> 16) as i16) as f32 / d);
        if msg == WM_MOUSEWHEEL {
            let mut pos = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            let _ = ScreenToClient(self.hwnd, &mut pos);
            x = pos.x as f32 / d;
            y = pos.y as f32 / d;
            self.zoom_by(1.2f32.powf((w >> 16) as i16 as f32 / 120.), x, y);
            self.reveal();
            return Ok(());
        }
        let ui = self.layout();
        let old = self.mouse;
        let old_hit = self.control_hit(old.0, old.1, &ui);
        let next = ui.volume_open(x, y, self.focus, self.pressed, self.volume_open);
        if self.volume_open != next {
            self.volume_open = next;
            self.dirty = true;
        }
        let hit = self.control_hit(x, y, &ui);
        if msg == WM_MOUSEMOVE && old.0 < 0. {
            let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            });
        }
        self.mouse = (x, y);
        if hit != old_hit {
            self.dirty = true;
        }
        self.reveal();
        if msg == WM_LBUTTONDOWN {
            self.focus = None;
            self.pressed = hit;
            self.panning = hit.is_none() && self.photo_size.is_some() && !ui.bar.has(x, y);
            if self.pressed.is_some() || self.panning {
                let _ = SetCapture(self.hwnd);
            } else if self.movie.is_some() && !ui.bar.has(x, y) {
                self.action(Play)?;
            }
        }
        if self.pressed == Some(Seek) {
            if let Some(m) = &mut self.movie {
                m.seek(m.duration() * ui.track().frac(x), msg == WM_LBUTTONUP);
                self.dirty = true;
            }
        }
        let mut volume_result = Ok(());
        if self.pressed == Some(Volume) {
            if let Some(rail) = ui.volume_rail() {
                // The capture is deliberately kept even when the pointer
                // leaves the reveal area; clamp outside the horizontal rail.
                volume_result = self.set_volume(volume_track(rail).frac(x), true, false);
            }
        }
        if self.panning && msg == WM_MOUSEMOVE {
            self.offset.0 += x - old.0;
            self.offset.1 += y - old.1;
            self.clamp_pan();
            self.dirty = true;
        }
        if msg == WM_LBUTTONUP {
            let done = self.pressed.take();
            self.panning = false;
            let _ = ReleaseCapture();
            if let Some(a) = done {
                if Some(a) == hit && !matches!(a, Seek | Volume) {
                    self.action(a)?;
                }
            }
        }
        volume_result
    }
    unsafe fn event(&mut self, msg: u32, w: usize, l: isize) -> Result<()> {
        match msg {
            WM_PAINT => self.dirty = true,
            WM_SIZE | WM_DPICHANGED => self.resize()?,
            WM_DROPFILES => self.open(dropped(w), true),
            WM_KEYDOWN => {
                if l & (1 << 30) == 0
                    || matches!(
                        VIRTUAL_KEY(w as u16),
                        VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_Q | VK_E | VK_ADD | VK_SUBTRACT
                    )
                {
                    self.key(VIRTUAL_KEY(w as u16))?;
                }
            }
            WM_LBUTTONUP | WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_MOUSEWHEEL => {
                self.mouse(msg, l, w)?
            }
            WM_KILLFOCUS => {
                self.focus = None;
                self.dirty = true;
            }
            WM_MOUSELEAVE => {
                self.mouse = (-1., -1.);
                self.dirty = true;
            }
            WM_SETTINGCHANGE if self.home_reveal.active() && !animate_client_area() => {
                self.home_reveal.finish();
                self.dirty = true;
            }
            WM_CAPTURECHANGED => {
                if self.pressed == Some(Action::Seek) {
                    if let Some(m) = &mut self.movie {
                        m.scrub.released = true;
                    }
                }
                self.pressed = None;
                self.panning = false;
            }
            READY => self.drain(),
            MEDIA_ERROR if w == self.epoch && self.movie.is_some() => {
                self.error(media_error_message(l as u64));
            }
            MEDIA if w == self.epoch => {
                let now = self.now();
                if let Some(m) = &mut self.movie {
                    let e = MF_MEDIA_ENGINE_EVENT(l as i32);
                    match e {
                        MF_MEDIA_ENGINE_EVENT_SEEKED => {
                            m.seeking_done(now);
                        }
                        _ => m.playback_event(e),
                    }
                    self.dirty = true;
                }
            }
            _ => (),
        }
        Ok(())
    }
    unsafe fn refresh(&mut self) -> Result<()> {
        let now = self.now();
        if let Some(m) = &mut self.movie {
            match m.activate_if_ready() {
                Ok(true) => self.reveal(),
                Ok(false) => (),
                Err(e) => self.error(format!("{:08X} · {}失败", e.code.0, e.stage)),
            }
        }
        if let Some(m) = &mut self.movie {
            match m.update(now) {
                Ok(changed) => self.dirty |= changed,
                Err(_) => {
                    self.hint("系统未能定位，播放状态不变");
                }
            }
        }
        if !self.minimized {
            if let Some(m) = &mut self.movie {
                match self.render.tick(m) {
                    Ok(true) => self.dirty = true,
                    Ok(false) => (),
                    Err(e) => self.error(format!("{:08X} · 无法输出视频帧", e.code().0)),
                }
            }
        }
        if let Some(m) = &mut self.movie {
            let end = m.poll_end();
            if end == EndPoll::ReplayStalled {
                m.playing = false;
                self.hint("暂未重新播放，可再按空格重试");
            } else if end == EndPoll::Reached {
                m.playing = false;
                match self.end_mode.after_end(self.index, self.files.len()) {
                    EndDecision::Stop => (),
                    EndDecision::Restart => {
                        if m.restart().is_err() {
                            self.hint("无法重新播放此视频");
                        }
                    }
                    EndDecision::Advance(i) => {
                        self.index = i;
                        self.open(self.files[i].clone(), false);
                    }
                }
                self.reveal();
                self.dirty = true;
            }
        }
        if self
            .movie
            .as_ref()
            .is_some_and(|m| !m.has_frame && now.saturating_sub(self.loaded_at) > 20000)
            && !self.minimized
        {
            self.error(
                if self.movie.as_ref().is_some_and(|m| m.ready) {
                    "首个视频画面超时（已读取媒体信息）"
                } else {
                    "媒体加载超时（尚未进入可播放状态）"
                }
                .into(),
            );
        }
        if !self.hint.is_empty() && now >= self.hint_until {
            self.hint.clear();
            self.dirty = true;
        }
        if self.home_reveal.active() {
            if self.minimized || self.home_layout().is_none() {
                self.home_reveal.finish();
            } else {
                self.dirty |= self.home_reveal.tick(now);
            }
        }
        let home = self.home_layout();
        let ui = self.layout_for(home.as_ref());
        let vol = ui.volume_open(
            self.mouse.0,
            self.mouse.1,
            self.focus,
            self.pressed,
            self.volume_open,
        );
        if self.volume_open != vol {
            self.volume_open = vol;
            self.dirty = true;
        }
        let always = self.pressed.is_some()
            || self.focus.is_some()
            || self.panning
            || ui.bar.has(self.mouse.0, self.mouse.1)
            || self.movie.as_ref().is_some_and(|m| !m.playing)
            || (self.movie.is_none() && self.photo_size.is_none());
        let a = if always {
            1.
        } else {
            1. - (now.saturating_sub(self.visible_until) as f32 / 180.).min(1.)
        };
        if self.alpha != a {
            self.alpha = a;
            self.dirty = true;
        }
        if self.dirty && !self.minimized {
            let v = View {
                layout: &ui,
                home: home.as_ref(),
                image: self.image(),
                movie: self.movie.as_ref(),
                hover: self.control_hit(self.mouse.0, self.mouse.1, &ui),
                end_mode: self.end_mode,
                focus: self.focus,
                volume_open: self.volume_open,
                volume: self.volume,
                alpha: self.alpha,
                zoom: self.scale() * self.render.dpi,
                full: self.full.is_some(),
                status: &self.status,
                hint: &self.hint,
            };
            self.render.draw(v)?;
            self.dirty = false;
        }
        let live = self.movie.as_ref().is_some_and(|m| {
            m.playing || m.scrub.target.is_some() || !m.has_frame || m.polling_frames(now)
        });
        let ms = if self.minimized {
            if live {
                200
            } else {
                0
            }
        } else if self.home_reveal.active() || live || (!always && a > 0. && a < 1.) {
            15
        } else if (!always && a > 0.) || !self.hint.is_empty() {
            80
        } else {
            0
        };
        if self.timer != ms {
            if self.timer != 0 {
                let _ = KillTimer(self.hwnd, 1);
            }
            if ms > 0 {
                SetTimer(self.hwnd, 1, ms, None);
            }
            self.timer = ms;
        }
        Ok(())
    }
}
unsafe fn start() -> Result<()> {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let _com = Apartment::init(COINIT_APARTMENTTHREADED)?;
    let inst = HINSTANCE(GetModuleHandleW(None)?.0);
    let cls = w!("Lumiv.Picture.Movie");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd),
        hInstance: inst,
        hIcon: LoadIconW(inst, PCWSTR(icons::TASKBAR as *const u16)).unwrap_or_default(),
        lpszClassName: cls,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 {
        return Err(Error::from_win32());
    }
    let mut area = RECT::default();
    SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        Some((&mut area as *mut RECT).cast()),
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    )?;
    let d = GetDpiForSystem() as f32 / 96.;
    let width = ((1024. * d) as i32).min((area.right - area.left) * 9 / 10);
    let height = ((660. * d) as i32).min((area.bottom - area.top) * 9 / 10);
    let hwnd = CreateWindowExW(
        WS_EX_ACCEPTFILES,
        cls,
        &HSTRING::from(HOME_TITLE),
        WS_OVERLAPPEDWINDOW,
        (area.left + area.right - width) / 2,
        (area.top + area.bottom - height) / 2,
        width,
        height,
        None,
        None,
        inst,
        None,
    )?;
    let _ = ImmAssociateContext(hwnd, HIMC::default());
    icons::refresh(hwnd);
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        (&TRUE as *const BOOL).cast(),
        4,
    );
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        (&DWMWCP_ROUND as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
        4,
    );
    // COLORREF (BGR) for the startup caption; older Windows simply ignores it.
    let home_caption: u32 = 0x2e1b15;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_CAPTION_COLOR,
        (&home_caption as *const u32).cast(),
        4,
    );
    let mut app = App::new(hwnd)?;
    if let Some(p) = std::env::args_os().nth(1) {
        app.open(p.into(), true)
    }
    let _ = ShowWindow(hwnd, SW_SHOW);
    app.refresh()?;
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
        // Some TSF IMEs still deliver VK_PROCESSKEY. Retrieve the original
        // allowed shortcut before TranslateMessage; don't tap any other HWND.
        let mut recovered_shortcut = false;
        if msg.hwnd == hwnd
            && msg.message == WM_KEYDOWN
            && msg.wParam.0 == VK_PROCESSKEY.0 as usize
            && GetKeyState(VK_CONTROL.0 as i32) >= 0
            && GetKeyState(VK_MENU.0 as i32) >= 0
        {
            let vk = ImmGetVirtualKey(hwnd);
            if ime_media_key(vk) {
                msg.wParam = WPARAM(vk as usize);
                recovered_shortcut = true;
            }
        }
        if !recovered_shortcut {
            let _ = TranslateMessage(&msg);
        }
        DispatchMessageW(&msg);
        let events = EVENTS.with(|q| std::mem::take(&mut *q.borrow_mut()));
        for (id, w, l) in events {
            if id == WM_CLOSE {
                drop(app);
                DestroyWindow(hwnd)?;
                return Ok(());
            }
            if let Err(e) = app.event(id, w, l) {
                if !app.render.can_draw() {
                    return Err(e);
                }
                app.hint(&format!("操作未完成（{:08X}）", e.code().0));
            }
        }
        app.refresh()?;
    }
    Ok(())
}
pub unsafe fn run() {
    if let Err(e) = start() {
        let _ = MessageBoxW(
            None,
            &HSTRING::from(format!(
                "无法初始化或继续呈现，请检查 Windows 图形和媒体组件。\n{:08X} · {}",
                e.code().0,
                e.message()
            )),
            w!("Lumiv"),
            MB_ICONERROR | MB_OK,
        );
    }
}
