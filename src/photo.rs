// WIC work never runs in the UI apartment. Only owned pixels cross threads.
use crate::{model::*, win::*};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{channel, Receiver, Sender},
        Arc,
    },
    thread,
};
use windows::{
    core::*,
    Win32::{Foundation::*, Graphics::Imaging::*, System::Com::*},
};

pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}
type Decoded = std::result::Result<Arc<Frame>, String>;
pub enum Response {
    Current(usize, Decoded),
    Warm(usize, PathBuf, Arc<Frame>),
    Directory(usize, Vec<PathBuf>),
}
type Request = (usize, PathBuf);
pub struct Photos {
    pub rx: Receiver<Response>,
    current: Sender<Request>,
    neighbors: Sender<(usize, Vec<PathBuf>)>,
    scan: Sender<Request>,
    generation: Arc<AtomicUsize>,
    folder: Arc<AtomicUsize>,
    cache: Vec<(PathBuf, Arc<Frame>)>,
}
fn post(hwnd: usize) {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
            HWND(hwnd as _),
            READY,
            WPARAM(0),
            LPARAM(0),
        );
    }
}
impl Photos {
    pub fn new(h: HWND) -> Self {
        let hwnd = h.0 as usize;
        let (current, rx1) = channel::<Request>();
        let (neighbors, rx2) = channel::<(usize, Vec<PathBuf>)>();
        let (scan, rx3) = channel::<Request>();
        let (out, rx) = channel();
        let generation = Arc::new(AtomicUsize::new(0));
        let folder = Arc::new(AtomicUsize::new(0));
        let g = generation.clone();
        let tx = out.clone();
        thread::spawn(move || unsafe {
            let _com = Apartment::init(COINIT_MULTITHREADED);
            while let Ok((id, p)) = rx1.recv() {
                if id != g.load(Ordering::Acquire) {
                    continue;
                }
                let decoded = decode(&p, 192 * MIB).map(Arc::new);
                if id == g.load(Ordering::Acquire)
                    && tx.send(Response::Current(id, decoded)).is_ok()
                {
                    post(hwnd);
                }
            }
        });
        let g = generation.clone();
        let tx = out.clone();
        thread::spawn(move || unsafe {
            let _com = Apartment::init(COINIT_MULTITHREADED);
            while let Ok((id, paths)) = rx2.recv() {
                for p in paths {
                    if id != g.load(Ordering::Acquire) {
                        break;
                    }
                    if let Ok(f) = decode(&p, 24 * MIB) {
                        if id == g.load(Ordering::Acquire)
                            && tx.send(Response::Warm(id, p, Arc::new(f))).is_ok()
                        {
                            post(hwnd);
                        }
                    }
                }
            }
        });
        let g = folder.clone();
        thread::spawn(move || {
            while let Ok((id, p)) = rx3.recv() {
                if id != g.load(Ordering::Acquire) {
                    continue;
                }
                let (Some(dir), Some(k)) = (p.parent(), kind(&p)) else {
                    continue;
                };
                let Ok(rd) = std::fs::read_dir(dir) else {
                    continue;
                };
                let files = sorted_files(
                    rd.take_while(|_| id == g.load(Ordering::Acquire))
                        .flatten()
                        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
                        .map(|entry| entry.path()),
                    k,
                );
                if id == g.load(Ordering::Acquire)
                    && out.send(Response::Directory(id, files)).is_ok()
                {
                    post(hwnd);
                }
            }
        });
        Self {
            rx,
            current,
            neighbors,
            scan,
            generation,
            folder,
            cache: vec![],
        }
    }
    pub fn start(&mut self, id: usize, p: &Path, scan: bool) -> Option<Arc<Frame>> {
        self.generation.store(id, Ordering::Release);
        if scan {
            self.cache.clear();
            self.folder.store(id, Ordering::Release);
            let _ = self.scan.send((id, p.to_owned()));
        }
        if kind(p) == Some(Kind::Photo) {
            if let Some(pos) = self.cache.iter().position(|c| c.0 == p) {
                return Some(self.cache.remove(pos).1);
            }
            let _ = self.current.send((id, p.to_owned()));
        }
        None
    }
    pub fn prime(&mut self, id: usize, files: &[PathBuf], i: usize) {
        let mut paths = vec![];
        for d in [1, -1] {
            if let Some(j) = neighbor(i, files.len(), d) {
                if !paths.contains(&files[j]) {
                    paths.push(files[j].clone());
                }
            }
        }
        self.cache.retain(|c| paths.contains(&c.0));
        paths.retain(|p| !self.cache.iter().any(|c| &c.0 == p));
        if !paths.is_empty() {
            let _ = self.neighbors.send((id, paths));
        }
    }
    pub fn warm(&mut self, path: PathBuf, f: Arc<Frame>) {
        if self.cache.len() < 2 && !self.cache.iter().any(|c| c.0 == path) {
            self.cache.push((path, f));
        }
    }
}

unsafe fn decode(p: &Path, budget: usize) -> std::result::Result<Frame, String> {
    decode_wic(p, budget).map_err(|e| {
        if e.code() == E_OUTOFMEMORY {
            "图片分辨率超出当前安全预算".into()
        } else {
            format!(
                "无法读取图片，请检查文件或系统编解码器（{:08X}）",
                e.code().0
            )
        }
    })
}
unsafe fn decode_wic(p: &Path, budget: usize) -> Result<Frame> {
    let fac: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let decoder = fac.CreateDecoderFromFilename(
        &HSTRING::from(p),
        None,
        GENERIC_READ,
        WICDecodeMetadataCacheOnDemand,
    )?;
    let frame = decoder.GetFrame(0)?;
    let (mut width, mut height) = (0, 0);
    frame.GetSize(&mut width, &mut height)?;
    let size = pixels(width, height, budget).ok_or_else(|| Error::from(E_OUTOFMEMORY))?;
    let mut orientation = 1;
    if let Ok(reader) = frame.GetMetadataQueryReader() {
        for key in [
            w!("/app1/ifd/{ushort=274}"),
            w!("/ifd/{ushort=274}"),
            w!("/eXIf/{ushort=274}"),
        ] {
            let mut v = PROPVARIANT::default();
            if reader.GetMetadataByName(key, &mut v).is_ok() {
                if let Ok(n) = u16::try_from(&v) {
                    orientation = n;
                    break;
                }
            }
        }
    }
    let mut src: IWICBitmapSource = frame.cast()?;
    if (2..=8).contains(&orientation) {
        let options = match orientation {
            2 => WICBitmapTransformFlipHorizontal,
            3 => WICBitmapTransformRotate180,
            4 => WICBitmapTransformFlipVertical,
            5 => WICBitmapTransformOptions(
                WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0,
            ),
            6 => WICBitmapTransformRotate90,
            7 => WICBitmapTransformOptions(
                WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0,
            ),
            _ => WICBitmapTransformRotate270,
        };
        let rot = fac.CreateBitmapFlipRotator()?;
        rot.Initialize(&src, options)?;
        src = rot.cast()?;
        src.GetSize(&mut width, &mut height)?;
    }
    let bgra = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &src)?;
    let mut data = Vec::new();
    data.try_reserve_exact(size)
        .map_err(|_| Error::from(E_OUTOFMEMORY))?;
    data.resize(size, 0);
    bgra.CopyPixels(std::ptr::null(), width * 4, &mut data)?;
    Ok(Frame {
        width,
        height,
        data,
    })
}
