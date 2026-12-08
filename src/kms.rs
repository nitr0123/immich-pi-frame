//! Minimal KMS/DRM backend using raw ioctls (no libdrm), so it links cleanly
//! into a static musl ARMv6 binary.
//!
//! Still-image path only: dumb buffers + ADDFB2 + SETCRTC, alternating two
//! buffers per frame. Video (V4L2-M2M -> DRM plane) is a separate module.

use std::fs::File;
use std::io;
use std::os::unix::io::AsRawFd;
use std::time::{Duration, Instant};

use crate::display::Display;
use crate::image::Rgb;

const DRM_IOCTL_TYPE: u64 = 0x64; // 'd'
const DRM_COMMAND_BASE_NR: u64 = 0xA0;

const fn iowr(nr: u64, size: usize) -> u64 {
    (3u64 << 30) | ((size as u64) << 16) | (DRM_IOCTL_TYPE << 8) | (nr & 0xff)
}

const NR_GETRESOURCES: u64 = DRM_COMMAND_BASE_NR; // 0xA0
#[allow(dead_code)]
const NR_GETCRTC: u64 = DRM_COMMAND_BASE_NR + 0x01; // 0xA1
const NR_SETCRTC: u64 = DRM_COMMAND_BASE_NR + 0x02; // 0xA2
const NR_GETENCODER: u64 = DRM_COMMAND_BASE_NR + 0x06; // 0xA6
const NR_GETCONNECTOR: u64 = DRM_COMMAND_BASE_NR + 0x07; // 0xA7
#[allow(dead_code)]
const NR_PAGE_FLIP: u64 = DRM_COMMAND_BASE_NR + 0x10; // 0xB0
const NR_CREATE_DUMB: u64 = DRM_COMMAND_BASE_NR + 0x12; // 0xB2
const NR_MAP_DUMB: u64 = DRM_COMMAND_BASE_NR + 0x13; // 0xB3
#[allow(dead_code)]
const NR_DESTROY_DUMB: u64 = DRM_COMMAND_BASE_NR + 0x14; // 0xB4
const NR_ADDFB2: u64 = DRM_COMMAND_BASE_NR + 0x18; // 0xB8

const NR_SET_MASTER: u64 = 0x1e;
const NR_DROP_MASTER: u64 = 0x1f;

#[allow(dead_code)]
const fn io(nr: u64) -> u64 {
    (DRM_IOCTL_TYPE << 8) | (nr & 0xff)
}

const DRM_MODE_CONNECTED: u32 = 1;
const DRM_FORMAT_XRGB8888: u32 = 0x3432_5258; // 'X','R','2','4'

#[repr(C)]
#[derive(Clone, Copy)]
struct ModeInfo {
    clock: u32,
    hdisplay: u16,
    hsync_start: u16,
    hsync_end: u16,
    htotal: u16,
    hskew: u16,
    vdisplay: u16,
    vsync_start: u16,
    vsync_end: u16,
    vtotal: u16,
    vscan: u16,
    vrefresh: u32,
    flags: u32,
    mode_type: u32,
    name: [u8; 32],
}

impl ModeInfo {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CardRes {
    fb_id_ptr: u64,
    crtc_id_ptr: u64,
    connector_id_ptr: u64,
    encoder_id_ptr: u64,
    count_fbs: u32,
    count_crtcs: u32,
    count_connectors: u32,
    count_encoders: u32,
    min_width: u32,
    max_width: u32,
    min_height: u32,
    max_height: u32,
}

impl CardRes {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GetConnector {
    encoders_ptr: u64,
    modes_ptr: u64,
    props_ptr: u64,
    prop_values_ptr: u64,
    count_modes: u32,
    count_props: u32,
    count_encoders: u32,
    encoder_id: u32,
    connector_id: u32,
    connector_type: u32,
    connector_type_id: u32,
    connection: u32,
    mm_width: u32,
    mm_height: u32,
    subpixel: u32,
    pad: u32,
}

impl GetConnector {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GetEncoder {
    encoder_id: u32,
    encoder_type: u32,
    crtc_id: u32,
    possible_crtcs: u32,
    possible_clones: u32,
}

impl GetEncoder {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ModeCrtc {
    set_connectors_ptr: u64,
    count_connectors: u32,
    crtc_id: u32,
    fb_id: u32,
    x: u32,
    y: u32,
    gamma_size: u32,
    mode_valid: u32,
    mode: ModeInfo,
}

impl ModeCrtc {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CreateDumb {
    height: u32,
    width: u32,
    bpp: u32,
    flags: u32,
    handle: u32,
    pitch: u32,
    size: u64,
}

impl CreateDumb {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MapDumb {
    handle: u32,
    pad: u32,
    offset: u64,
}

impl MapDumb {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FbCmd2 {
    fb_id: u32,
    width: u32,
    height: u32,
    pixel_format: u32,
    flags: u32,
    handles: [u32; 4],
    pitches: [u32; 4],
    offsets: [u32; 4],
    modifier: [u64; 4],
}

impl FbCmd2 {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PageFlip {
    crtc_id: u32,
    fb_id: u32,
    flags: u32,
    reserved: u32,
    user_data: u64,
}

impl PageFlip {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

fn ioctl<T>(fd: i32, request: u64, arg: &mut T) -> io::Result<()> {
    let ret = unsafe { libc::ioctl(fd, request as _, arg as *mut T) };
    if ret < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn ctx(step: &str, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("{step}: {e}"))
}

struct DumbBuffer {
    #[allow(dead_code)]
    handle: u32,
    fb_id: u32,
    pitch: u32,
    ptr: *mut u8,
    len: usize,
    width: u32,
    height: u32,
}

impl DumbBuffer {
    fn create(fd: i32, width: u32, height: u32) -> io::Result<DumbBuffer> {
        let mut d = CreateDumb::zero();
        d.width = width;
        d.height = height;
        d.bpp = 32;
        ioctl(
            fd,
            iowr(NR_CREATE_DUMB, std::mem::size_of::<CreateDumb>()),
            &mut d,
        )
        .map_err(|e| ctx("CREATE_DUMB", e))?;
        let handle = d.handle;
        let pitch = d.pitch;
        let size = d.size as usize;

        let mut m = MapDumb::zero();
        m.handle = handle;
        ioctl(
            fd,
            iowr(NR_MAP_DUMB, std::mem::size_of::<MapDumb>()),
            &mut m,
        )
        .map_err(|e| ctx("MAP_DUMB", e))?;

        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                m.offset as libc::off_t,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }

