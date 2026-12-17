use crate::{model::*, win::*};
use std::path::Path;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct3D11::*,
            Dxgi::{Common::*, IDXGISurface},
        },
        Media::MediaFoundation::*,
        System::Com::*,
        UI::WindowsAndMessaging::*,
    },
};

// Media Foundation calls back on its own threads. Never borrow window state here.
#[implement(IMFMediaEngineNotify)]
struct Notify {
    hwnd: usize,
    epoch: usize,
}
impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, p1: usize, p2: u32) -> Result<()> {
        unsafe {
            if event == MF_MEDIA_ENGINE_EVENT_NOTIFYSTABLESTATE.0 as u32 {
                let _ = windows::Win32::System::Threading::SetEvent(HANDLE(p1 as _));
            } else if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
                // Pass numerical diagnostics only, no file path or pointer.
                let info = pack_media_error(p1 as u32, p2);
                let _ = PostMessageW(
                    HWND(self.hwnd as _),
                    MEDIA_ERROR,
                    WPARAM(self.epoch),
                    LPARAM(info as isize),
                );
            } else if [
                MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA,
                MF_MEDIA_ENGINE_EVENT_LOADEDDATA,
                MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY,
                MF_MEDIA_ENGINE_EVENT_ENDED,
                MF_MEDIA_ENGINE_EVENT_PLAYING,
                MF_MEDIA_ENGINE_EVENT_RATECHANGE,
                MF_MEDIA_ENGINE_EVENT_SEEKED,
                MF_MEDIA_ENGINE_EVENT_CANPLAY,
            ]
            .iter()
            .any(|e| e.0 as u32 == event)
            {
                let _ = PostMessageW(
                    HWND(self.hwnd as _),
                    MEDIA,
                    WPARAM(self.epoch),
                    LPARAM(event as isize),
                );
            }
        }
        Ok(())
    }
}
pub struct Movie {
    pub engine: IMFMediaEngine,
    // Retain these until Shutdown, independently of the callback schedule.
    _manager: IMFDXGIDeviceManager,
    _source: IMFByteStream,
    pub scrub: Scrub,
    pub playing: bool,
    pub ready: bool,
    pub has_frame: bool,
    pub rate: usize,
    pub effective_rate: f64,
    rate_retry: u8,
    refresh_frame: RefreshFrame,
    now: u64,
    end_latch: EndLatch,
    replay_late: bool,
    frame_order: FrameOrder,
    transient_until: u64,
    pub muted: bool,
    pub aspect: f32,
}
impl Drop for Movie {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Shutdown();
        }
    }
}
pub struct OpenError {
    pub stage: &'static str,
    pub code: HRESULT,
}
fn stage<T>(result: Result<T>, stage: &'static str) -> std::result::Result<T, OpenError> {
    result.map_err(|e| OpenError {
        stage,
        code: e.code(),
    })
}

