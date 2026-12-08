//! Display abstraction. `NullDisplay` is used for headless/testing; the real
//! KMS/DRM backend lives in `kms`.

use std::io;

use crate::image::Rgb;

pub trait Display {
    fn size(&self) -> (u32, u32);
    fn present(&mut self, img: &Rgb) -> io::Result<()>;
    fn blank(&mut self, blank: bool) -> io::Result<()>;

    /// Cross-fade previous -> new. Default: just show the new frame.
    fn cross_fade(&mut self, _prev: &Rgb, new: &Rgb, _secs: f32) -> io::Result<()> {
        self.present(new)
    }

    /// GPU-scaled photo on an overlay plane. Returns Ok(true) if the GPU handled it.
    fn gpu_photo(&mut self, _img: &Rgb) -> io::Result<bool> {
        Ok(false)
    }

    /// Hide any GPU photo overlay plane.
    fn gpu_photo_clear(&mut self) {}

    /// Hand the display over to an external renderer (e.g. GStreamer's kmssink
    /// for video). Default: nothing to release.
    fn release_for_external(&mut self) -> io::Result<()> {
        Ok(())
    }

    /// Reclaim the display and restore the last frame after an external
    /// renderer has finished.
    fn resume_after_external(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub struct NullDisplay {
    width: u32,
    height: u32,
    presents: u64,
    blanked: bool,
}

impl NullDisplay {
    pub fn new(width: u32, height: u32) -> Self {
        NullDisplay {
            width,
            height,
            presents: 0,
            blanked: false,
        }
    }

    pub fn present_count(&self) -> u64 {
        self.presents
    }

    pub fn is_blanked(&self) -> bool {
        self.blanked
    }
}

impl Display for NullDisplay {
    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn present(&mut self, _img: &Rgb) -> io::Result<()> {
        self.presents += 1;
        Ok(())
    }

    fn blank(&mut self, blank: bool) -> io::Result<()> {
        self.blanked = blank;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_display_tracks_state() {
        let mut d = NullDisplay::new(64, 32);
        assert_eq!(d.size(), (64, 32));
        assert_eq!(d.present_count(), 0);
        let img = Rgb::new(64, 32);
        d.present(&img).unwrap();
        d.present(&img).unwrap();
        assert_eq!(d.present_count(), 2);
        d.blank(true).unwrap();
        assert!(d.is_blanked());
    }
}