        let mut fb = FbCmd2::zero();
        fb.width = width;
        fb.height = height;
        fb.pixel_format = DRM_FORMAT_XRGB8888;
        fb.handles[0] = handle;
        fb.pitches[0] = pitch;
        fb.offsets[0] = 0;
        ioctl(
            fd,
            iowr(NR_ADDFB2, std::mem::size_of::<FbCmd2>()),
            &mut fb,
        )
        .map_err(|e| ctx("ADDFB2", e))?;

        Ok(DumbBuffer {
            handle,
            fb_id: fb.fb_id,
            pitch,
            ptr: ptr as *mut u8,
            len: size,
            width,
            height,
        })
    }

    fn write_rgb_at(&mut self, img: &Rgb) {
        let dst = unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) };
        let pitch = self.pitch as usize;
        let iw = img.width as usize;
        let ih = img.height as usize;
        for y in 0..ih.min(self.height as usize) {
            let ro = y * pitch;
            for x in 0..iw.min(self.width as usize) {
                let s = (y * iw + x) * 3;
                let d = ro + x * 4;
                if d + 3 < dst.len() && s + 2 < img.data.len() {
                    dst[d] = img.data[s + 2];
                    dst[d + 1] = img.data[s + 1];
                    dst[d + 2] = img.data[s];
                    dst[d + 3] = 255;
                }
            }
        }
    }

