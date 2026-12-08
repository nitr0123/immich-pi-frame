//! Touchscreen input via raw evdev. Emits `Tap` with normalized (0..1)
//! coordinates; the scheduler maps taps to next/previous.
//!
//! The kernel `struct input_event` size differs by word size (16 bytes on
//! 32-bit ARM, 24 on 64-bit), but `type`/`code`/`value` are always the last 8
//! bytes, so we parse from the end and only need the stride.

use std::fs::OpenOptions;
use std::io::{self, Read};
use std::os::unix::io::AsRawFd;
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Debug, Clone, Copy)]
pub struct Tap {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Default)]
pub struct TouchOptions {
    pub device: Option<String>,
    pub swap_xy: bool,
    pub invert_x: bool,
    pub invert_y: bool,
}

const EV_ABS: u16 = 0x03;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const BTN_TOUCH: u16 = 0x14a;

const EVENT_SIZE: usize = if cfg!(target_pointer_width = "32") {
    16
} else {
    24
};

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct AbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

fn ioctl_ptr(fd: i32, req: u64, ptr: *mut libc::c_void) -> io::Result<()> {
    let r = unsafe { libc::ioctl(fd, req as _, ptr) };
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn eviocgabs(fd: i32, abs: u16) -> io::Result<AbsInfo> {
    let mut ai = AbsInfo::default();
    let req = (2u64 << 30)
        | (24u64 << 16)
        | (0x45u64 << 8)
        | ((0x40u64 + abs as u64) & 0xff);
    ioctl_ptr(fd, req, &mut ai as *mut AbsInfo as *mut libc::c_void)?;
    Ok(ai)
}

fn eviocgbit(fd: i32, ev: u16, buf: &mut [u8]) -> io::Result<()> {
    let req = (2u64 << 30)
        | ((buf.len() as u64) << 16)
        | (0x45u64 << 8)
        | ((0x20u64 + ev as u64) & 0xff);
    ioctl_ptr(fd, req, buf.as_mut_ptr() as *mut libc::c_void)
}

fn test_bit(bits: &[u8], code: u16) -> bool {
    let byte = (code / 8) as usize;
    byte < bits.len() && bits[byte] & (1u8 << (code % 8)) != 0
}

fn find_touch_device() -> Option<String> {
    for i in 0..32 {
        let path = format!("/dev/input/event{i}");
        let f = match OpenOptions::new().read(true).open(&path) {
            Ok(f) => f,
            Err(_) => continue,
        };
        let fd = f.as_raw_fd();
        let mut bits = [0u8; 8];
        if eviocgbit(fd, EV_ABS, &mut bits).is_ok()
            && (test_bit(&bits, ABS_MT_POSITION_X) || test_bit(&bits, ABS_X))
        {
            return Some(path);
        }
    }
    None
}

fn range(fd: i32, primary: u16, fallback: u16) -> (i32, i32) {
    if let Ok(ai) = eviocgabs(fd, primary) {
        if ai.maximum > ai.minimum {
            return (ai.minimum, ai.maximum);
        }
    }
    if let Ok(ai) = eviocgabs(fd, fallback) {
        if ai.maximum > ai.minimum {
            return (ai.minimum, ai.maximum);
        }
    }
    (0, 1023)
}

pub fn spawn(opts: TouchOptions, tx: Sender<Tap>) -> JoinHandle<()> {
    thread::spawn(move || loop {
        let path = match &opts.device {
            Some(p) => Some(p.clone()),
            None => find_touch_device(),
        };
        let path = match path {
            Some(p) => p,
            None => {
                thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        match OpenOptions::new().read(true).open(&path) {
            Ok(file) => {
                let fd = file.as_raw_fd();
                let xr = range(fd, ABS_MT_POSITION_X, ABS_X);
                let yr = range(fd, ABS_MT_POSITION_Y, ABS_Y);
                eprintln!(
                    "touch: using {path} x[{}..{}] y[{}..{}]",
                    xr.0, xr.1, yr.0, yr.1
                );
                reader_loop(file, opts.clone(), tx.clone());
                eprintln!("touch: {path} disconnected, rescanning");
            }
            Err(e) => eprintln!("touch: open {path}: {e}"),
        }
        thread::sleep(Duration::from_secs(1));
    })
}

fn reader_loop(mut file: std::fs::File, opts: TouchOptions, tx: Sender<Tap>) {
    let fd = file.as_raw_fd();
    let x_mt = eviocgabs(fd, ABS_MT_POSITION_X).ok().map(|a| (a.minimum, a.maximum));
    let x_ab = eviocgabs(fd, ABS_X).ok().map(|a| (a.minimum, a.maximum));
    let y_mt = eviocgabs(fd, ABS_MT_POSITION_Y).ok().map(|a| (a.minimum, a.maximum));
    let y_ab = eviocgabs(fd, ABS_Y).ok().map(|a| (a.minimum, a.maximum));

    let mut last_x = x_mt.or(x_ab).map(|r| r.0).unwrap_or(0);
    let mut last_y = y_mt.or(y_ab).map(|r| r.0).unwrap_or(0);
    let mut xrange = x_mt.or(x_ab).unwrap_or((0, 1023));
    let mut yrange = y_mt.or(y_ab).unwrap_or((0, 1023));

    let mut touching = false;
    let mut has_btn = false;
    let mut buf = vec![0u8; EVENT_SIZE * 64];

    loop {
        let n = match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        let mut off = 0;
        while off + EVENT_SIZE <= n {
            let e = &buf[off..off + EVENT_SIZE];
            off += EVENT_SIZE;
            let ty = u16::from_le_bytes([e[EVENT_SIZE - 8], e[EVENT_SIZE - 7]]);
            let code = u16::from_le_bytes([e[EVENT_SIZE - 6], e[EVENT_SIZE - 5]]);
            let value = i32::from_le_bytes([
                e[EVENT_SIZE - 4],
                e[EVENT_SIZE - 3],
                e[EVENT_SIZE - 2],
                e[EVENT_SIZE - 1],
            ]);
            match (ty, code) {
                (EV_ABS, ABS_MT_POSITION_X) => {
                    last_x = value;
                    if let Some(r) = x_mt {
                        xrange = r;
                    }
                }
                (EV_ABS, ABS_X) => {
                    last_x = value;
                    if x_mt.is_none() {
                        if let Some(r) = x_ab {
                            xrange = r;
                        }
                    }
                }
                (EV_ABS, ABS_MT_POSITION_Y) => {
                    last_y = value;
                    if let Some(r) = y_mt {
                        yrange = r;
                    }
                }
                (EV_ABS, ABS_Y) => {
                    last_y = value;
                    if y_mt.is_none() {
                        if let Some(r) = y_ab {
                            yrange = r;
                        }
                    }
                }
                (EV_ABS, ABS_MT_TRACKING_ID) => {
                    if value == -1 {
                        if touching && !has_btn {
                            touching = false;
                            emit(&tx, &opts, last_x, last_y, xrange, yrange);
                        }
                    } else {
                        touching = true;
                    }
                }
                (1, BTN_TOUCH) => {
                    has_btn = true;
                    if value == 0 {
                        if touching {
                            touching = false;
                            emit(&tx, &opts, last_x, last_y, xrange, yrange);
                        }
                    } else {
                        touching = true;
                    }
                }
                _ => {}
            }
        }
    }
}

fn norm(v: i32, r: (i32, i32)) -> f32 {
    if r.1 <= r.0 {
        return 0.5;
    }
    ((v - r.0) as f32 / (r.1 - r.0) as f32).clamp(0.0, 1.0)
}

fn emit(tx: &Sender<Tap>, opts: &TouchOptions, x: i32, y: i32, xr: (i32, i32), yr: (i32, i32)) {
    let mut fx = norm(x, xr);
    let mut fy = norm(y, yr);
    if opts.swap_xy {
        std::mem::swap(&mut fx, &mut fy);
    }
    if opts.invert_x {
        fx = 1.0 - fx;
    }
    if opts.invert_y {
        fy = 1.0 - fy;
    }
    let _ = tx.send(Tap { x: fx, y: fy });
}
