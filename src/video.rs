use crate::config::DisplayMode;
use core::ffi::c_void;
use windows_sys::Win32::Graphics::Gdi::{PatBlt, BLACKNESS};
use std::path::Path;
use std::ptr::null_mut;
use std::time::Duration;

use windows::core::{Interface, GUID, HSTRING, PROPVARIANT};
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11Multithread, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFAttributes, IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaType,
    IMFSourceReader, MFCreateAttributes, MFCreateDXGIDeviceManager, MFCreateMediaType,
    MFCreateSourceReaderFromURL, MFMediaType_Video, MFShutdown, MFStartup, MFVideoArea,
    MFVideoFormat_RGB32, MFSTARTUP_NOSOCKET, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE,
    MF_MT_FRAME_RATE, MF_MT_GEOMETRIC_APERTURE, MF_MT_MAJOR_TYPE, MF_MT_MINIMUM_DISPLAY_APERTURE,
    MF_MT_SUBTYPE,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_D3D_MANAGER,
    MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetDC, ReleaseDC, SetStretchBltMode, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    COLORONCOLOR, DIB_RGB_COLORS, SRCCOPY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

pub struct VideoPlayer {
    hwnd: HWND,
    reader: Option<IMFSourceReader>,
    dxgi_manager: Option<IMFDXGIDeviceManager>,
    d3d_device: Option<ID3D11Device>,
    coded_h: u32,
    vis_w: u32,
    vis_h: u32,
    stride: i32,
    frame_duration: Option<Duration>,
    mf_started: bool,
}

fn frame_duration_from_ratio(packed: u64) -> Option<Duration> {
    let numerator = (packed >> 32) as u32;
    let denominator = packed as u32;
    (numerator != 0 && denominator != 0)
        .then(|| Duration::from_secs_f64(denominator as f64 / numerator as f64))
}

unsafe fn query_aperture(mt: &IMFMediaType) -> Option<(u32, u32)> {
    for key in [&MF_MT_MINIMUM_DISPLAY_APERTURE, &MF_MT_GEOMETRIC_APERTURE] {
        let mut blob = [0u8; std::mem::size_of::<MFVideoArea>()];
        let mut blob_size = 0u32;
        if mt.GetBlob(key, &mut blob, Some(&mut blob_size)).is_ok()
            && blob_size as usize >= std::mem::size_of::<MFVideoArea>()
        {
            let area = std::ptr::read_unaligned(blob.as_ptr() as *const MFVideoArea);
            if area.Area.cx > 0 && area.Area.cy > 0 {
                return Some((area.Area.cx as u32, area.Area.cy as u32));
            }
        }
    }
    None
}

unsafe fn query_video_format(reader: &IMFSourceReader) -> Result<(u32, u32, u32, i32), String> {
    let mt: IMFMediaType = reader
        .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
        .map_err(|e| format!("GetCurrentMediaType failed: {e}"))?;

    let packed_size = mt
        .GetUINT64(&MF_MT_FRAME_SIZE)
        .map_err(|e| format!("GetUINT64(MF_MT_FRAME_SIZE) failed: {e}"))?;
    let coded_w = (packed_size >> 32) as u32;
    let coded_h = (packed_size & 0xFFFF_FFFF) as u32;
    if coded_w == 0 || coded_h == 0 {
        return Err(format!("Invalid video frame size: {coded_w}x{coded_h}"));
    }

    let (vis_w, vis_h) = match query_aperture(&mt) {
        Some((w, h)) => (w.min(coded_w), h.min(coded_h)),
        None => (coded_w, if coded_h == 1088 { 1080 } else { coded_h }),
    };

    let stride = match mt.GetUINT32(&MF_MT_DEFAULT_STRIDE) {
        Ok(s) => s as i32,
        Err(_) => (coded_w as i32) * 4,
    };

    Ok((coded_h, vis_w, vis_h, stride))
}