    fn write_rgb(&mut self, img: &Rgb) -> io::Result<()> {
        let dst = unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) };
        let pitch = self.pitch as usize;
        for y in 0..img.height {
            let row = y as usize * pitch;
            for x in 0..img.width {
                let (r, g, b) = img.pixel(x, y);
                let o = row + x as usize * 4;
                if o + 3 < dst.len() {
                    dst[o] = b;
                    dst[o + 1] = g;
                    dst[o + 2] = r;
                    dst[o + 3] = 0;
                }
            }
        }
        Ok(())
    }
}

impl Drop for DumbBuffer {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.ptr as *mut libc::c_void, self.len);
        }
    }
}

pub struct KmsDisplay {
    preferred: Option<(u32, u32)>,
    fd: Option<File>,
    crtc_id: u32,
    connector_id: u32,
    mode: ModeInfo,
    buffers: Option<[DumbBuffer; 2]>,
    front: usize,
    blanked: bool,
    flip_warned: bool,
    fade_plane: Option<GpuFade>,
    fg_buf: Option<DumbBuffer>,
    gpu_seen: bool,
}

impl KmsDisplay {
    pub fn open(preferred: Option<(u32, u32)>) -> io::Result<KmsDisplay> {
        let fd = open_card()?;
        let raw = fd.as_raw_fd();

        let (crtcs, connectors) = get_resources(raw).map_err(|e| ctx("GETRESOURCES", e))?;

        let mut chosen: Option<(u32, u32, Vec<ModeInfo>)> = None;
        for &cid in &connectors {
            if let Ok((conn, enc, modes)) = get_connector(raw, cid) {
                if conn == DRM_MODE_CONNECTED && !modes.is_empty() {
                    chosen = Some((cid, enc, modes));
                    break;
                }
            }
        }
        let (connector_id, encoder_id, modes) =
            chosen.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no connected display"))?;

        let edid = edid_preferred_timing();
        match edid {
            Some((ew, eh)) => eprintln!("EDID preferred: {ew}x{eh}"),
            None => eprintln!("EDID: none (using connector preferred)"),
        }
        let prefer = preferred.or(edid);
        let mode = pick_mode(&modes, prefer).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "connector has no usable mode")
        })?;

        let crtc_id = resolve_crtc(raw, encoder_id, &crtcs).map_err(|e| ctx("GETENCODER", e))?;
        let (width, height) = (mode.hdisplay as u32, mode.vdisplay as u32);

        let buffers = [
            DumbBuffer::create(raw, width, height)?,
            DumbBuffer::create(raw, width, height)?,
        ];
        let (fb0, fb1, pitch) = (buffers[0].fb_id, buffers[1].fb_id, buffers[0].pitch);
        let mut disp = KmsDisplay {
            preferred,
            fd: Some(fd),
            crtc_id,
            connector_id,
            mode,
            buffers: Some(buffers),
            front: 0,
            blanked: false,
            flip_warned: false,
            fade_plane: None,
            fg_buf: None,
            gpu_seen: false,
        };
        eprintln!(
            "KMS: conn={} enc={} crtc={} mode={}x{}@{} clock={} htot={} vtot={} flags=0x{:x} type=0x{:x} fb={}/{} pitch={}",
            connector_id, encoder_id, crtc_id,
            mode.hdisplay, mode.vdisplay, mode.vrefresh, mode.clock,
            mode.htotal, mode.vtotal, mode.flags, mode.mode_type,
            fb0, fb1, pitch
        );
        disp.set_crtc(fb0).map_err(|e| ctx("SETCRTC", e))?;
        disp.fade_plane = discover_overlay_plane(raw, crtc_id, &crtcs);
        eprintln!("KMS: gpu overlay plane = {}", disp.fade_plane.is_some());
        Ok(disp)
    }

    fn raw_fd(&self) -> io::Result<i32> {
        self.fd
            .as_ref()
            .map(|f| f.as_raw_fd())
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "display released"))
    }

    fn page_flip(&mut self, fb_id: u32) -> io::Result<()> {
        let raw = self.raw_fd()?;
        let mut pf = PageFlip::zero();
        pf.crtc_id = self.crtc_id;
        pf.fb_id = fb_id;
        ioctl(
            raw,
            iowr(NR_PAGE_FLIP, std::mem::size_of::<PageFlip>()),
            &mut pf,
        )
    }

    fn commit(&mut self, fb_id: u32) -> io::Result<()> {
        match self.page_flip(fb_id) {
            Ok(()) => Ok(()),
            Err(e) => {
                if !self.flip_warned {
                    eprintln!("KMS: page_flip failed ({e}); using SETCRTC");
                    self.flip_warned = true;
                }
                self.set_crtc(fb_id)
            }
        }
    }

    fn gpu_fade(&mut self, new: &Rgb, secs: f32) -> io::Result<()> {
        let g = match self.fade_plane {
            Some(g) => g,
            None => return Err(io::Error::new(io::ErrorKind::Other, "no overlay plane")),
        };
        let (w, h) = self.size();
        if new.width != w || new.height != h {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "fade dims"));
        }
        let back = 1 - self.front;
        let old_fb = self
            .buffers
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "released"))?[self.front]
            .fb_id;
        let new_fb = {
            let buffers = self
                .buffers
                .as_mut()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "released"))?;
            buffers[back].write_rgb(new)?;
            buffers[back].fb_id
        };
        let raw = self.raw_fd()?;
        // Overlay = OLD frame (on top), primary = NEW frame; ramp overlay alpha down.
        set_plane_full(raw, g.overlay_plane, self.crtc_id, old_fb, w, h)?;
        atomic_commit(raw, g.overlay_plane, &[(g.overlay_alpha, 65535)])?;
        set_plane_full(raw, g.primary_plane, self.crtc_id, new_fb, w, h)?;

        let secs = secs.clamp(0.15, 3.0);
        let frames = ((secs * 30.0) as u32).clamp(2, 60);
        let fdur = Duration::from_secs_f32(secs / frames as f32);
        let start = Instant::now();
        for s in 0..frames {
            let a = 65535u64 * (frames - s) as u64 / frames as u64;
            atomic_commit(raw, g.overlay_plane, &[(g.overlay_alpha, a)])?;
            let step = s + 1;
            if step < frames {
                let target = fdur.mul_f64(step as f64);
                let el = start.elapsed();
                if target > el {
                    std::thread::sleep(target - el);
                }
            }
        }
        let _ = disable_plane(raw, g.overlay_plane);
        self.front = back;
        self.blanked = false;
        Ok(())
    }

    fn disable_overlay(&mut self) {
        if let Some(g) = self.fade_plane {
            if let Ok(raw) = self.raw_fd() {
                let _ = disable_plane(raw, g.overlay_plane);
            }
        }
    }

    fn set_crtc(&mut self, fb_id: u32) -> io::Result<()> {
        let raw = self.raw_fd()?;
        let mut sc = ModeCrtc::zero();
        sc.crtc_id = self.crtc_id;
        sc.fb_id = fb_id;
        sc.mode = self.mode;
        if fb_id != 0 {
            let conns = [self.connector_id];
            sc.count_connectors = 1;
            sc.set_connectors_ptr = conns.as_ptr() as u64;
            sc.mode_valid = 1;
            ioctl(
                raw,
                iowr(NR_SETCRTC, std::mem::size_of::<ModeCrtc>()),
                &mut sc,
            )
        } else {
            sc.count_connectors = 0;
            sc.set_connectors_ptr = 0;
            sc.mode = ModeInfo::zero();
            ioctl(
                raw,
                iowr(NR_SETCRTC, std::mem::size_of::<ModeCrtc>()),
                &mut sc,
            )
        }
    }
}

