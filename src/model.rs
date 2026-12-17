use std::cmp::Ordering;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Photo,
    Movie,
}
pub fn kind(path: &Path) -> Option<Kind> {
    use Kind::*;
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" | "jfif" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "heic"
        | "heif" | "avif" => Some(Photo),
        "mp4" | "m4v" | "mov" | "mkv" | "avi" | "webm" | "wmv" | "mpg" | "mpeg" => Some(Movie),
        _ => None,
    }
}
// Consecutive ASCII digits sort by magnitude, without parsing unbounded ints.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    while !a.is_empty() && !b.is_empty() {
        if a[0].is_ascii_digit() && b[0].is_ascii_digit() {
            let n = a.iter().take_while(|x| x.is_ascii_digit()).count();
            let m = b.iter().take_while(|x| x.is_ascii_digit()).count();
            let aa = &a[..n];
            let bb = &b[..m];
            let aa = &aa[aa.iter().take_while(|x| **x == b'0').count()..];
            let bb = &bb[bb.iter().take_while(|x| **x == b'0').count()..];
            let c = aa
                .len()
                .cmp(&bb.len())
                .then_with(|| aa.cmp(bb))
                .then(n.cmp(&m));
            if !c.is_eq() {
                return c;
            }
            a = &a[n..];
            b = &b[m..];
        } else {
            let c = a[0].to_ascii_lowercase().cmp(&b[0].to_ascii_lowercase());
            if !c.is_eq() {
                return c;
            }
            a = &a[1..];
            b = &b[1..];
        }
    }
    a.len().cmp(&b.len())
}
pub fn sorted_files(paths: impl Iterator<Item = PathBuf>, k: Kind) -> Vec<PathBuf> {
    let mut files: Vec<_> = paths.filter(|p| kind(p) == Some(k)).collect();
    files.sort_unstable_by(|a, b| {
        natural(
            &a.file_name().unwrap().to_string_lossy(),
            &b.file_name().unwrap().to_string_lossy(),
        )
        .then_with(|| a.cmp(b))
    });
    files
}
pub fn neighbor(index: usize, len: usize, d: i32) -> Option<usize> {
    if len < 2 || index >= len {
        return None;
    }
    Some(if d < 0 {
        (index + len - 1) % len
    } else {
        (index + 1) % len
    })
}
pub const MIB: usize = 1 << 20;
pub fn pixels(w: u32, h: u32, budget: usize) -> Option<usize> {
    let bytes = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    (w > 0 && h > 0 && w <= 16384 && h <= 16384 && bytes <= budget).then_some(bytes)
}
pub fn clock(t: f64) -> String {
    let secs = if t.is_finite() { t.max(0.0) as u64 } else { 0 };
    if secs < 3600 {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    } else {
        format!("{}:{:02}:{:02}", secs / 3600, (secs / 60) % 60, secs % 60)
    }
}
// This queues the user's latest position, not their playback state.
// Media Foundation can seek asynchronously while playing or paused.
#[derive(Debug, Default)]
pub struct Scrub {
    pub target: Option<f64>,
    pub released: bool,
    queued_at: Option<u64>,
    submitted_at: Option<u64>,
    last_dispatch: Option<u64>,
    engine_seeked: bool,
    was_busy: bool,
}
#[derive(Debug, PartialEq)]
pub enum Seek {
    Submit(f64),
    Settled,
    ReleasePreview,
    Blocked,
}
impl Scrub {
    pub fn change(&mut self, target: f64, released: bool) {
        if self.released || self.target.is_none() {
            self.submitted_at = None;
            self.queued_at = None;
            self.engine_seeked = false;
            self.was_busy = false;
        }
        self.target = Some(target);
        self.released = released;
    }
    pub fn seeked(&mut self) {
        if self.submitted_at.is_some() {
            self.engine_seeked = true;
        }
    }
    pub fn cancel(&mut self) {
        let last = self.last_dispatch;
        *self = Self {
            last_dispatch: last,
            ..Self::default()
        };
    }
    pub fn step(&mut self, now: u64, engine_busy: bool, actual: f64) -> Option<Seek> {
        let target = self.target?;
        if !self.released {
            return None;
        }
        let queued = *self.queued_at.get_or_insert(now);
        let Some(sent) = self.submitted_at else {
            if now.saturating_sub(queued) > 600 {
                self.cancel();
                return Some(Seek::Blocked);
            }
            // If an earlier IMediaEngine seek is still in flight, keep only
            // the newest target. Try the newest once after a bounded grace.
            if (engine_busy && now.saturating_sub(queued) < 175)
                || self
                    .last_dispatch
                    .is_some_and(|t| now.saturating_sub(t) < 65)
            {
                return None;
            }
            self.submitted_at = Some(now);
            self.last_dispatch = Some(now);
            return Some(Seek::Submit(target));
        };
        self.was_busy |= engine_busy;
        let elapsed = now.saturating_sub(sent);
        let quiet = !engine_busy
            && elapsed >= 65
            && (self.engine_seeked || self.was_busy || (actual - target).abs() <= 0.20);
        if quiet {
            self.cancel();
            Some(Seek::Settled)
        } else if elapsed >= 850 {
            // The command was accepted by the engine; don't call it failed
            // solely because the engine clock or event was late. Drop the
            // speculative position and keep rendering the actual engine state.
            self.cancel();
            Some(Seek::ReleasePreview)
        } else {
            None
        }
    }
}