impl Movie {
    pub unsafe fn open(
        hwnd: HWND,
        epoch: usize,
        d: &ID3D11Device,
        p: &Path,
        muted: bool,
        volume: f64,
        rate: usize,
    ) -> std::result::Result<Self, OpenError> {
        let path = HSTRING::from(p);
        let file = stage(
            MFCreateFile(
                MF_ACCESSMODE_READ,
                MF_OPENMODE_FAIL_IF_NOT_EXIST,
                MF_FILEFLAGS_NONE,
                &path,
            ),
            "读取本地文件",
        )?;
        let (mut token, mut manager, mut attr) = (0, None, None);
        stage(
            MFCreateDXGIDeviceManager(&mut token, &mut manager),
            "初始化视频设备",
        )?;
        let manager = manager.ok_or(OpenError {
            stage: "初始化视频设备",
            code: E_POINTER,
        })?;
        stage(manager.ResetDevice(d, token), "绑定视频设备")?;
        stage(MFCreateAttributes(&mut attr, 3), "配置媒体引擎")?;
        let attr = attr.ok_or(OpenError {
            stage: "配置媒体引擎",
            code: E_POINTER,
        })?;
        let cb: IMFMediaEngineNotify = Notify {
            hwnd: hwnd.0 as usize,
            epoch,
        }
        .into();
        stage(
            attr.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &cb),
            "配置媒体回调",
        )?;
        stage(
            attr.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager),
            "配置视频设备",
        )?;
        stage(
            attr.SetUINT32(
                &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
                DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
            ),
            "配置视频输出",
        )?;
        let cls: IMFMediaEngineClassFactory = stage(
            CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER),
            "创建媒体引擎",
        )?;
        let engine = stage(cls.CreateInstance(0, &attr), "创建播放器")?;
        let m = Self {
            engine,
            _manager: manager,
            _source: file,
            playing: true,
            ready: false,
            has_frame: false,
            aspect: 1.,
            rate,
            effective_rate: 1.,
            rate_retry: 0,
            refresh_frame: RefreshFrame::default(),
            now: 0,
            end_latch: EndLatch::default(),
            replay_late: false,
            frame_order: FrameOrder::default(),
            transient_until: 0,
            muted,
            scrub: Scrub::default(),
        };
        let ex: IMFMediaEngineEx = stage(m.engine.cast(), "配置文件流接口")?;
        // Open by a Unicode filesystem path (no URL parsing). Give the source
        // resolver only a typed origin hint; bytes always come from MFCreateFile.
        let ext = p
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let hint = BSTR::from(format!("lumiv-input.{ext}").as_str());
        stage(
            m.engine.SetPreload(MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC),
            "配置预加载",
        )?;
        stage(m.engine.SetMuted(muted), "初始化音频")?;
        stage(m.engine.SetVolume(volume), "初始化音量")?;
        let _ = m.engine.SetDefaultPlaybackRate(RATES[rate]);
        stage(
            ex.SetSourceFromByteStream(&m._source, &hint),
            "识别本地媒体流",
        )?;
        Ok(m)
    }
    pub unsafe fn activate_if_ready(&mut self) -> std::result::Result<bool, OpenError> {
        if self.ready || !ready_to_start(self.engine.GetReadyState()) {
            return Ok(false);
        }
        if !self.engine.HasVideo().as_bool() {
            return Err(OpenError {
                stage: "媒体流没有可解码的视频轨道",
                code: MF_E_INVALIDMEDIATYPE,
            });
        }
        let (mut w, mut h) = (0, 0);
        if self
            .engine
            .GetVideoAspectRatio(Some(&mut w), Some(&mut h))
            .is_err()
            || w == 0
            || h == 0
        {
            stage(
                self.engine.GetNativeVideoSize(Some(&mut w), Some(&mut h)),
                "读取视频尺寸",
            )?;
        }
        if w == 0 || h == 0 {
            return Ok(false);
        }
        self.aspect = w as f32 / h as f32;
        self.ready = true;
        if self.playing {
            stage(self.play(), "开始播放")?;
        } else {
            self.apply_rate();
        }

        Ok(true)
    }
    pub unsafe fn apply_rate(&mut self) {
        let want = RATES[self.rate];
        self.effective_rate = self.engine.GetPlaybackRate();
        if self.ready && (self.effective_rate - want).abs() > 0.001 {
            let _ = self.engine.SetPlaybackRate(want);
            self.effective_rate = self.engine.GetPlaybackRate();
        }
    }
    pub unsafe fn set_rate(&mut self, rate: usize) {
        self.rate = rate;
        let _ = self.engine.SetDefaultPlaybackRate(RATES[self.rate]);
        self.apply_rate();
    }
    // Some sources reset their active rate when the topology starts. Set
    // both the default and active rate, and confirm again on PLAYING.
    pub unsafe fn play(&mut self) -> Result<()> {
        let _ = self.engine.SetDefaultPlaybackRate(RATES[self.rate]);
        self.engine.Play()?;
        self.playing = true;
        self.rate_retry = 2;
        self.apply_rate();
        Ok(())
    }
    pub unsafe fn playback_event(&mut self, event: MF_MEDIA_ENGINE_EVENT) {
        if event == MF_MEDIA_ENGINE_EVENT_PLAYING
            && self.replay_late
            && !self.engine.IsPaused().as_bool()
            && !self.engine.IsEnded().as_bool()
        {
            self.replay_late = false;
            self.playing = true;
        }
        if event == MF_MEDIA_ENGINE_EVENT_PLAYING && self.playing && self.rate_retry > 0 {
            self.rate_retry -= 1;
            self.apply_rate();
        } else if event == MF_MEDIA_ENGINE_EVENT_RATECHANGE {
            self.effective_rate = self.engine.GetPlaybackRate();
        }
    }
    pub unsafe fn restart(&mut self) -> Result<()> {
        // Unlike seek UI, replay is an explicit play command. Never
        // leave a resume request waiting behind an optional video frame.
        self.scrub.cancel();
        self.engine.SetCurrentTime(0.)?;
        self.refresh_frame.arm(self.now);
        self.frame_order.reset();
        self.transient_until = self.now + 650;
        self.play()?;
        self.end_latch.restarting(self.now);
        Ok(())
    }
    pub unsafe fn poll_end(&mut self) -> EndPoll {
        let event = self.end_latch.poll(
            self.now,
            self.engine.IsEnded().as_bool(),
            self.playing,
            self.scrub.target.is_some(),
        );
        if event == EndPoll::ReplayStalled {
            self.replay_late = true;
        }
        event
    }
    pub unsafe fn toggle(&mut self) -> Result<()> {
        self.replay_late = false;
        if !self.ready {
            self.playing = !self.playing;
        } else if self.playing && !self.engine.IsEnded().as_bool() {
            self.engine.Pause()?;
            self.playing = false;
        } else if self.engine.IsEnded().as_bool() {
            self.restart()?;
        } else {
            self.play()?;
        }
        Ok(())
    }
    pub unsafe fn seek(&mut self, t: f64, released: bool) {
        let len = self.duration();
        if !self.ready || len <= 0. {
            return;
        }
        let endpoint = (len - 0.025f64.min(len / 2.)).max(0.);
        self.scrub
            .change(if t >= len { endpoint } else { t.clamp(0., len) }, released);
    }
    pub fn seeking_done(&mut self, now: u64) {
        self.scrub.seeked();
        self.refresh_frame.ready(now);
    }
    pub fn polling_frames(&self, now: u64) -> bool {
        self.refresh_frame.polling(now)
    }
    pub unsafe fn update(&mut self, now: u64) -> Result<bool> {
        self.now = now;
        let busy = self.engine.IsSeeking().as_bool();
        match self.scrub.step(now, busy, self.engine.GetCurrentTime()) {
            Some(Seek::Submit(t)) => {
                self.frame_order.reset();
                self.transient_until = now + 550;
                if let Err(e) = self.engine.SetCurrentTime(t) {
                    // A decoder may reject exact positioning but support the
                    // approximate mode. Use at most one fallback, and show
                    // the actual clock after this asynchronous operation.
                    let fallback = self.engine.cast::<IMFMediaEngineEx>().and_then(|ex| {
                        ex.SetCurrentTimeEx(t, MF_MEDIA_ENGINE_SEEK_MODE_APPROXIMATE)
                    });
                    if fallback.is_err() {
                        self.scrub.cancel();
                        return Err(e);
                    }
                }
                self.refresh_frame.arm(now);
                Ok(true)
            }
            Some(Seek::Settled) => {
                self.frame_order.begin(now);
                Ok(true)
            }
            Some(Seek::ReleasePreview) => Ok(true),
            Some(Seek::Blocked) => Err(MF_E_INVALIDREQUEST.into()),
            None => Ok(false),
        }
    }
    pub unsafe fn time(&self) -> f64 {
        self.scrub
            .target
            .unwrap_or_else(|| self.engine.GetCurrentTime().max(0.))
    }
    pub unsafe fn duration(&self) -> f64 {
        let n = self.engine.GetDuration();
        if n.is_finite() {
            n.max(0.)
        } else {
            0.
        }
    }
    pub unsafe fn transfer(&mut self, surface: &IDXGISurface, w: i32, h: i32) -> Result<bool> {
        if !self.ready
            || self.engine.GetReadyState() < MF_MEDIA_ENGINE_READY_HAVE_CURRENT_DATA.0 as u16
        {
            return Ok(false);
        }
        // windows-rs maps S_FALSE (no fresh frame) to Ok as well: inspect raw HRESULT.
        let mut pts = 0;
        let hr = (self.engine.vtable().OnVideoStreamTick)(self.engine.as_raw(), &mut pts);
        let busy = self.engine.IsSeeking().as_bool();
        let force = !self.playing && self.refresh_frame.wanted(self.now, busy);
        if hr.is_err() && !force {
            if (self.now < self.transient_until
                && hr != HRESULT(0x887a0005u32 as i32)
                && hr != HRESULT(0x887a0007u32 as i32))
                || (hr == MF_E_INVALIDREQUEST
                    && (!self.has_frame
                        || busy
                        || self.scrub.target.is_some()
                        || self.refresh_frame.polling(self.now)))
            {
                return Ok(false);
            }
            return Err(hr.into());
        }
        if (hr != S_OK && !force)
            || (hr == S_OK && !force && !self.frame_order.accept(self.now, pts))
        {
            return Ok(false);
        }
        let rect = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        let src = MFVideoNormalizedRect {
            left: 0.,
            top: 0.,
            right: 1.,
            bottom: 1.,
        };
        let result = self.engine.TransferVideoFrame(
            surface,
            Some(&src),
            &rect,
            Some(&MFARGB {
                rgbAlpha: 255,
                ..Default::default()
            }),
        );
        if let Err(e) = result {
            // A paused seek may report S_FALSE or have no surface available.
            // This optional repaint is not allowed to break the movie.
            if force || busy || (e.code() == MF_E_INVALIDREQUEST && self.scrub.target.is_some()) {
                return Ok(false);
            }
            return Err(e);
        }
        if hr == S_OK {
            self.frame_order.displayed(self.now, pts);
        }
        // If the engine still sees a seek in flight, keep the one-shot
        // repaint armed until the asynchronous destination is ready.
        if !busy && (self.playing || force) {
            self.refresh_frame.complete();
        }
        self.has_frame = true;
        Ok(true)
    }
}