impl Display for KmsDisplay {
    fn size(&self) -> (u32, u32) {
        (self.mode.hdisplay as u32, self.mode.vdisplay as u32)
    }

    fn present(&mut self, img: &Rgb) -> io::Result<()> {
        let (w, h) = self.size();
        if img.width != w || img.height != h {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "image {}x{} does not match display {}x{}",
                    img.width, img.height, w, h
                ),
            ));
        }
        let back = 1 - self.front;
        let fb_id = {
            let buffers = self
                .buffers
                .as_mut()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "display released"))?;
            buffers[back].write_rgb(img)?;
            buffers[back].fb_id
        };
        self.commit(fb_id)?;
        self.front = back;
        self.blanked = false;
        Ok(())
    }

    fn cross_fade(&mut self, prev: &Rgb, new: &Rgb, secs: f32) -> io::Result<()> {
        let (w, h) = self.size();
        if prev.width != w || prev.height != h || new.width != w || new.height != h {
            return self.present(new);
        }
        if self.buffers.is_none() {
            return self.present(new);
        }
        if self.fade_plane.is_some() {
            match self.gpu_fade(new, secs) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    eprintln!("KMS: GPU fade failed ({e}); CPU fallback");
                    self.disable_overlay();
                }
            }
        }
        let pitch = self.buffers.as_ref().unwrap()[0].pitch as usize;
        let pitch_px = pitch / 4;
        let n = pitch_px * h as usize;
        let mut a = vec![0u32; n];
        let mut b = vec![0u32; n];
        to_xrgb_u32(&mut a, pitch_px, prev);
        to_xrgb_u32(&mut b, pitch_px, new);

        let secs = secs.clamp(0.15, 3.0);
        // Target ~30 fps, paced by wall clock.
        let frames = ((secs * 30.0) as u32).clamp(2, 60);
        let frame_dur = Duration::from_secs_f32(secs / frames as f32);
        let start = Instant::now();
        for s in 1..=frames {
            let tw = (256u32 * s / frames).min(256);
            let back = 1 - self.front;
            let fb = {
                let buffers = self.buffers.as_mut().unwrap();
                let db = &mut buffers[back];
                let dst =
                    unsafe { std::slice::from_raw_parts_mut(db.ptr as *mut u32, db.len / 4) };
                let cnt = dst.len().min(a.len()).min(b.len());
                for i in 0..cnt {
                    dst[i] = blend_word(a[i], b[i], tw);
                }
                db.fb_id
            };
            self.commit(fb)?;
            self.front = back;
            if s < frames {
                let target = frame_dur.mul_f64(s as f64);
                let elapsed = start.elapsed();
                if target > elapsed {
                    std::thread::sleep(target - elapsed);
                }
            }
        }
        self.blanked = false;
        Ok(())
    }

    fn gpu_photo(&mut self, img: &Rgb) -> io::Result<bool> {
        let g = match self.fade_plane {
            Some(g) => g,
            None => return Ok(false),
        };
        let (sw, sh) = self.size();
        if img.width == 0 || img.height == 0 {
            return Ok(false);
        }
        let raw = self.raw_fd()?;
        let need_recreate = match self.fg_buf.as_ref() {
            Some(b) => b.width != img.width || b.height != img.height,
            None => true,
        };
        if need_recreate {
            match DumbBuffer::create(raw, img.width, img.height) {
                Ok(b) => self.fg_buf = Some(b),
                Err(e) => {
                    eprintln!("gpu: fg buffer create failed: {e}");
                    return Ok(false);
                }
            }
        }
        self.fg_buf.as_mut().unwrap().write_rgb_at(img);
        let fb = self.fg_buf.as_ref().unwrap().fb_id;
        let scale = (sw as f32 / img.width as f32).min(sh as f32 / img.height as f32);
        let dw = ((img.width as f32 * scale).round() as u32).max(1).min(sw);
        let dh = ((img.height as f32 * scale).round() as u32).max(1).min(sh);
        let dx = ((sw - dw) / 2) as i32;
        let dy = ((sh - dh) / 2) as i32;
        set_plane_rect(
            raw,
            g.overlay_plane,
            self.crtc_id,
            fb,
            0,
            0,
            img.width,
            img.height,
            dx,
            dy,
            dw,
            dh,
        )?;
        let _ = atomic_commit(raw, g.overlay_plane, &[(g.overlay_alpha, 65535)]);
        if !self.gpu_seen {
            eprintln!("gpu: photo plane engaged ({}x{})", img.width, img.height);
            self.gpu_seen = true;
        }
        Ok(true)
    }

    fn gpu_photo_clear(&mut self) {
        if let Some(g) = self.fade_plane {
            if let Ok(raw) = self.raw_fd() {
                let _ = disable_plane(raw, g.overlay_plane);
            }
        }
    }

    fn blank(&mut self, blank: bool) -> io::Result<()> {
        if self.fd.is_none() {
            return Ok(());
        }
        if blank && !self.blanked {
            self.set_crtc(0)?;
            self.blanked = true;
        } else if !blank && self.blanked {
            let fb = self
                .buffers
                .as_ref()
                .map(|b| b[self.front].fb_id)
                .unwrap_or(0);
            self.set_crtc(fb)?;
            self.blanked = false;
        }
        Ok(())
    }

    fn release_for_external(&mut self) -> io::Result<()> {
        // Close the DRM device entirely so kmssink gets a clean card.
        self.buffers = None;
        self.fd = None;
        self.blanked = true;
        Ok(())
    }

    fn resume_after_external(&mut self) -> io::Result<()> {
        let pref = self.preferred;
        *self = KmsDisplay::open(pref)?;
        Ok(())
    }
}