// One best-effort draw after SetCurrentTime when no new tick was emitted.
// This is deliberately independent of whether the engine is playing.
#[derive(Default)]
pub struct RefreshFrame {
    preferred_at: Option<u64>,
    until: u64,
}
impl RefreshFrame {
    pub fn arm(&mut self, now: u64) {
        self.preferred_at = Some(now + 80);
        self.until = now + 650;
    }
    pub fn ready(&mut self, now: u64) {
        self.preferred_at = Some(now);
        self.until = now + 650;
    }
    pub fn wanted(&mut self, now: u64, busy: bool) -> bool {
        if now > self.until {
            self.preferred_at = None;
            return false;
        }
        !busy && self.preferred_at.is_some_and(|t| now >= t)
    }
    pub fn complete(&mut self) {
        self.preferred_at = None;
    }
    pub fn polling(&self, now: u64) -> bool {
        self.preferred_at.is_some() && now <= self.until
    }
}
pub const RATES: [f64; 6] = [0.5, 0.75, 1., 1.25, 1.5, 2.];
pub const NORMAL_RATE: usize = 2;
pub fn step_rate(index: usize, up: bool, cycle: bool) -> usize {
    if up {
        if cycle {
            const PLAYBACK_CYCLE: [usize; 6] = [2, 3, 4, 5, 0, 1];
            let i = PLAYBACK_CYCLE
                .iter()
                .position(|&i| i == index)
                .unwrap_or_default();
            PLAYBACK_CYCLE[(i + 1) % PLAYBACK_CYCLE.len()]
        } else {
            (index + 1).min(RATES.len() - 1)
        }
    } else {
        index.saturating_sub(1)
    }
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndMode {
    #[default]
    Stop,
    Loop,
    Next,
}
impl EndMode {
    pub fn next(self) -> Self {
        match self {
            Self::Stop => Self::Loop,
            Self::Loop => Self::Next,
            Self::Next => Self::Stop,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Stop => "播完停止",
            Self::Loop => "单片循环",
            Self::Next => "自动下一部",
        }
    }
    pub fn after_end(self, index: usize, len: usize) -> EndDecision {
        match self {
            Self::Loop => EndDecision::Restart,
            Self::Next => index
                .checked_add(1)
                .filter(|n| *n < len)
                .map(EndDecision::Advance)
                .unwrap_or(EndDecision::Stop),
            _ => EndDecision::Stop,
        }
    }
}
// Keep Next's outlined play shape, but allow extra width for the second
// pause stroke. Align both bars to whole device pixels so they stay equally
// visible, with a real background column between them at any DPI.
pub const END_STOP_GLYPH: (f32, f32) = (14.7, 12.);
pub const END_STOP_TRIANGLE: [(f32, f32); 3] = [(0., 0.), (8.3, 6.), (0., 12.)];
pub const END_STOP_HOLE: [(f32, f32); 3] = [(1.06, 2.06), (6.53, 6.), (1.06, 9.94)];
pub fn end_stop_geometry(button: Box2, dpi: f32) -> ((f32, f32), [Box2; 2]) {
    let (w, h) = END_STOP_GLYPH;
    let snap = |v: f32| (v * dpi).round();
    let x = snap(button.x + (button.w - w) / 2.);
    let y = snap(button.y + (button.h - h) / 2.);
    let first = x + snap(10.2);
    let thick = snap(1.2).max(1.);
    let gap = snap(1.65).max(2.);
    let make = |px| Box2::new(px / dpi, y / dpi, thick / dpi, snap(h) / dpi);
    ((x / dpi, y / dpi), [make(first), make(first + thick + gap)])
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum EndDecision {
    Stop,
    Restart,
    Advance(usize),
}
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Box2 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Box2 {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn has(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
    pub fn at(self, t: f32) -> f32 {
        self.x + t.clamp(0., 1.) * self.w
    }
    pub fn frac(self, x: f32) -> f64 {
        ((x - self.x) / self.w).clamp(0., 1.) as f64
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    ToggleShortcuts,
    Prev,
    Next,
    Play,
    Rate,
    Mute,
    Volume,
    Seek,
    Minus,
    Plus,
    Fit,
    Full,
    EndMode,
}
// Only the empty state uses these hints. Actual media key routing remains
// independent; Open's hit target and its drawing share the same geometry.
pub type Shortcut = (&'static str, &'static [&'static str]);
pub const PHOTO_SHORTCUTS: [Shortcut; 5] = [
    ("上一张", &["A", "W", "←"]),
    ("下一张", &["D", "S", "→"]),
    ("缩小 / 放大", &["Q", "E", "滚轮"]),
    ("适应窗口", &["0"]),
    ("平移放大的图片", &["左键拖动"]),
];
pub const VIDEO_SHORTCUTS: [Shortcut; 5] = [
    ("上一部 / 下一部", &["W", "S"]),
    ("后退 / 快进 5 秒", &["A", "D", "←", "→"]),
    ("降低 / 提高音量", &["Q", "E", "↓", "↑"]),
    ("播放 / 暂停", &["空格"]),
    ("切换倍速", &["F"]),
];
pub const HOME_TITLE: &str = "Lumiv";
pub const HOME_TAGLINE: &str = "极简、极轻、极速的图片与视频查看器";
pub const COMMON_SHORTCUTS: [(&str, &str); 4] = [
    ("F11", "全屏"),
    ("Esc", "退出全屏"),
    ("Tab", "切换控件"),
    ("Enter", "确认"),
];
/// A finite, reversible home-only transition; coordinates use the most
/// recently drawn progress for both painting and input.
#[derive(Default)]
pub struct HomeReveal {
    pub progress: f32,
    expanded: bool,
    from: f32,
    start_ms: u64,
    duration_ms: u64,
}
impl HomeReveal {
    pub fn toggle(&mut self, now: u64, animate: bool) {
        self.expanded = !self.expanded;
        if !animate {
            self.finish();
            return;
        }
        self.from = self.progress;
        self.start_ms = now;
        self.duration_ms = (180. * (self.destination() - self.from).abs()).ceil() as u64;
    }
    fn destination(&self) -> f32 {
        if self.expanded {
            1.
        } else {
            0.
        }
    }
    pub fn active(&self) -> bool {
        self.duration_ms != 0
    }
    pub fn finish(&mut self) {
        self.progress = self.destination();
        self.duration_ms = 0;
    }
    pub fn tick(&mut self, now: u64) -> bool {
        if !self.active() {
            return false;
        }
        let last = self.progress;
        let elapsed = now.saturating_sub(self.start_ms);
        if elapsed >= self.duration_ms {
            self.finish();
        } else {
            let t = elapsed as f32 / self.duration_ms as f32;
            // Cubic ease-out, with the new motion starting from the last
            // visible frame even when toggled repeatedly mid-transition.
            self.progress = self.from + (self.destination() - self.from) * (1. - (1. - t).powi(3));
        }
        self.progress != last
    }
}
pub struct HomeLayout {
    pub mark: Box2,
    pub title: Box2,
    pub subtitle: Box2,
    pub open: Box2,
    pub divider: Box2,
    pub toggle: Box2,
    pub guide_clip: Box2,
    pub progress: f32,
    pub guides: [Box2; 2],
    pub footer: Box2,
    pub density: usize, // 0 = compact, 1 = medium, 2 = reference
    pub heading_h: f32,
    pub row_h: f32,
    pub key_h: f32,
    pub open_radius: f32,
    pub card_radius: f32,
    pub inner_x: f32,
    pub card_top: f32,
}
impl HomeLayout {
    pub fn new(w: f32, h: f32, progress: f32) -> Self {
        let progress = progress.clamp(0., 1.);
        let density = if w >= 760. && h >= 560. {
            2
        } else if w >= 570. && h >= 414. {
            1
        } else {
            0
        };
        let (
            mark,
            logo_gap,
            title,
            sub,
            open_gap,
            open_h,
            open_w,
            divider_gap,
            divider_h,
            card_gap,
            card_top,
            heading_h,
            row_h,
            card_bottom,
            key_h,
            footer_gap,
            footer_h,
            col_gap,
            inner_x,
            open_radius,
            card_radius,
        ) = [
            (
                37., -1., 26., 19., 5., 30., 130., 5., 21., 2., 3., 14., 13., 4., 11.5, 6., 15.,
                10., 9., 13., 9.,
            ),
            (
                77., -4., 38., 23., 11., 40., 182., 15., 20., 8., 6., 24., 20., 7., 15., 17., 22.,
                17., 18., 19., 13.,
            ),
            (
                102., -7., 50., 24., 16., 48., 214., 23., 24., 11., 10., 30., 25., 10., 19., 28.,
                28., 22., 28., 23., 16.,
            ),
        ][density];
        let guide_h = card_top + heading_h + 5. * row_h + card_bottom;
        let body = mark + logo_gap + title + sub + open_gap + open_h;
        let whole = body + divider_gap + divider_h + card_gap + guide_h + footer_gap + footer_h;
        let expanded_top = ((h - whole) * if density == 2 { 0.26 } else { 0.3 }).max(0.);
        let center_top = ((h - body) * 0.5).max(0.);
        let top = center_top + (expanded_top - center_top) * progress;
        let c = w / 2.;
        let mark_box = Box2::new(c - mark / 2., top, mark, mark);
        let title_box = Box2::new(0., top + mark + logo_gap, w, title);
        let subtitle = Box2::new(16., title_box.y + title, w - 32., sub);
        let open = Box2::new(c - open_w / 2., subtitle.y + sub + open_gap, open_w, open_h);
        let both = (w - [30., 44., 72.][density]).min([480., 570., 636.][density]);
        let divider = Box2::new(
            c - both * 0.5 + [2., 8., 18.][density],
            open.y + open.h + divider_gap,
            both - 2. * [2., 8., 18.][density],
            divider_h,
        );
        let cols = (both - col_gap) / 2.;
        let y = divider.y + divider.h + card_gap;
        let toggle_w = [78., 89., 101.][density];
        let toggle = Box2::new(c - toggle_w / 2., divider.y, toggle_w, divider.h);
        let footer = Box2::new(10., y + guide_h + footer_gap, w - 20., footer_h);
        // The panels always remain below the moving toggle. Clip and fade in
        // place, instead of scaling small text or overlapping the brand.
        let guide_clip = Box2::new(
            0.,
            y - 1.,
            w,
            ((footer.y + footer.h + 1. - y) * progress).min((h - y + 1.).max(0.)),
        );
        Self {
            mark: mark_box,
            title: title_box,
            subtitle,
            open,
            divider,
            toggle,
            guide_clip,
            progress,
            guides: [
                Box2::new(c - both / 2., y, cols, guide_h),
                Box2::new(c + col_gap / 2., y, cols, guide_h),
            ],
            footer,
            density,
            heading_h,
            row_h,
            key_h,
            open_radius,
            card_radius,
            inner_x,
            card_top,
        }
    }
    pub fn toggle_content(&self) -> (Box2, [(f32, f32); 3]) {
        let b = self.toggle;
        let text = [38., 44., 49.][self.density];
        let icon = [8., 9., 10.][self.density];
        let left = b.at(0.5) - (text + icon + 5.) * 0.5;
        let x = left + text + 5.;
        let y = b.y + b.h * 0.5;
        let dy = 2.4 * (1. - 2. * self.progress);
        (
            Box2::new(left, b.y, text, b.h),
            [(x, y - dy), (x + icon * 0.5, y + dy), (x + icon, y - dy)],
        )
    }
    pub fn backdrop_split(&self) -> Option<(f32, f32)> {
        // Keep the rim below information on short windows. Stretch the
        // plain sky; compress only the lower color sweep into the bottom.
        [Some((0.67, 0.88)), Some((0.67, 0.775)), None][self.density]
    }
    pub fn open_content(&self) -> (Box2, Box2) {
        let b = self.open;
        let (icon, gap, text) = [(15., 7., 59.), (19., 10., 64.), (22., 12., 75.)][self.density];
        let x = b.at(0.5) - (icon + gap + text) * 0.5;
        (
            Box2::new(x, b.y + (b.h - icon) * 0.5, icon, icon),
            Box2::new(x + icon + gap, b.y, text, b.h),
        )
    }
    pub fn card_heading(&self, column: usize) -> (Box2, Box2, Box2) {
        let g = self.guides[column];
        let x = g.x + self.inner_x;
        let y = g.y + self.card_top;
        let icon = [11., 16., 21.][self.density];
        let gap = [5., 9., 12.][self.density];
        let width = g.w - 2. * self.inner_x;
        (
            Box2::new(x, y + (self.heading_h - icon) * 0.5, icon, icon),
            Box2::new(x + icon + gap, y, width - icon - gap, self.heading_h),
            Box2::new(x, y + self.heading_h - 0.5, width, 1.),
        )
    }
    pub fn key_width(&self, key: &str) -> f32 {
        let ems: f32 = key
            .chars()
            .map(|c| {
                if c.is_ascii() {
                    0.62
                } else if ('←'..='↓').contains(&c) {
                    0.96
                } else {
                    1.
                }
            })
            .sum();
        (ems * [10., 11., 13.][self.density] + [6., 7., 10.][self.density])
            .ceil()
            .max([15., 19., 24.][self.density])
    }
    pub fn guide_row(
        &self,
        column: usize,
        row: usize,
        keys: &'static [&'static str],
    ) -> (Box2, Vec<(&'static str, Box2)>) {
        let g = self.guides[column];
        let y = g.y + self.card_top + self.heading_h + row as f32 * self.row_h;
        let left = g.x + self.inner_x;
        let mut right = g.at(1.) - self.inner_x;
        let mut caps = Vec::with_capacity(keys.len());
        for &key in keys.iter().rev() {
            let width = self.key_width(key);
            right -= width;
            caps.push((
                key,
                Box2::new(right, y + (self.row_h - self.key_h) / 2., width, self.key_h),
            ));
            right -= [2., 4., 5.][self.density];
        }
        caps.reverse();
        (Box2::new(left, y, right - left - 4., self.row_h), caps)
    }
    pub fn common_keys(&self) -> [(&'static str, Box2, &'static str, Box2); 4] {
        let pair_gap = [4., 6., 8.][self.density];
        let group_gap = [10., 19., 24.][self.density];
        let kw = |key: &str| self.key_width(key) + [4., 8., 12.][self.density];
        let lw = |label: &str| label.chars().count() as f32 * [10.5, 12., 13.][self.density] + 2.;
        let width = COMMON_SHORTCUTS
            .iter()
            .map(|(key, label)| kw(key) + pair_gap + lw(label))
            .sum::<f32>()
            + 3. * group_gap;
        let mut x = self.footer.at(0.5) - width * 0.5;
        let y = self.footer.y;
        let h = self.footer.h;
        let chip_h = [12., 16., 20.][self.density];
        COMMON_SHORTCUTS.map(|(key, label)| {
            let chip = Box2::new(x, y + (h - chip_h) * 0.5, kw(key), chip_h);
            let text = Box2::new(chip.at(1.) + pair_gap, y, lw(label), h);
            x = text.at(1.) + group_gap;
            (key, chip, label, text)
        })
    }
}
// App group contains real taskbar pixels at conventional Windows scales.
pub const SHELL_ICON_SIZES: [i32; 13] = [16, 20, 24, 28, 30, 32, 36, 40, 42, 48, 60, 64, 72];
pub fn shell_icon_size(dpi: u32) -> i32 {
    // Stable, bounded selection also bounds the number of cached HICONs.
    let target = (dpi.clamp(72, 288) as i32 + 2) / 4;
    *SHELL_ICON_SIZES
        .iter()
        .min_by_key(|&&n| (n - target).abs())
        .unwrap()
}

pub struct Layout {
    pub bar: Box2,
    pub buttons: Vec<(Action, Box2)>,
}
impl Layout {
    pub fn for_home(home: &HomeLayout) -> Self {
        Self {
            bar: home.open,
            buttons: vec![
                (Action::Open, home.open),
                (Action::ToggleShortcuts, home.toggle),
            ],
        }
    }
    pub fn new(k: Option<Kind>, w: f32, h: f32) -> Self {
        use Action::*;
        let mut buttons = vec![];
        let Some(k) = k else {
            return Self::for_home(&HomeLayout::new(w, h, 0.));
        };
        let width = match k {
            Kind::Photo => 294.,
            Kind::Movie => 588f32.min(w - 28.),
        };
        let height = if k == Kind::Movie { 92. } else { 52. };
        let bar = Box2::new(((w - width) / 2.).round(), h - height - 24., width, height);
        let (c, t) = (w / 2., bar.y);
        match k {
            Kind::Photo => {
                let mut x = bar.x + 8.;
                for (a, size) in [
                    (Prev, 38.),
                    (Next, 38.),
                    (Minus, 38.),
                    (Fit, 88.),
                    (Plus, 38.),
                    (Full, 38.),
                ] {
                    buttons.push((a, Box2::new(x, t + 6., size, 40.)));
                    x += size
                }
            }
            Kind::Movie => {
                for (a, x, size) in [
                    (Mute, bar.x + 10., 38.),
                    (Prev, c - 70., 42.),
                    (Play, c - 26., 52.),
                    (Next, c + 28., 42.),
                    (Rate, bar.x + width - 108., 58.),
                    (Full, bar.x + width - 50., 40.),
                ] {
                    buttons.push((a, Box2::new(x, t + 6., size, 44.)))
                }
                buttons.push((
                    Action::EndMode,
                    Box2::new(bar.x + width - 46., t + 52., 36., 33.),
                ));
                buttons.push((Seek, Box2::new(bar.x + 75., t + 55., width - 194., 26.)));
            }
        }
        Self { bar, buttons }
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.buttons
            .iter()
            .find_map(|(a, b)| b.has(x, y).then_some(*a))
    }
    pub fn bounds(&self, action: Action) -> Option<Box2> {
        self.buttons
            .iter()
            .find_map(|&(a, b)| (a == action).then_some(b))
    }
    pub fn volume_rail(&self) -> Option<Box2> {
        let mute = self.bounds(Action::Mute)?;
        let prev = self.bounds(Action::Prev)?;
        let start = mute.x + mute.w;
        let end = (prev.x - 7.).min(start + 100.);
        (end - start >= 30.).then_some(Box2::new(start, mute.y, end - start, mute.h))
    }
    pub fn volume_open(
        &self,
        x: f32,
        y: f32,
        focus: Option<Action>,
        pressed: Option<Action>,
        already_open: bool,
    ) -> bool {
        self.volume_rail().is_some_and(|r| {
            (already_open && r.has(x, y))
                || self.hit(x, y) == Some(Action::Mute)
                || focus == Some(Action::Mute)
                || pressed == Some(Action::Volume)
        })
    }
    pub fn focus_step(&self, current: Option<Action>, backward: bool) -> Option<Action> {
        let items = self
            .buttons
            .iter()
            .map(|(a, _)| *a)
            .filter(|a| *a != Action::Seek)
            .collect::<Vec<_>>();
        if current.is_none() {
            return items
                .get(if backward {
                    items.len().saturating_sub(1)
                } else {
                    0
                })
                .copied();
        }
        let from = items.iter().position(|a| Some(*a) == current);
        match from {
            None => items.first().copied(),
            Some(i) if backward => i.checked_sub(1).and_then(|j| items.get(j).copied()),
            Some(i) => items.get(i + 1).copied(),
        }
    }
    pub fn track(&self) -> Box2 {
        self.buttons
            .iter()
            .find(|(a, _)| *a == Action::Seek)
            .map(|x| x.1)
            .unwrap_or_default()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_kind() {
        let files = [
            "X10.JPG",
            "x3.Mp4",
            "X1.raw",
            "x2.png",
            "x3.gif",
            "X100.webp",
        ]
        .map(PathBuf::from);
        let photos = sorted_files(files.into_iter(), Kind::Photo);
        assert_eq!(
            photos,
            ["x2.png", "x3.gif", "X10.JPG", "X100.webp"].map(PathBuf::from)
        );
    }
    #[test]
    fn neighboring() {
        assert_eq!(neighbor(0, 1, 1), None);
        assert_eq!(neighbor(0, 0, -1), None);
        assert_eq!(neighbor(0, 5, -1), Some(4));
        assert_eq!(neighbor(4, 5, 1), Some(0))
    }
    #[test]
    fn memory() {
        assert_eq!(pixels(4096, 4096, 64 * MIB), Some(64 * MIB));
        assert_eq!(pixels(0, 1, MIB), None);
        assert_eq!(pixels(u32::MAX, u32::MAX, MIB), None);
        assert_eq!(pixels(10_000, 10_000, 128 * MIB), None);
    }
    #[test]
    fn dragging_coalesces_latest_position_on_release() {
        let mut seek = Scrub::default();
        for i in 0..300 {
            seek.change(i as f64, false);
            assert_eq!(seek.step(i, false, 0.), None);
        }
        seek.change(299., true);
        assert_eq!(seek.step(300, false, 0.), Some(Seek::Submit(299.)));
        seek.seeked();
        assert_eq!(seek.step(301, false, 301.25), None);
        assert_eq!(seek.step(365, false, 301.25), Some(Seek::Settled));
        assert_eq!(seek.target, None);
    }
    #[test]
    fn precise_command_receipt_does_not_require_a_rendered_frame() {
        let mut s = Scrub::default();
        s.change(12., true);
        assert_eq!(s.step(0, false, 1.), Some(Seek::Submit(12.)));
        s.seeked();
        assert_eq!(s.step(200, false, 11.5), Some(Seek::Settled));
    }
    #[test]
    fn duration() {
        assert_eq!(clock(f64::NAN), "00:00");
        assert_eq!(clock(3782.), "1:03:02");
    }
    #[test]
    fn control_targets() {
        for w in [400., 512., 1000.] {
            for k in [None, Some(Kind::Photo), Some(Kind::Movie)] {
                let ui = Layout::new(k, w, 350.);
                for (a, r) in &ui.buttons {
                    assert_eq!(ui.hit(r.at(0.5), r.y + r.h / 2.), Some(*a));
                    assert!(r.x >= 0. && r.y >= 0. && r.at(1.) <= w && r.y + r.h <= 350.);
                }
            }
        }
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;
    #[test]
    fn nonresponsive_engine_clears_preview_without_a_false_failure() {
        let mut s = Scrub::default();
        s.change(12., true);
        assert_eq!(s.step(0, false, 1.), Some(Seek::Submit(12.)));
        assert_eq!(s.step(849, true, 1.), None);
        assert_eq!(s.step(850, true, 1.), Some(Seek::ReleasePreview));
        assert_eq!(s.target, None);
        s.change(0., true);
        assert_eq!(s.step(1000, true, 1.), None);
        assert_eq!(s.step(1175, true, 1.), Some(Seek::Submit(0.)));
    }
    #[test]
    fn rapid_seek_supersedes_destination_without_waiting_for_old_frames() {
        let mut s = Scrub::default();
        s.change(10., true);
        assert_eq!(s.step(0, false, 0.), Some(Seek::Submit(10.)));
        s.change(4., true);
        s.seeked();
        assert_eq!(s.step(40, false, 10.), None);
        assert_eq!(s.step(65, false, 10.), Some(Seek::Submit(4.)));
        assert_eq!(s.step(70, true, 10.), None);
        assert_eq!(s.step(130, false, 4.), Some(Seek::Settled));
    }
    #[test]
    fn drag_outside_track_clamps() {
        let l = Layout::new(Some(Kind::Movie), 600., 440.);
        assert_eq!(l.track().frac(-10.), 0.);
        assert_eq!(l.track().frac(1000.), 1.);
    }
}

// Media Foundation MF_MEDIA_ENGINE_READY_HAVE_FUTURE_DATA (3). Metadata
// alone does not guarantee the decoder or video output can play.
pub fn ready_to_start(state: u16) -> bool {
    state >= 3
}
pub fn pack_media_error(reason: u32, hr: u32) -> u64 {
    u64::from(reason) << 32 | u64::from(hr)
}
pub fn media_error_message(packet: u64) -> String {
    let r = match packet >> 32 {
        1 => "媒体加载已取消",
        2 => "无法读取媒体来源",
        3 => "媒体解码失败",
        4 => "不支持媒体容器或编码",
        5 => "无法播放加密媒体",
        _ => "媒体播放失败",
    };
    format!("MF {} / {:08X} · {r}", packet >> 32, packet as u32)
}
#[cfg(test)]
mod movie_open_tests {
    use super::*;
    #[test]
    fn metadata_does_not_start_playback() {
        for state in 0..=2 {
            assert!(!ready_to_start(state));
        }
        assert!(ready_to_start(3));
        assert!(ready_to_start(4));
    }
    #[test]
    fn async_error_keeps_stage_and_full_hresult() {
        let reason = 4;
        let hr = 0xC00D5212;
        assert_eq!(
            media_error_message(pack_media_error(reason, hr)),
            "MF 4 / C00D5212 · 不支持媒体容器或编码"
        );
        assert_eq!(
            media_error_message(pack_media_error(3, 0)),
            "MF 3 / 00000000 · 媒体解码失败"
        );
    }
}

#[cfg(test)]
mod playback_tests {
    use super::*;
    #[test]
    fn paused_no_forward_tick_gets_bounded_refresh() {
        let mut f = RefreshFrame::default();
        f.arm(100);
        assert!(!f.wanted(120, false));
        assert!(!f.wanted(180, true));
        f.ready(250);
        assert!(f.wanted(250, false));
        f.complete();
        assert!(!f.polling(251));
    }
    #[test]
    fn real_seeked_rearms_refresh_even_after_an_older_frame_was_shown() {
        let mut f = RefreshFrame::default();
        f.arm(100);
        f.complete();
        assert!(!f.polling(150));
        f.ready(170);
        assert!(f.wanted(170, false));
    }
    #[test]
    fn rejected_paused_frames_stop_polling_and_next_request_still_works() {
        let mut f = RefreshFrame::default();
        f.arm(100);
        assert!(!f.polling(751));
        assert!(!f.wanted(751, true));
        f.arm(800);
        assert!(f.wanted(880, false));
        f.complete();
        assert!(!f.wanted(881, false));
    }
    #[test]
    fn end_choices_exclusive_and_do_not_wrap() {
        assert_eq!(EndMode::default().after_end(0, 3), EndDecision::Stop);
        assert_eq!(EndMode::Loop.after_end(0, 3), EndDecision::Restart);
        assert_eq!(EndMode::Next.after_end(1, 3), EndDecision::Advance(2));
        assert_eq!(EndMode::Next.after_end(2, 3), EndDecision::Stop);
        assert_eq!(EndMode::Next.after_end(0, 1), EndDecision::Stop);
    }
    #[test]
    fn rates_are_bounded_and_mouse_cycles() {
        assert_eq!(RATES[NORMAL_RATE], 1.);
        assert_eq!(step_rate(NORMAL_RATE, true, false), 3);
        assert_eq!(step_rate(5, true, true), 0);
        assert_eq!(step_rate(5, true, false), 5);
        assert_eq!(step_rate(0, false, false), 0);
    }
    #[test]
    fn video_end_mode_cycles_and_does_not_overlap_or_leak_to_photos() {
        assert_eq!(EndMode::Stop.next(), EndMode::Loop);
        assert_eq!(EndMode::Loop.next(), EndMode::Next);
        assert_eq!(EndMode::Next.next(), EndMode::Stop);
        for w in [400., 424., 440., 512., 720., 1280.] {
            for h in [252., 300., 720.] {
                let ui = Layout::new(Some(Kind::Movie), w, h);
                let mode = ui.bounds(Action::EndMode).unwrap();
                let top = ui.bounds(Action::Full).unwrap();
                let timeline = ui.track();
                let duration_right = timeline.x + timeline.w + 70.;
                assert!(mode.y > top.y + top.h);
                assert!(mode.x > duration_right);
                assert!(timeline.w >= 170.);
                let rail = ui.volume_rail().unwrap();
                assert!(rail.y + rail.h < mode.y);
                assert_eq!(
                    ui.hit(mode.at(0.5), mode.y + mode.h / 2.),
                    Some(Action::EndMode)
                );
                assert_eq!(
                    ui.focus_step(Some(Action::Full), false),
                    Some(Action::EndMode)
                );
                assert_eq!(ui.focus_step(Some(Action::EndMode), false), None);
                assert!(Layout::new(Some(Kind::Photo), w, h)
                    .bounds(Action::EndMode)
                    .is_none());
                assert!(Layout::new(None, w, h).bounds(Action::EndMode).is_none());
            }
        }
    }
    #[test]
    fn start_guide_fits_with_a_shared_hit_target() {
        for (w, h) in [
            (400., 252.),
            (419., 260.),
            (421.3, 260.5),
            (424., 252.),
            (570., 414.),
            (748., 555.),
            (760., 560.),
            (1034., 650.),
            (1552., 975.),
        ] {
            let home = HomeLayout::new(w, h, 1.);
            let ui = Layout::for_home(&home);
            assert!(
                home.mark.y >= 0. && home.footer.y + home.footer.h <= h,
                "{w}×{h}: {:?}",
                home.footer
            );
            assert!(home.subtitle.y >= home.title.y + home.title.h);
            assert!(home.open.y > home.subtitle.y + home.subtitle.h);
            assert!(home.divider.y > home.open.y + home.open.h);
            assert!(home.open_content().1.w >= 58.);
            for &part in &[home.open_content().0, home.open_content().1] {
                assert!(
                    home.open.has(part.x, part.y) && home.open.has(part.at(1.), part.y + part.h)
                );
            }
            for (col, (guide, list)) in home
                .guides
                .into_iter()
                .zip([PHOTO_SHORTCUTS, VIDEO_SHORTCUTS])
                .enumerate()
            {
                assert!(guide.x >= 0. && guide.at(1.) <= w);
                assert!(guide.y > home.divider.y + home.divider.h);
                assert!(guide.y + guide.h <= home.footer.y);
                assert_eq!(ui.hit(guide.at(0.5), guide.y + guide.h / 2.), None);
                let (badge, head, line) = home.card_heading(col);
                assert!(badge.at(1.) < head.x && head.at(1.) <= line.at(1.) + 0.01);
                for (row, (name, keys)) in list.into_iter().enumerate() {
                    let (label, caps) = home.guide_row(col, row, keys);
                    let name_w = name
                        .chars()
                        .map(|c| {
                            if c.is_ascii() {
                                5.
                            } else {
                                [11.5, 13., 14.][home.density]
                            }
                        })
                        .sum::<f32>();
                    assert!(
                        label.w >= name_w,
                        "{w}×{h}, {col}/{row}: {} < {name_w}",
                        label.w
                    );
                    assert!(
                        (caps.last().unwrap().1.at(1.) - (guide.at(1.) - home.inner_x)).abs()
                            < 0.002
                    );
                    assert!(caps
                        .iter()
                        .all(|(_, b)| b.x > label.at(1.) && b.y + b.h <= guide.y + guide.h));
                    assert!(caps.windows(2).all(|p| p[0].1.at(1.) < p[1].1.x));
                    assert_eq!(caps.iter().map(|(key, _)| *key).collect::<Vec<_>>(), keys);
                }
            }
            let common = home.common_keys();
            assert!(common[0].1.x >= home.footer.x && common[3].3.at(1.) <= home.footer.at(1.));
            assert!(common.windows(2).all(|pair| pair[0].3.at(1.) < pair[1].1.x));
            assert_eq!(
                ui.hit(home.open.at(0.5), home.open.y + home.open.h / 2.),
                Some(Action::Open)
            );
            assert_eq!(ui.bar, home.open);
        }
    }
    #[test]
    fn home_shortcuts_animate_reversibly_or_skip_for_reduced_motion() {
        let mut a = HomeReveal::default();
        assert_eq!(a.progress, 0.);
        assert!(!a.active());
        a.toggle(100, true);
        assert!(a.active());
        assert!(a.tick(140));
        let visible = a.progress;
        assert!(visible > 0. && visible < 1.);
        a.toggle(141, true);
        assert_eq!(a.progress, visible);
        assert!(!a.tick(141));
        assert!(a.tick(164));
        assert!(a.progress < visible);
        a.toggle(165, true);
        assert!(a.tick(345));
        assert_eq!(a.progress, 1.);
        assert!(!a.active());
        assert!(!a.tick(999));
        a.toggle(1111, false);
        assert_eq!(a.progress, 0.);
        assert!(!a.active());
        a.toggle(1222, true);
        a.toggle(1222, true);
        assert!(!a.active());
    }
    #[test]
    fn home_fold_geometry_and_focus_match_at_every_animation_frame() {
        for w in [400., 419.5, 424., 570., 760., 1034.] {
            for h in [252., 294., 414., 560., 650., 975.] {
                let mut last_y = h;
                for step in 0..=100 {
                    let progress = step as f32 / 100.;
                    let home = HomeLayout::new(w, h, progress);
                    let ui = Layout::for_home(&home);
                    assert!(home.mark.y <= last_y + 0.0001);
                    last_y = home.mark.y;
                    assert!(home.toggle.y > home.open.y + home.open.h);
                    assert!(home.toggle.y + home.toggle.h < h);
                    assert!(home.guide_clip.y > home.toggle.y + home.toggle.h);
                    if home.guide_clip.h > 0. {
                        assert!(home.guide_clip.y + home.guide_clip.h <= h + 0.0001);
                    }
                    let (text, arrow) = home.toggle_content();
                    assert!(
                        home.toggle.has(text.x, text.y)
                            && home.toggle.has(text.at(1.), text.y + text.h)
                    );
                    assert!(arrow.into_iter().all(|(x, y)| home.toggle.has(x, y)));
                    assert_eq!(
                        ui.hit(home.toggle.at(0.5), home.toggle.y + home.toggle.h * 0.5),
                        Some(Action::ToggleShortcuts)
                    );
                    assert_eq!(
                        ui.focus_step(Some(Action::Open), false),
                        Some(Action::ToggleShortcuts)
                    );
                    assert_eq!(
                        ui.focus_step(Some(Action::ToggleShortcuts), true),
                        Some(Action::Open)
                    );
                    if step == 0 {
                        assert_eq!(home.guide_clip.h, 0.);
                        assert!((home.mark.y + home.open.y + home.open.h - h).abs() < 0.0001);
                    }
                    if step == 100 {
                        assert!(home.footer.y + home.footer.h <= h);
                        assert!(
                            home.guide_clip.y + home.guide_clip.h
                                >= home.footer.y + home.footer.h - 1e-4
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn stop_play_pause_mark_has_equal_pixel_bars_at_fractional_phases() {
        let b = Layout::new(Some(Kind::Movie), 424., 252.)
            .bounds(Action::EndMode)
            .unwrap();
        let (_, height) = END_STOP_GLYPH;
        let tip = END_STOP_TRIANGLE[1].0;
        assert!(END_STOP_HOLE.iter().all(|(x, y)| {
            *x > 0.
                && *x < tip
                && *y > (height / 2.) * *x / tip
                && *y < height - (height / 2.) * *x / tip
        }));
        for dpi in [1., 1.25, 1.5, 1.75, 2., 2.25, 2.5, 3., 3.5, 4.] {
            for i in 0..16 {
                let b = Box2::new(b.x + i as f32 / 16., b.y + i as f32 / 16., b.w, b.h);
                let ((tx, ty), [p, q]) = end_stop_geometry(b, dpi);
                assert_eq!(p.w, q.w);
                assert!((p.w * dpi).round() >= 1.);
                assert!(((q.x - p.at(1.)) * dpi).round() >= 2.);
                assert!(p.x - (tx + tip) > 1.);
                assert!(b.has(tx, ty) && b.has(q.at(1.), q.y + q.h));
                for v in [p.x, q.x, p.y, p.w, p.h] {
                    assert!((v * dpi - (v * dpi).round()).abs() < 0.001_f32);
                }
            }
        }
    }
    #[test]
    fn taskbar_native_frames_at_standard_scales() {
        assert_eq!(
            [96, 120, 144, 168, 192, 240, 288].map(shell_icon_size),
            [24, 30, 36, 42, 48, 60, 72]
        );
        assert!((16..=72).contains(&shell_icon_size(u32::MAX)));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKey {
    Volume(i32),
    Seek(i32),
    Item(i32),
    Rate,
    RateStep(bool),
    Zoom(bool),
}
pub fn media_key(vk: u16, video: bool, ctrl: bool) -> Option<MediaKey> {
    use MediaKey::*;
    // Win32 VK_*; ASCII codes coincide with the letter VK codes.
    match vk {
        0x21 => Some(Item(-1)),
        0x22 => Some(Item(1)), // PgUp, PgDn
        0x25 if ctrl || !video => Some(Item(-1)),
        0x27 if ctrl || !video => Some(Item(1)),
        _ if ctrl => None,
        0x41 if !video => Some(Item(-1)),    // A
        0x44 if !video => Some(Item(1)),     // D
        0x51 if !video => Some(Zoom(false)), // Q
        0x45 if !video => Some(Zoom(true)),  // E
        0x57 => Some(Item(-1)),
        0x53 => Some(Item(1)),                    // W, S
        0x25 | 0x41 if video => Some(Seek(-5)),   // Left, A
        0x27 | 0x44 if video => Some(Seek(5)),    // Right, D
        0x28 | 0x51 if video => Some(Volume(-1)), // Down, Q
        0x26 | 0x45 if video => Some(Volume(1)),  // Up, E
        0x46 if video => Some(Rate),              // F
        0xdb if video => Some(RateStep(false)),
        0xdd if video => Some(RateStep(true)),
        _ => None,
    }
}
#[cfg(test)]
mod shortcut_tests {
    use super::*;
    #[test]
    fn exact_user_rate_cycle() {
        let mut idx = NORMAL_RATE;
        let mut cycle = vec![RATES[idx]];
        for _ in 0..6 {
            idx = step_rate(idx, true, true);
            cycle.push(RATES[idx]);
        }
        assert_eq!(cycle, vec![1., 1.25, 1.5, 2., 0.5, 0.75, 1.]);
    }
    #[test]
    fn modal_free_media_shortcut_dispatch() {
        use MediaKey::*;
        for (letter, key, action) in [
            (b'Q', 0x28, Volume(-1)),
            (b'E', 0x26, Volume(1)),
            (b'A', 0x25, Seek(-5)),
            (b'D', 0x27, Seek(5)),
        ] {
            assert_eq!(media_key(u16::from(letter), true, false), Some(action));
            assert_eq!(media_key(key, true, false), Some(action));
            assert_eq!(media_key(u16::from(letter), true, true), None);
        }
        assert_eq!(media_key(b'W' as u16, false, false), Some(Item(-1)));
        assert_eq!(media_key(b'S' as u16, true, false), Some(Item(1)));
        assert_eq!(media_key(0x27, true, true), Some(Item(1)));
        assert_eq!(media_key(0x27, false, false), Some(Item(1)));
        assert_eq!(media_key(b'F' as u16, true, false), Some(Rate));
        assert_eq!(media_key(0x7a, true, false), None); // F11 is not a media shortcut
    }
}

// Toast fits its measured content rather than a fixed banner. Bounds in DIPs.
pub fn toast_box(w: f32, bar: Box2, text_w: f32, text_h: f32) -> Box2 {
    let width = (text_w.ceil() + 26.).clamp(28., (w - 28.).max(28.));
    let height = (text_h.ceil() + 14.).clamp(30., 90.);
    Box2::new(
        (w - width) / 2.,
        (bar.y - height - 9.).max(8.),
        width,
        height,
    )
}
#[cfg(test)]
mod toast_tests {
    use super::*;
    #[test]
    fn short_and_long_hints_fit_above_controls() {
        let bar = Box2::new(14., 150., 372., 90.);
        let short = toast_box(400., bar, 52., 18.);
        let long = toast_box(400., bar, 2000., 70.);
        assert_eq!(short.w, 78.);
        assert_eq!(short.y + short.h, bar.y - 9.);
        assert_eq!(long.w, 372.);
        assert_eq!(long.y + long.h, bar.y - 9.);
    }
}

pub fn ime_media_key(vk: u32) -> bool {
    matches!(vk, 0x41 | 0x44 | 0x45 | 0x46 | 0x51 | 0x53 | 0x57)
}
#[cfg(test)]
mod ime_tests {
    #[test]
    fn only_known_latin_media_bindings_are_recovered() {
        use super::ime_media_key;
        assert!([b'A', b'D', b'E', b'F', b'Q', b'S', b'W']
            .iter()
            .all(|&b| ime_media_key(b.into())));
        assert!(![0, 0x73, 0x10, 0x11, 0x12, 0x58, 0xe5, 0x30]
            .iter()
            .any(|&v| ime_media_key(v)));
    }
}

// Replay can temporarily still report the previous EOF after Play/Seek(0).
// Consume it only once; no duplicate restart can extend that stale phase.
#[derive(Default)]
pub struct EndLatch {
    consumed: bool,
    replay_deadline: Option<u64>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum EndPoll {
    None,
    Reached,
    ReplayStalled,
}
impl EndLatch {
    pub fn restarting(&mut self, now: u64) {
        self.consumed = true;
        self.replay_deadline = Some(now + 850);
    }
    pub fn poll(&mut self, now: u64, ended: bool, playing: bool, seeking: bool) -> EndPoll {
        if !ended {
            self.consumed = false;
            self.replay_deadline = None;
            return EndPoll::None;
        }
        if let Some(limit) = self.replay_deadline {
            if now >= limit {
                self.replay_deadline = None;
                return EndPoll::ReplayStalled;
            }
            return EndPoll::None;
        }
        if playing && !seeking && !self.consumed {
            self.consumed = true;
            EndPoll::Reached
        } else {
            EndPoll::None
        }
    }
}

// Avoid showing a regressing PTS immediately after the actual seek has
// settled. This small visual-only filter has no role in seek/Play completion.
#[derive(Default)]
pub struct FrameOrder {
    until: u64,
    last: Option<i64>,
}
impl FrameOrder {
    pub fn begin(&mut self, now: u64) {
        self.until = now + 220;
        self.last = None;
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn accept(&self, now: u64, pts: i64) -> bool {
        now >= self.until || self.last.is_none_or(|last| pts >= last)
    }
    pub fn displayed(&mut self, now: u64, pts: i64) {
        if now < self.until {
            self.last = Some(pts);
        }
    }
}
#[cfg(test)]
mod restart_regressions {
    use super::*;
    #[test]
    fn stale_eof_does_not_replay_again_and_normal_later_end_is_handled() {
        let mut e = EndLatch::default();
        assert_eq!(e.poll(0, true, true, false), EndPoll::Reached);
        e.restarting(0);
        for now in [1, 16, 17, 99, 400] {
            assert_eq!(e.poll(now, true, true, false), EndPoll::None);
        }
        assert_eq!(e.poll(401, false, true, false), EndPoll::None);
        assert_eq!(e.poll(1000, true, true, false), EndPoll::Reached);
    }
    #[test]
    fn stuck_restart_is_releaseable_and_does_not_loop_load() {
        let mut e = EndLatch::default();
        e.restarting(0);
        assert_eq!(e.poll(850, true, true, false), EndPoll::ReplayStalled);
        assert_eq!(e.poll(851, true, true, false), EndPoll::None);
        assert_eq!(e.poll(852, false, true, false), EndPoll::None);
        assert_eq!(e.poll(900, true, true, true), EndPoll::None);
        assert_eq!(e.poll(901, true, true, false), EndPoll::Reached);
    }
    #[test]
    fn visual_frame_order_expires_and_accepts_a_new_reverse_seek() {
        let mut f = FrameOrder::default();
        f.begin(0);
        f.displayed(12, 550);
        assert!(!f.accept(100, 510));
        assert!(f.accept(221, 510));
        f.reset();
        f.begin(301);
        assert!(f.accept(310, 50));
    }
}

pub fn volume_track(rail: Box2) -> Box2 {
    Box2::new(rail.x + 8., rail.y + rail.h / 2. - 10., rail.w - 16., 20.)
}
#[cfg(test)]
mod volume_and_photo_tests {
    use super::*;
    #[test]
    fn volume_bridge_narrow_wide_and_focus() {
        for width in [400., 500., 700., 1000.] {
            let ui = Layout::new(Some(Kind::Movie), width, 480.);
            let speaker = ui.bounds(Action::Mute).unwrap();
            let vol = ui.volume_rail().unwrap();
            let y = vol.y + vol.h / 2.;
            assert_eq!(ui.focus_step(None, false), Some(Action::Mute));
            assert!(ui.volume_open(-10., -10., Some(Action::Mute), None, false));
            assert!(ui.volume_open(-10., -10., None, Some(Action::Volume), false));
            assert!(!ui.volume_open(-10., -10., None, None, false));
            assert!(ui.volume_open(speaker.x + speaker.w - 1., y, None, None, false));
            assert!(!ui.volume_open(vol.x + 1., y, None, None, false));
            assert!(ui.volume_open(vol.x + 1., y, None, None, true));
            assert!(ui.volume_open(vol.x + vol.w - 1., y, None, None, true));
            let track = volume_track(vol);
            assert_eq!(track.frac(track.x - 15.), 0.);
            assert_eq!(track.frac(track.x + track.w + 15.), 1.);
            assert!(vol.x + vol.w < ui.bounds(Action::Prev).unwrap().x);
            assert!(vol.y + vol.h < ui.track().y);
        }
    }
    #[test]
    fn photo_switch_and_zoom_are_contextual() {
        for (key, photo, video) in [
            (b'Q', MediaKey::Zoom(false), MediaKey::Volume(-1)),
            (b'E', MediaKey::Zoom(true), MediaKey::Volume(1)),
            (b'A', MediaKey::Item(-1), MediaKey::Seek(-5)),
            (b'D', MediaKey::Item(1), MediaKey::Seek(5)),
            (b'W', MediaKey::Item(-1), MediaKey::Item(-1)),
            (b'S', MediaKey::Item(1), MediaKey::Item(1)),
        ] {
            assert_eq!(media_key(key.into(), false, false), Some(photo));
            assert_eq!(media_key(key.into(), true, false), Some(video));
        }
    }
}

// Deliberately register only ordinary formats we offer to Windows users.
pub const PHOTO_EXTS: &[&str] = &[
    ".jpg", ".jpeg", ".png", ".bmp", ".gif", ".webp", ".tif", ".tiff",
];
pub const MOVIE_EXTS: &[&str] = &[
    ".mp4", ".m4v", ".mov", ".mkv", ".avi", ".wmv", ".webm", ".mpg", ".mpeg",
];
pub const PHOTO_PROGID: &str = "LumivViewer.Image";
pub const MOVIE_PROGID: &str = "LumivViewer.Video";
pub const PHOTO_ICON: u32 = 101;
pub const MOVIE_ICON: u32 = 102;
pub fn open_command(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}
pub fn document_icon(exe: &str, id: u32) -> String {
    format!("\"{exe}\",-{id}")
}
#[cfg(test)]
mod assoc_tests {
    use super::*;
    #[test]
    fn associations_match_kind_and_stable_icon_ids() {
        for (exts, kind_) in [(PHOTO_EXTS, Kind::Photo), (MOVIE_EXTS, Kind::Movie)] {
            for ext in exts {
                assert_eq!(kind(Path::new(&format!("file{ext}"))), Some(kind_));
            }
        }
        assert_eq!(
            document_icon("D:\\照片 #2\\Lumiv.exe", PHOTO_ICON),
            "\"D:\\照片 #2\\Lumiv.exe\",-101"
        );
        assert!(document_icon("Lumiv.exe", MOVIE_ICON).ends_with(",-102"));
        assert_eq!(
            open_command("D:\\Portable files\\Lumiv.exe"),
            "\"D:\\Portable files\\Lumiv.exe\" \"%1\""
        );
    }
}
