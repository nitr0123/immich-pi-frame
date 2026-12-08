# immich-pi-frame

A browserless digital photo frame for the **original Raspberry Pi Zero W**
(BCM2835, ARM1176, ARMv6/VFPv2, 512 MB). It shows your Immich favourites as a
slideshow, plays **Live Photo / video clips** (with HEVC handled by server-side
transcoding), and runs **diskless-friendly**: no browser, no X/Wayland, a single
small static binary that draws straight to the display via **KMS/DRM**.

> Status: builds as a static ARMv6 binary and passes unit tests. The KMS and
> video paths are written against the Linux DRM/V4L2 UAPI and compile for ARMv6
> with ABI-size checks, but must be validated on real hardware (see
> [Hardware validation](#hardware-validation)). This is a from-scratch client;
> it is not the private `immich-rust-kiosk` source.

## Why this design

- **ARMv6, not ARMv7.** `arm-unknown-linux-gnueabihf` and rustls/`ring` emit
  ARMv7/NEON code that SIGILLs on the Zero W. This project builds
  `arm-unknown-linux-musleabihf` with `-C target-cpu=arm1176jzf-s` and avoids
  `ring` entirely (HTTP by default; opt-in pure-Rust HTTPS via `--features https`).
- **No browser.** A Chromium/WPE kiosk is unusable on 512 MB and writes to the
  SD card constantly. This draws to DRM dumb buffers directly.
- **HEVC Live Photos.** The BCM2835 has **no HEVC decoder**. The Immich server
  transcodes HEVC → H.264; the Pi hardware-decodes H.264. See below.

## Build

Requires Rust (rustup) and network access for the musl cross toolchain.

```sh
./build.sh
# -> target/arm-unknown-linux-musleabihf/release/immich-pi-frame  (static, ARMv6)

./build.sh --features https   # same, plus pure-Rust TLS (see HTTPS below)
```

`build.sh` fetches `musl.cc/arm-linux-musleabihf-cross` into `.toolchain/`,
sets the linker/CC, and builds. Override `TOOLCHAIN_DIR` to reuse an existing
toolchain.

Host tests (x86_64, no hardware needed):

```sh
cargo test
```

> **VFP note:** the release profile is `panic = "abort"`, so no unwinding ever
> happens. Rust's bundled `libunwind.a` for this target still contains two
> context-save routines tagged VFPv3; because they are never executed, the
> binary runs correctly on the Zero W's VFPv2 core. All other objects (std,
> musl libc, libgcc, and this crate) are VFPv2/ARMv6 — verified with `readelf -A`.
> The final ELF tag may read `VFPv3` purely because of those two dead objects.

## Immich setup (required for Live Photos / HEVC)

1. Create a **read-only API key** (Account Settings → API Keys).
2. **Server-side transcoding** (Admin → System Settings → Video Transcoding):
   - **Video Codec:** `h264`
   - **Target resolution:** `720` (or lower for the Zero W)
   - **Transcode Policy:** **`all`** — this is the important one. The default
     `required` policy leaves HEVC untouched because HEVC is in the accepted
     codec list, so the Pi would get an undecodable stream. `all` forces
     HEVC → H.264.
3. The client requests `GET /api/assets/{id}/video/playback`, which serves the
   transcoded H.264 MP4. Live Photos expose a `livePhotoVideoId`; the client
   plays that motion clip after showing the still.

## Configuration (environment variables)

| Var | Default | Meaning |
| --- | --- | --- |
| `IMMICH_URL` | required | e.g. `http://192.168.1.10:2283` (no trailing slash) |
| `IMMICH_API_KEY` | required | one or more keys, comma-separated (favourites are merged) |
| `IMMICH_USERS` | – | display names per key, logs only |
| `FRAME_INTERVAL` | `60` | seconds per slide |
| `FRAME_FADE` | `0` | cross-fade seconds (`0` on the Zero W) |
| `FRAME_OFF` / `FRAME_ON` | – | night blanking window `HH:MM` (DPMS off) |
| `FRAME_SIZE` | auto | `WxH`; unset = connector's preferred mode |
| `FRAME_FACE_FOCUS` | `1` | bias crop toward faces (crop focus wiring pending) |
| `FRAME_ALBUMS` | – | reserved |
| `FRAME_HEADLESS` | `0` | `1` = no display (for testing) |
| `FRAME_VIDEO` | `1` | play Live Photo / video clips |
| `FRAME_GST` | `gst-launch-1.0` | GStreamer launcher |
| `FRAME_CLIP_TMP` | `/dev/shm/immich-clip.mp4` | clip scratch file (tmpfs) |
| `FRAME_REFRESH` | `21600` | re-fetch favourites every N seconds |
| `IMMICH_CA_FILE` | – | PEM bundle of extra CA(s) for a self-signed/private-CA HTTPS server (needs `--features https`) |

## HTTPS

The default build is plain HTTP (smallest binary, no TLS deps). To use HTTPS:

```sh
./build.sh --features https
```

This links **rustls with the pure-Rust `rustls-rustcrypto` provider** — no
`ring`/`aws-lc`/OpenSSL, all of which ship ARMv7 assembly that faults on the
Zero W's ARMv6 core. Certificate verification uses the Mozilla `webpki-roots`
bundle. For a **self-signed or private-CA** Immich, add its CA:

```sh
export IMMICH_CA_FILE=/etc/ssl/my-ca.pem
```

Caveats: `rustls-rustcrypto` is an *experimental* (functional, unaudited)
provider; prefer ECDSA certificates. If you need battle-tested TLS, run a tiny
**stunnel client** on the Pi (OpenSSL is portable to ARMv6) and point
`IMMICH_URL=http://127.0.0.1:2283` at it:

```ini
# /etc/stunnel/immich.conf
[immich]
client = yes
accept = 127.0.0.1:2283
connect = photos.example.com:443
verifyChain = yes
CApath = /etc/ssl/certs
```

## Install on the Pi

1. Flash **Alpine (diskless)** or Raspberry Pi OS Lite. Add
   [`packaging/config.txt.snippet`](packaging/config.txt.snippet) to the boot
   config (`usercfg.txt` on Alpine, `config.txt` on Pi OS).
2. Copy the binary to `/usr/local/bin/immich-pi-frame`.
3. **Alpine (OpenRC):**
   ```sh
   install -m755 packaging/immich-pi-frame.initd /etc/init.d/immich-pi-frame
   install -m644 packaging/immich-pi-frame.confd /etc/conf.d/immich-pi-frame
   $EDITOR /etc/conf.d/immich-pi-frame      # set URL + key
   rc-update add immich-pi-frame default
   rc-service immich-pi-frame start
   lbu commit -d                            # if diskless
   ```
   **Raspberry Pi OS (systemd):**
   ```sh
   install -m644 packaging/immich-pi-frame.service /etc/systemd/system/
   cp packaging/immich-pi-frame.confd /etc/immich-pi-frame.env   # set URL + key
   systemctl enable --now immich-pi-frame
   ```
4. Install GStreamer for video: `apk add gstreamer gst-plugins-base gst-plugins-good gst-plugins-bad`
   (Alpine) or `apt install gstreamer1.0-tools gstreamer1.0-plugins-{base,good,bad}`.

## Hardware validation

Because KMS/V4L2 cannot be emulated, run these on the actual Zero W:

```sh
# 1. logic + API only, no display:
FRAME_HEADLESS=1 IMMICH_URL=... IMMICH_API_KEY=... ./immich-pi-frame

# 2. real display (check /dev/dri/card0 exists):
ls -l /dev/dri/
IMMICH_URL=... IMMICH_API_KEY=... ./immich-pi-frame

# 3. confirm the hardware decoder exists:
ls -l /dev/video10         # bcm2835-codec H.264 decode
gst-inspect-1.0 v4l2h264dec
gst-inspect-1.0 kmssink

# 4. watch memory/temp during a soak:
free -m; vcgencmd measure_temp
```

Checklist: image fills the panel (no offset), no flicker between slides, clock
overlay legible, night blanking turns the panel off, a Live Photo plays its clip
then returns to the still, 24 h soak stays under ~120 MB RSS and <60 °C.

## Source layout

| File | Purpose |
| --- | --- |
| `src/main.rs` | scheduler loop: night window, pool, fetch, decode, present, video |
| `src/config.rs` | env-var config |
| `src/immich.rs` | Immich REST client (search/thumbnail/video playback) |
| `src/pool.rs` | shuffled no-repeat deck, dedupe across keys |
| `src/image.rs` | JPEG/WebP decode + cover-fit/face-bias scaling |
| `src/overlay.rs` | 5×7 bitmap-font clock |
| `src/display.rs` | `Display` trait + headless `NullDisplay` |
| `src/kms.rs` | raw-ioctl KMS/DRM backend (dumb buffers, SETCRTC, master handoff) |
| `src/video.rs` | Live Photo/video playback via GStreamer `kmssink` |
| `src/time.rs` | local time via libc, night-window math |
| `src/rng.rs` | xorshift64* PRNG |

## Known limitations

- Video uses GStreamer `kmssink` (not a pure-Rust V4L2→DRM-plane path). This is
  the reliable route on the Zero W and reuses the same hardware decoder.
- `FRAME_FACE_FOCUS` crop-biasing is plumbed into the scaler but not yet fed
  from Immich face data.
- HTTPS is an opt-in pure-Rust build (`--features https`); the default build is
  HTTP-only. `rustls-rustcrypto` is experimental — see the HTTPS section for the
  stunnel alternative.
- Audio is not played (Live Photo motion is silent in this client).

## License

MIT.