unsafe fn create_d3d11_dxgi_manager() -> Option<(ID3D11Device, IMFDXGIDeviceManager)> {
    let mut device: Option<ID3D11Device> = None;
    let flags = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    D3D11CreateDevice(
        None,
        D3D_DRIVER_TYPE_HARDWARE,
        None,
        flags,
        None,
        D3D11_SDK_VERSION,
        Some(&mut device),
        None,
        None,
    )
    .ok()?;
    let device = device?;

    if let Ok(mt) = device.cast::<ID3D11Multithread>() {
        let _ = mt.SetMultithreadProtected(true);
    }

    let mut reset_token: u32 = 0;
    let mut manager: Option<IMFDXGIDeviceManager> = None;
    MFCreateDXGIDeviceManager(&mut reset_token, &mut manager).ok()?;
    let manager = manager?;
    manager.ResetDevice(&device, reset_token).ok()?;

    Some((device, manager))
}

unsafe fn open_reader(
    path: &Path,
    use_d3d_hw: bool,
) -> Result<
    (
        IMFSourceReader,
        Option<ID3D11Device>,
        Option<IMFDXGIDeviceManager>,
        u32,
        u32,
        u32,
        i32,
    ),
    String,
> {
    let mut attrs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attrs, 3).map_err(|e| format!("MFCreateAttributes failed: {e}"))?;
    let attrs = attrs.ok_or_else(|| "MFCreateAttributes returned None".to_string())?;

    let mut d3d_device: Option<ID3D11Device> = None;
    let mut dxgi_manager: Option<IMFDXGIDeviceManager> = None;

    if use_d3d_hw {
        let (device, manager) = create_d3d11_dxgi_manager()
            .ok_or_else(|| "create_d3d11_dxgi_manager failed".to_string())?;
        attrs
            .SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager)
            .map_err(|e| format!("SetUnknown(MF_SOURCE_READER_D3D_MANAGER) failed: {e}"))?;
        attrs
            .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)
            .map_err(|e| format!("SetUINT32(ENABLE_HARDWARE_TRANSFORMS) failed: {e}"))?;
        attrs
            .SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
            .map_err(|e| format!("SetUINT32(ENABLE_ADVANCED_VIDEO_PROCESSING) failed: {e}"))?;
        d3d_device = Some(device);
        dxgi_manager = Some(manager);
    } else {
        attrs
            .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
            .map_err(|e| format!("SetUINT32(ENABLE_VIDEO_PROCESSING) failed: {e}"))?;
        attrs
            .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)
            .map_err(|e| format!("SetUINT32(ENABLE_HARDWARE_TRANSFORMS) failed: {e}"))?;
    }

    let url = HSTRING::from(path.as_os_str());
    let reader: IMFSourceReader = MFCreateSourceReaderFromURL(&url, &attrs)
        .map_err(|e| format!("MFCreateSourceReaderFromURL failed: {e}"))?;

    reader
        .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
        .map_err(|e| format!("SetStreamSelection(ALL, false) failed: {e}"))?;
    reader
        .SetStreamSelection(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, true)
        .map_err(|e| format!("SetStreamSelection(FIRST_VIDEO, true) failed: {e}"))?;

    let mt: IMFMediaType =
        MFCreateMediaType().map_err(|e| format!("MFCreateMediaType failed: {e}"))?;
    mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
        .map_err(|e| format!("SetGUID(MF_MT_MAJOR_TYPE) failed: {e}"))?;
    mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
        .map_err(|e| format!("SetGUID(MF_MT_SUBTYPE) failed: {e}"))?;
    reader
        .SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &mt)
        .map_err(|e| format!("SetCurrentMediaType(RGB32) failed: {e}"))?;

    let (coded_h, vis_w, vis_h, stride) = query_video_format(&reader)?;
    Ok((
        reader,
        d3d_device,
        dxgi_manager,
        coded_h,
        vis_w,
        vis_h,
        stride,
    ))
}