/// Per-pixel SWAR blend of two XRGB words toward `b` by `tw/256`
/// (weights sum to 256, so no 16-bit lane carry; no integer division).
#[inline]
fn blend_word(a: u32, b: u32, tw: u32) -> u32 {
    let inv = 256 - tw;
    let rb = (((a & 0x00FF_00FF) * inv + (b & 0x00FF_00FF) * tw) >> 8) & 0x00FF_00FF;
    let ga = ((((a >> 8) & 0x00FF_00FF) * inv + ((b >> 8) & 0x00FF_00FF) * tw) >> 8) & 0x00FF_00FF;
    rb | (ga << 8)
}

fn to_xrgb_u32(dst: &mut [u32], pitch_px: usize, img: &Rgb) {
    let w = img.width as usize;
    let h = img.height as usize;
    for y in 0..h {
        let si = y * w * 3;
        let di = y * pitch_px;
        for x in 0..w {
            let s = si + x * 3;
            let d = di + x;
            if d < dst.len() && s + 2 < img.data.len() {
                let r = img.data[s] as u32;
                let g = img.data[s + 1] as u32;
                let b = img.data[s + 2] as u32;
                dst[d] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
            }
        }
    }
}

// ---- GPU cross-fade via an overlay plane's global alpha (atomic KMS) ----

const NR_SET_CLIENT_CAP: u64 = 0x0d;
const NR_GETPROPERTY: u64 = DRM_COMMAND_BASE_NR + 0x0a; // 0xAA
const NR_GETPLANERESOURCES: u64 = DRM_COMMAND_BASE_NR + 0x15; // 0xB5
const NR_GETPLANE: u64 = DRM_COMMAND_BASE_NR + 0x16; // 0xB6
const NR_OBJ_GETPROPERTIES: u64 = DRM_COMMAND_BASE_NR + 0x19; // 0xB9
const NR_ATOMIC: u64 = DRM_COMMAND_BASE_NR + 0x1c; // 0xBC
const DRM_MODE_OBJECT_PLANE: u32 = 0xeeee_eeee;