impl VideoPlayer {
    pub fn open(hwnd: HWND, path: &Path) -> Result<Self, String> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if hr != S_OK && hr != S_FALSE && hr != RPC_E_CHANGED_MODE {
                return Err(format!("CoInitializeEx failed: {hr:?}"));
            }

            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)
                .map_err(|e| format!("MFStartup failed: {e}"))?;

            let mut player = Self {
                hwnd,
                reader: None,
                dxgi_manager: None,
                d3d_device: None,
                coded_h: 0,
                vis_w: 0,
                vis_h: 0,
                stride: 0,
                frame_duration: None,
                mf_started: true,
            };

            let (reader, d3d_device, dxgi_manager, coded_h, vis_w, vis_h, stride) =
                match open_reader(path, true) {
                    Ok(res) => res,
                    Err(_) => open_reader(path, false)?,
                };

            // shortcut: native FPS assumes a constant frame rate; use sample timestamps for variable-rate video.
            player.frame_duration = reader
                .GetNativeMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, 0)
                .ok()
                .and_then(|mt| mt.GetUINT64(&MF_MT_FRAME_RATE).ok())
                .and_then(frame_duration_from_ratio);
            player.reader = Some(reader);
            player.d3d_device = d3d_device;
            player.dxgi_manager = dxgi_manager;
            player.coded_h = coded_h;
            player.vis_w = vis_w;
            player.vis_h = vis_h;
            player.stride = stride;

            Ok(player)
        }
    }

    pub fn frame_duration(&self) -> Option<Duration> {
        self.frame_duration
    }

    unsafe fn blit_frame(&self, bits: *const c_void, pitch: i32, is_top_down: bool, mode: DisplayMode) {
        let mut rc: RECT = std::mem::zeroed();
        let (dst_w, dst_h) = if GetClientRect(self.hwnd, &mut rc) != 0
            && (rc.right - rc.left) > 0
            && (rc.bottom - rc.top) > 0
        {
            (rc.right - rc.left, rc.bottom - rc.top)
        } else {
            (self.vis_w as i32, self.vis_h as i32)
        };

        let hdc = GetDC(self.hwnd);
        if !hdc.is_null() {
            SetStretchBltMode(hdc, COLORONCOLOR);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = (pitch.unsigned_abs() / 4) as i32;
            bmi.bmiHeader.biHeight = if is_top_down {
                -(self.vis_h as i32)
            } else {
                self.vis_h as i32
            };
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;

            let source = [self.vis_w as f32, self.vis_h as f32];
            let [sx, sy] = mode.uv_scale(dst_w as u32, dst_h as u32, source);
            let w = ((dst_w as f32 / sx).round() as i32).clamp(1, dst_w);
            let h = ((dst_h as f32 / sy).round() as i32).clamp(1, dst_h);
            let x = (dst_w - w) / 2;
            let y = (dst_h - h) / 2;
            if w < dst_w {
                PatBlt(hdc, 0, 0, x, dst_h, BLACKNESS);
                PatBlt(hdc, x + w, 0, dst_w - x - w, dst_h, BLACKNESS);
            }
            if h < dst_h {
                PatBlt(hdc, 0, 0, dst_w, y, BLACKNESS);
                PatBlt(hdc, 0, y + h, dst_w, dst_h - y - h, BLACKNESS);
            }
            let crop_w = ((source[0] * sx).round() as i32).clamp(1, self.vis_w as i32);
            let crop_h = ((source[1] * sy).round() as i32).clamp(1, self.vis_h as i32);
            StretchDIBits(
                hdc,
                x,
                y,
                w,
                h,
                (self.vis_w as i32 - crop_w) / 2,
                (self.vis_h as i32 - crop_h) / 2,
                crop_w,
                crop_h,
                bits,
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            ReleaseDC(self.hwnd, hdc);
        }
    }

    pub fn render_next_frame(&mut self, mode: DisplayMode) -> Result<(), String> {
        let reader = self
            .reader
            .as_ref()
            .ok_or_else(|| "VideoPlayer reader is not initialized".to_string())?;

        unsafe {
            for _ in 0..4 {
                let mut flags: u32 = 0;
                let mut sample = None;
                reader
                    .ReadSample(
                        MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                        0,
                        None,
                        Some(&mut flags),
                        None,
                        Some(&mut sample),
                    )
                    .map_err(|e| format!("ReadSample failed: {e}"))?;

                if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    let pos = PROPVARIANT::from(0i64);
                    reader
                        .SetCurrentPosition(&GUID::zeroed(), &pos)
                        .map_err(|e| format!("SetCurrentPosition(0) failed: {e}"))?;
                    continue;
                }

                if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0 {
                    let (ch, vw, vh, s) = query_video_format(reader)?;
                    self.coded_h = ch;
                    self.vis_w = vw;
                    self.vis_h = vh;
                    self.stride = s;
                }

                if let Some(sample) = sample {
                    let buffer: IMFMediaBuffer = if sample.GetBufferCount().unwrap_or(0) == 1 {
                        sample
                            .GetBufferByIndex(0)
                            .map_err(|e| format!("GetBufferByIndex(0) failed: {e}"))?
                    } else {
                        sample
                            .ConvertToContiguousBuffer()
                            .map_err(|e| format!("ConvertToContiguousBuffer failed: {e}"))?
                    };

                    if let Ok(buf2d) = buffer.cast::<IMF2DBuffer>() {
                        let mut scanline0: *mut u8 = null_mut();
                        let mut pitch: i32 = 0;
                        if buf2d.Lock2D(&mut scanline0, &mut pitch).is_ok() {
                            if !scanline0.is_null() && pitch != 0 {
                                if pitch > 0 {
                                    self.blit_frame(scanline0 as *const c_void, pitch, true, mode);
                                } else {
                                    let bottom_ptr = scanline0
                                        .offset((self.vis_h as isize - 1) * (pitch as isize));
                                    self.blit_frame(bottom_ptr as *const c_void, pitch, false, mode);
                                }
                            }
                            let _ = buf2d.Unlock2D();
                            return Ok(());
                        }
                    }

                    let mut data_ptr: *mut u8 = null_mut();
                    let mut cur_len: u32 = 0;
                    buffer
                        .Lock(&mut data_ptr, None, Some(&mut cur_len))
                        .map_err(|e| format!("IMFMediaBuffer::Lock failed: {e}"))?;

                    let pitch = self.stride;
                    let required = pitch.unsigned_abs().saturating_mul(self.vis_h);
                    if !data_ptr.is_null() && cur_len >= required && pitch != 0 {
                        if pitch > 0 {
                            self.blit_frame(data_ptr as *const c_void, pitch, true, mode);
                        } else {
                            let skip_rows = self.coded_h.saturating_sub(self.vis_h) as usize;
                            let row_bytes = pitch.unsigned_abs() as usize;
                            let bottom_ptr = data_ptr.add(skip_rows * row_bytes);
                            self.blit_frame(bottom_ptr as *const c_void, pitch, false, mode);
                        }
                    }

                    let _ = buffer.Unlock();
                    return Ok(());
                }
            }
        }

        Ok(())
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.reader = None;
        self.dxgi_manager = None;
        self.d3d_device = None;
        if self.mf_started {
            unsafe {
                let _ = MFShutdown();
            }
            self.mf_started = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::frame_duration_from_ratio;
    use std::time::Duration;

    #[test]
    fn reads_media_foundation_frame_rate_ratio() {
        assert_eq!(
            frame_duration_from_ratio((60u64 << 32) | 1),
            Some(Duration::from_nanos(16_666_667))
        );
        assert_eq!(
            frame_duration_from_ratio((60_000u64 << 32) | 1001),
            Some(Duration::from_nanos(16_683_333))
        );
        assert_eq!(frame_duration_from_ratio(0), None);
    }
}