#[allow(dead_code)]
const fn iow(nr: u64, size: usize) -> u64 {
    (1u64 << 30) | ((size as u64) << 16) | (DRM_IOCTL_TYPE << 8) | (nr & 0xff)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SetClientCap {
    capability: u64,
    value: u64,
}
impl SetClientCap {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GetPlaneResources {
    plane_id_ptr: u64,
    count_planes: u32,
    pad: u32,
}
impl GetPlaneResources {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GetPlane {
    plane_id: u32,
    crtc_id: u32,
    fb_id: u32,
    possible_crtcs: u32,
    gamma_size: u32,
    count_format_types: u32,
    format_type_ptr: u64,
}
impl GetPlane {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ObjGetProperties {
    props_ptr: u64,
    prop_values_ptr: u64,
    count_props: u32,
    obj_id: u32,
    obj_type: u32,
    pad: u32,
}
impl ObjGetProperties {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GetProperty {
    values_ptr: u64,
    enum_blob_ptr: u64,
    prop_id: u32,
    flags: u32,
    name: [u8; 32],
    count_values: u32,
    count_enum_blobs: u32,
}
impl GetProperty {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Atomic {
    flags: u32,
    count_objs: u32,
    objs_ptr: u64,
    count_props_ptr: u64,
    props_ptr: u64,
    prop_values_ptr: u64,
    reserved: u64,
    user_data: u64,
}
impl Atomic {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[derive(Clone, Copy)]
struct GpuFade {
    overlay_plane: u32,
    overlay_alpha: u32,
    primary_plane: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SetPlane {
    plane_id: u32,
    crtc_id: u32,
    fb_id: u32,
    flags: u32,
    crtc_x: i32,
    crtc_y: i32,
    crtc_w: u32,
    crtc_h: u32,
    src_x: u32,
    src_y: u32,
    src_w: u32,
    src_h: u32,
}
impl SetPlane {
    fn zero() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

fn set_client_cap(fd: i32, cap: u64, val: u64) -> io::Result<()> {
    let mut c = SetClientCap::zero();
    c.capability = cap;
    c.value = val;
    ioctl(fd, iow(NR_SET_CLIENT_CAP, 16), &mut c)
}

fn get_plane_resources(fd: i32) -> io::Result<Vec<u32>> {
    let mut r = GetPlaneResources::zero();
    ioctl(fd, iowr(NR_GETPLANERESOURCES, 16), &mut r)?;
    let n = r.count_planes as usize;
    let mut v = vec![0u32; n];
    r.plane_id_ptr = v.as_mut_ptr() as u64;
    r.count_planes = n as u32;
    ioctl(fd, iowr(NR_GETPLANERESOURCES, 16), &mut r)?;
    v.truncate(r.count_planes as usize);
    Ok(v)
}

fn get_plane(fd: i32, id: u32) -> io::Result<(u32, Vec<u32>)> {
    let mut p = GetPlane::zero();
    p.plane_id = id;
    ioctl(fd, iowr(NR_GETPLANE, 32), &mut p)?;
    let n = p.count_format_types as usize;
    let mut fmts = vec![0u32; n];
    p.format_type_ptr = fmts.as_mut_ptr() as u64;
    p.count_format_types = n as u32;
    ioctl(fd, iowr(NR_GETPLANE, 32), &mut p)?;
    Ok((p.possible_crtcs, fmts))
}

fn obj_get_props(fd: i32, id: u32, ty: u32) -> io::Result<(Vec<u32>, Vec<u64>)> {
    let mut o = ObjGetProperties::zero();
    o.obj_id = id;
    o.obj_type = ty;
    ioctl(fd, iowr(NR_OBJ_GETPROPERTIES, 32), &mut o)?;
    let n = o.count_props as usize;
    let mut ids = vec![0u32; n];
    let mut vals = vec![0u64; n];
    o.props_ptr = ids.as_mut_ptr() as u64;
    o.prop_values_ptr = vals.as_mut_ptr() as u64;
    o.count_props = n as u32;
    o.obj_id = id;
    o.obj_type = ty;
    ioctl(fd, iowr(NR_OBJ_GETPROPERTIES, 32), &mut o)?;
    Ok((ids, vals))
}

fn prop_name(fd: i32, id: u32) -> Option<String> {
    let mut p = GetProperty::zero();
    p.prop_id = id;
    ioctl(fd, iowr(NR_GETPROPERTY, 64), &mut p).ok()?;
    let end = p.name.iter().position(|&b| b == 0).unwrap_or(32);
    Some(String::from_utf8_lossy(&p.name[..end]).into_owned())
}

fn atomic_commit(fd: i32, plane_id: u32, entries: &[(u32, u64)]) -> io::Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    let objs = [plane_id];
    let counts = [entries.len() as u32];
    let props: Vec<u32> = entries.iter().map(|e| e.0).collect();
    let vals: Vec<u64> = entries.iter().map(|e| e.1).collect();
    let mut a = Atomic::zero();
    a.count_objs = 1;
    a.objs_ptr = objs.as_ptr() as u64;
    a.count_props_ptr = counts.as_ptr() as u64;
    a.props_ptr = props.as_ptr() as u64;
    a.prop_values_ptr = vals.as_ptr() as u64;
    ioctl(fd, iowr(NR_ATOMIC, 56), &mut a)
}

const NR_SETPLANE: u64 = DRM_COMMAND_BASE_NR + 0x17; // 0xB7

fn set_plane_full(
    fd: i32,
    plane_id: u32,
    crtc_id: u32,
    fb_id: u32,
    w: u32,
    h: u32,
) -> io::Result<()> {
    let mut p = SetPlane::zero();
    p.plane_id = plane_id;
    p.crtc_id = crtc_id;
    p.fb_id = fb_id;
    p.crtc_w = w;
    p.crtc_h = h;
    p.src_w = w << 16;
    p.src_h = h << 16;
    ioctl(fd, iowr(NR_SETPLANE, 48), &mut p)
}

fn set_plane_rect(
    fd: i32,
    plane_id: u32,
    crtc_id: u32,
    fb_id: u32,
    sx: u32,
    sy: u32,
    sw: u32,
    sh: u32,
    dx: i32,
    dy: i32,
    dw: u32,
    dh: u32,
) -> io::Result<()> {
    let mut p = SetPlane::zero();
    p.plane_id = plane_id;
    p.crtc_id = crtc_id;
    p.fb_id = fb_id;
    p.crtc_x = dx;
    p.crtc_y = dy;
    p.crtc_w = dw;
    p.crtc_h = dh;
    p.src_x = sx << 16;
    p.src_y = sy << 16;
    p.src_w = sw << 16;
    p.src_h = sh << 16;
    ioctl(fd, iowr(NR_SETPLANE, 48), &mut p)
}

fn disable_plane(fd: i32, plane_id: u32) -> io::Result<()> {
    let mut p = SetPlane::zero();
    p.plane_id = plane_id;
    ioctl(fd, iowr(NR_SETPLANE, 48), &mut p)
}

fn discover_overlay_plane(fd: i32, crtc_id: u32, crtcs: &[u32]) -> Option<GpuFade> {
    if set_client_cap(fd, 1, 1).is_err() || set_client_cap(fd, 2, 1).is_err() {
        return None;
    }
    let crtc_idx = crtcs.iter().position(|&c| c == crtc_id)? as u32;
    let planes = get_plane_resources(fd).ok()?;
    let mut overlay: Option<(u32, u32)> = None;
    let mut primary: Option<u32> = None;
    for pid in planes {
        let (poss, fmts) = match get_plane(fd, pid) {
            Ok(x) => x,
            Err(_) => continue,
        };
        if poss & (1u32 << crtc_idx) == 0 || !fmts.contains(&DRM_FORMAT_XRGB8888) {
            continue;
        }
        let (ids, vals) = match obj_get_props(fd, pid, DRM_MODE_OBJECT_PLANE) {
            Ok(x) => x,
            Err(_) => continue,
        };
        let mut map: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
        let mut ty: u64 = 1;
        for (id, val) in ids.iter().zip(vals.iter()) {
            if let Some(nm) = prop_name(fd, *id) {
                if nm == "type" {
                    ty = *val;
                }
                map.insert(nm, *id);
            }
        }
        if ty == 0 {
            if let Some(al) = map.get("alpha").copied() {
                if overlay.is_none() {
                    overlay = Some((pid, al));
                }
            }
        } else if ty == 1 && primary.is_none() {
            primary = Some(pid);
        }
        if overlay.is_some() && primary.is_some() {
            break;
        }
    }
    match (overlay, primary) {
        (Some((op, al)), Some(pp)) => {
            eprintln!("gpu: overlay plane {op} alpha={al} primary {pp}");
            Some(GpuFade {
                overlay_plane: op,
                overlay_alpha: al,
                primary_plane: pp,
            })
        }
        _ => None,
    }
}

const EDID_HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];

/// Preferred detailed timing (first DTD) from an EDID base block.
fn parse_edid(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 128 || b[0..8] != EDID_HEADER {
        return None;
    }
    for off in [54usize, 72, 90, 108] {
        if off + 18 > b.len() {
            break;
        }
        let d = &b[off..off + 18];
        let clock = d[0] as u16 | ((d[1] as u16) << 8);
        if clock == 0 {
            continue; // monitor descriptor, not a timing
        }
        let hact = d[2] as u32 | (((d[4] & 0xF0) as u32) << 4);
        let vact = d[5] as u32 | (((d[7] & 0xF0) as u32) << 4);
        if hact > 0 && vact > 0 {
            return Some((hact, vact));
        }
    }
    None
}

/// Scan /sys/class/drm for a connected connector with a valid EDID and return
/// its preferred resolution.
fn edid_preferred_timing() -> Option<(u32, u32)> {
    let dir = std::fs::read_dir("/sys/class/drm").ok()?;
    for entry in dir.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("card") || !name.contains('-') {
            continue;
        }
        let base = entry.path();
        let status = std::fs::read_to_string(base.join("status")).unwrap_or_default();
        if status.trim() != "connected" {
            continue;
        }
        if let Ok(bytes) = std::fs::read(base.join("edid")) {
            if let Some(t) = parse_edid(&bytes) {
                return Some(t);
            }
        }
    }
    None
}

#[cfg(test)]
mod edid_tests {
    use super::*;

    #[test]
    fn parses_preferred_dtd() {
        let mut e = vec![0u8; 128];
        e[0..8].copy_from_slice(&EDID_HEADER);
        let off = 54;
        e[off + 1] = 0x01; // nonzero pixel clock
        e[off + 2] = 0x80;
        e[off + 4] = 0x70; // h 1920
        e[off + 5] = 0x38;
        e[off + 7] = 0x40; // v 1080
        assert_eq!(parse_edid(&e), Some((1920, 1080)));
    }

    #[test]
    fn rejects_bad_header() {
        assert_eq!(parse_edid(&[0u8; 128]), None);
    }

    #[test]
    fn rejects_short() {
        assert_eq!(parse_edid(&[0u8; 10]), None);
    }
}

fn open_card() -> io::Result<File> {
    let mut last = None;
    for n in 0..4 {
        let path = format!("/dev/dri/card{n}");
        match std::fs::OpenOptions::new().read(true).write(true).open(&path) {
            Ok(f) => return Ok(f),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no /dev/dri/cardN")))
}

fn get_resources(fd: i32) -> io::Result<(Vec<u32>, Vec<u32>)> {
    let mut res = CardRes::zero();
    ioctl(
        fd,
        iowr(NR_GETRESOURCES, std::mem::size_of::<CardRes>()),
        &mut res,
    )?;

    let mut crtcs = vec![0u32; res.count_crtcs as usize];
    let mut connectors = vec![0u32; res.count_connectors as usize];

    // Only ask for CRTCs + connectors; zero the rest (the first call filled
    // their counts, and a non-zero count with a NULL pointer causes EFAULT).
    res.fb_id_ptr = 0;
    res.count_fbs = 0;
    res.encoder_id_ptr = 0;
    res.count_encoders = 0;
    res.crtc_id_ptr = crtcs.as_mut_ptr() as u64;
    res.count_crtcs = crtcs.len() as u32;
    res.connector_id_ptr = connectors.as_mut_ptr() as u64;
    res.count_connectors = connectors.len() as u32;

    ioctl(
        fd,
        iowr(NR_GETRESOURCES, std::mem::size_of::<CardRes>()),
        &mut res,
    )?;

    crtcs.truncate(res.count_crtcs as usize);
    connectors.truncate(res.count_connectors as usize);
    Ok((crtcs, connectors))
}

fn get_connector(fd: i32, id: u32) -> io::Result<(u32, u32, Vec<ModeInfo>)> {
    let mut c = GetConnector::zero();
    c.connector_id = id;
    ioctl(
        fd,
        iowr(NR_GETCONNECTOR, std::mem::size_of::<GetConnector>()),
        &mut c,
    )?;

    let n_modes = c.count_modes as usize;
    let n_enc = c.count_encoders as usize;
    let mut modes = vec![ModeInfo::zero(); n_modes];
    let mut encoders = vec![0u32; n_enc];

    c.modes_ptr = modes.as_mut_ptr() as u64;
    c.count_modes = n_modes as u32;
    c.encoders_ptr = encoders.as_mut_ptr() as u64;
    c.count_encoders = n_enc as u32;
    // Don't request properties: a non-zero count_props with NULL pointers EFAULTs.
    c.props_ptr = 0;
    c.count_props = 0;
    c.prop_values_ptr = 0;

    ioctl(
        fd,
        iowr(NR_GETCONNECTOR, std::mem::size_of::<GetConnector>()),
        &mut c,
    )?;

    modes.truncate(c.count_modes as usize);
    Ok((c.connection, c.encoder_id, modes))
}

fn resolve_crtc(fd: i32, encoder_id: u32, crtcs: &[u32]) -> io::Result<u32> {
    let mut enc = GetEncoder::zero();
    enc.encoder_id = encoder_id;
    ioctl(
        fd,
        iowr(NR_GETENCODER, std::mem::size_of::<GetEncoder>()),
        &mut enc,
    )?;
    if enc.crtc_id != 0 {
        return Ok(enc.crtc_id);
    }
    for (i, &cid) in crtcs.iter().enumerate() {
        if enc.possible_crtcs & (1 << i) != 0 {
            return Ok(cid);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "no CRTC for encoder",
    ))
}

fn pick_mode(modes: &[ModeInfo], preferred: Option<(u32, u32)>) -> Option<ModeInfo> {
    if let Some((pw, ph)) = preferred {
        if let Some(m) = modes
            .iter()
            .find(|m| m.hdisplay as u32 == pw && m.vdisplay as u32 == ph)
        {
            return Some(*m);
        }
    }
    modes.first().copied()
}

#[allow(dead_code)]
fn _assert_sizes() {
    // Compile-time-ish sanity checks for the ioctl ABI.
    const _: [(); 64] = [(); std::mem::size_of::<CardRes>()];
    const _: [(); 80] = [(); std::mem::size_of::<GetConnector>()];
    const _: [(); 20] = [(); std::mem::size_of::<GetEncoder>()];
    const _: [(); 104] = [(); std::mem::size_of::<ModeCrtc>()];
    const _: [(); 68] = [(); std::mem::size_of::<ModeInfo>()];
    const _: [(); 32] = [(); std::mem::size_of::<CreateDumb>()];
    const _: [(); 16] = [(); std::mem::size_of::<MapDumb>()];
    const _: [(); 104] = [(); std::mem::size_of::<FbCmd2>()];
}
