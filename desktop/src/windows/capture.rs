// SPDX-License-Identifier: MIT
//! A single explicit diagnostic. No desktop fallback, file of pixels, model,
//! clipboard, pointer event or Tauri command returning image data.
use super::{access, displays, Display};
use crate::{
    audit::{directory, token},
    dispatch::read_output,
    permissions,
    proof::*,
    root, work, Session,
};
use serde::Serialize;
use std::{
    fs,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use tauri::State;
use windows_api::{
    core::{factory, Interface},
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
            GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{HMODULE, HWND, POINT, RECT},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::*,
            Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGIDevice, DXGI_ERROR_WAS_STILL_DRAWING},
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
            RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
        },
        UI::{
            HiDpi::{
                GetDpiForWindow, SetThreadDpiAwarenessContext,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
            Input::KeyboardAndMouse::{GetAsyncKeyState, IsWindowEnabled},
            WindowsAndMessaging::*,
        },
    },
};
use zeroize::Zeroizing;
const STOP: &str = "Capture stopped. No frame was released.";
const CHANGED: &str =
    "Activate the selected window, keep it fully visible on the chosen display, and retry.";
const PROTECTED: &str = "This window cannot be checked for capture protection or is protected.";
const UNAVAILABLE: &str =
    "Windows did not provide a supported frame. No desktop capture was attempted.";
const BOUNDS: &str = "Keep the whole window on one display and below 4.2 megapixels.";
const MAX_PIXELS: u32 = 4_194_304;

fn win<T>(result: windows_api::core::Result<T>) -> Result<T> {
    result.map_err(|_| UNAVAILABLE.into())
}
fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) || unsafe { GetAsyncKeyState(27) } < 0 {
        Err(STOP.into())
    } else {
        Ok(())
    }
}
fn require(ok: bool, error: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(error.into())
    }
}
fn size(r: RECT, d: &Display) -> Result<(u32, u32)> {
    let w = r.right.checked_sub(r.left).ok_or(BOUNDS)?;
    let h = r.bottom.checked_sub(r.top).ok_or(BOUNDS)?;
    require(
        (100..=4096).contains(&w) && (60..=4096).contains(&h) && w * h <= MAX_PIXELS as i32,
        BOUNDS,
    )?;
    require(
        d.contains(r.left, r.top) && d.contains(r.right - 1, r.bottom - 1),
        BOUNDS,
    )?;
    Ok((w as u32, h as u32))
}
fn overlap(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}
fn cloak(hwnd: HWND) -> Result<bool> {
    let mut flags = 0u32;
    // SAFETY: attribute returns one DWORD, never any text or pixels.
    win(unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut flags as *mut u32).cast(), 4) })?;
    Ok(flags != 0)
}
fn area(hwnd: HWND) -> Result<RECT> {
    let mut rect = RECT::default();
    // DWM supplies physical visible bounds, excluding invisible resize borders.
    win(unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut rect as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    })?;
    Ok(rect)
}
fn clear(hwnd: HWND, rect: RECT) -> Result<()> {
    // Traverse from the top of the z-order down. Hidden/disabled overlays
    // cannot be reliably distinguished by WindowFromPoint alone. Stop on
    // ambiguous geometry, an overlapping popup, traversal failure or a loop.
    let mut current = unsafe { GetTopWindow(None) }.map_err(|_| CHANGED)?;
    for _ in 0..512 {
        if current == hwnd {
            for fx in [1, 5, 9] {
                for fy in [1, 5, 9] {
                    let p = POINT {
                        x: rect.left + (rect.right - rect.left) * fx / 10,
                        y: rect.top + (rect.bottom - rect.top) * fy / 10,
                    };
                    require(
                        unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) } == hwnd,
                        CHANGED,
                    )?;
                }
            }
            return Ok(());
        }
        if unsafe { IsWindowVisible(current).as_bool() && !IsIconic(current).as_bool() }
            && !cloak(current)?
        {
            require(!overlap(area(current)?, rect), CHANGED)?;
        }
        current = unsafe { GetWindow(current, GW_HWNDNEXT) }.map_err(|_| CHANGED)?;
    }
    Err(CHANGED.into())
}
struct Window<'a> {
    hwnd: HWND,
    pid: u32,
    display: &'a Display,
    stop: &'a AtomicBool,
}
impl Window<'_> {
    fn active(&self) -> Result<()> {
        check(self.stop)?;
        let mut pid = 0;
        let h = self.hwnd;
        // No activation request. If the user switches away, the sample fails.
        require(
            unsafe {
                GetForegroundWindow() == h
                    && GetWindowThreadProcessId(h, Some(&mut pid)) != 0
                    && pid == self.pid
                    && IsWindowVisible(h).as_bool()
                    && IsWindowEnabled(h).as_bool()
                    && !IsIconic(h).as_bool()
                    && GetAncestor(h, GA_ROOT) == h
            },
            CHANGED,
        )
    }
    fn verify(&self) -> Result<(RECT, u32)> {
        self.active()?;
        let h = self.hwnd;
        let dpi = unsafe { GetDpiForWindow(h) };
        require(!cloak(h)? && (72..=480).contains(&dpi), CHANGED)?;
        let mut affinity = u32::MAX;
        require(
            unsafe { GetWindowDisplayAffinity(h, &mut affinity) }.is_ok() && affinity == 0,
            PROTECTED,
        )?;
        let rect = area(h)?;
        size(rect, self.display)?;
        clear(h, rect)?;
        self.active()?;
        Ok((rect, dpi))
    }
    fn wait(&self) -> Result<()> {
        let t = Instant::now();
        while unsafe { GetForegroundWindow() } != self.hwnd {
            check(self.stop)?;
            require(t.elapsed() < Duration::from_secs(10), CHANGED)?;
            thread::sleep(Duration::from_millis(20));
        }
        self.active()
    }
}

struct ThreadContext;
impl Drop for ThreadContext {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
fn initialize() -> Result<ThreadContext> {
    // Called solely on our dedicated short-lived capture thread.
    require(
        !unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
            .0
            .is_null(),
        UNAVAILABLE,
    )?;
    win(unsafe { RoInitialize(RO_INIT_MULTITHREADED) })?;
    Ok(ThreadContext)
}
struct Device {
    native: ID3D11Device,
    context: ID3D11DeviceContext,
    runtime: IDirect3DDevice,
}
fn device() -> Result<Device> {
    for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let (mut native, mut context) = (None, None);
        // SAFETY: owned output handles, automatic feature-level negotiation.
        if unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut native),
                None,
                Some(&mut context),
            )
        }
        .is_err()
        {
            continue;
        }
        let native = native.ok_or(UNAVAILABLE)?;
        let dxgi: IDXGIDevice = win(native.cast())?;
        let wrapped = win(unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) })?;
        return Ok(Device {
            native,
            context: context.ok_or(UNAVAILABLE)?,
            runtime: win(wrapped.cast())?,
        });
    }
    Err(UNAVAILABLE.into())
}

struct Pool(Direct3D11CaptureFramePool);
struct Capture(GraphicsCaptureSession);
struct Sample(Direct3D11CaptureFrame);
impl Drop for Pool {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
impl Drop for Sample {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
struct Mapped<'a> {
    device: &'a Device,
    texture: &'a ID3D11Texture2D,
}
impl Drop for Mapped<'_> {
    fn drop(&mut self) {
        unsafe { self.device.context.Unmap(self.texture, 0) }
    }
}
struct Frame {
    width: u32,
    height: u32,
    rgba: Zeroizing<Vec<u8>>,
}

fn stride(w: u32, h: u32, pitch: u32) -> Result<(usize, usize)> {
    require(
        (100..=4096).contains(&w) && (60..=4096).contains(&h) && w * h <= MAX_PIXELS,
        BOUNDS,
    )?;
    require((w * 4..=65536).contains(&pitch), UNAVAILABLE)?;
    Ok((w as usize * 4, pitch as usize))
}
fn read_frame(
    device: &Device,
    frame: &Sample,
    width: u32,
    height: u32,
    window: &Window<'_>,
) -> Result<Frame> {
    let actual = win(frame.0.ContentSize())?;
    require(
        actual.Width == width as i32 && actual.Height == height as i32,
        CHANGED,
    )?;
    let surface = win(frame.0.Surface())?;
    let interop: IDirect3DDxgiInterfaceAccess = win(surface.cast())?;
    let source: ID3D11Texture2D = win(unsafe { interop.GetInterface() })?;
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    unsafe { source.GetDesc(&mut desc) };
    require(
        desc.Width == width
            && desc.Height == height
            && desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM
            && desc.ArraySize == 1
            && desc.MipLevels == 1
            && desc.SampleDesc.Count == 1,
        UNAVAILABLE,
    )?;
    let staging = D3D11_TEXTURE2D_DESC {
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
        ..desc
    };
    let mut texture = None;
    win(unsafe {
        device
            .native
            .CreateTexture2D(&staging, None, Some(&mut texture))
    })?;
    let texture = texture.ok_or(UNAVAILABLE)?;
    unsafe {
        device.context.CopyResource(&texture, &source);
        device.context.Flush();
    }
    let mut map = D3D11_MAPPED_SUBRESOURCE::default();
    let start = Instant::now();
    loop {
        window.active()?;
        match unsafe {
            device.context.Map(
                &texture,
                0,
                D3D11_MAP_READ,
                D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                Some(&mut map),
            )
        } {
            Ok(()) => break,
            Err(e)
                if e.code() == DXGI_ERROR_WAS_STILL_DRAWING
                    && start.elapsed() < Duration::from_millis(800) =>
            {
                thread::sleep(Duration::from_millis(4))
            }
            Err(_) => return Err(UNAVAILABLE.into()),
        }
    }
    let _mapping = Mapped {
        device,
        texture: &texture,
    };
    let (row, pitch) = stride(width, height, map.RowPitch)?;
    require(!map.pData.is_null(), UNAVAILABLE)?;
    let mut rgba = Zeroizing::new(vec![0; row * height as usize]);
    let mut opaque = 0usize;
    let (mut low, mut high) = (255u8, 0u8);
    for y in 0..height as usize {
        if y % 64 == 0 {
            window.active()?
        }
        // SAFETY: texture dimensions and format match the approved frame.
        // Each mapped row has at least row bytes. Never copy compositor padding.
        let bytes =
            unsafe { std::slice::from_raw_parts(map.pData.cast::<u8>().add(y * pitch), row) };
        for (src, dst) in bytes
            .chunks_exact(4)
            .zip(rgba[y * row..(y + 1) * row].chunks_exact_mut(4))
        {
            if src[3] == 255 {
                dst.copy_from_slice(&[src[2], src[1], src[0], 255]);
                opaque += 1;
                low = low.min(src[1]);
                high = high.max(src[1]);
            }
        }
    }
    require(
        opaque * 10 >= width as usize * height as usize * 9 && high.saturating_sub(low) > 8,
        PROTECTED,
    )?;
    Ok(Frame {
        width,
        height,
        rgba,
    })
}

fn one(window: &Window<'_>, expected: (RECT, u32)) -> Result<Frame> {
    let (width, height) = size(expected.0, window.display)?;
    require(win(GraphicsCaptureSession::IsSupported())?, UNAVAILABLE)?;
    let device = device()?;
    let interop: IGraphicsCaptureItemInterop =
        win(factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>())?;
    require(window.verify()? == expected, CHANGED)?;
    // Only this exact HWND ever enters WGC. No monitor, desktop duplication,
    // PrintWindow, screen DC, system picker or fallback capture route.
    let item: GraphicsCaptureItem = win(unsafe { interop.CreateForWindow(window.hwnd) })?;
    let dims = win(item.Size())?;
    require(
        dims.Width == width as i32 && dims.Height == height as i32,
        BOUNDS,
    )?;
    let pool = Pool(win(Direct3D11CaptureFramePool::CreateFreeThreaded(
        &device.runtime,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        1,
        dims,
    ))?);
    let session = Capture(win(pool.0.CreateCaptureSession(&item))?);
    win(session.0.SetIsCursorCaptureEnabled(false))?;
    require(!win(session.0.IsCursorCaptureEnabled())?, UNAVAILABLE)?;
    if session.0.IncludeSecondaryWindows().is_ok() {
        win(session.0.SetIncludeSecondaryWindows(false))?;
        require(!win(session.0.IncludeSecondaryWindows())?, UNAVAILABLE)?;
    }
    require(window.verify()? == expected, CHANGED)?;
    win(session.0.StartCapture())?;
    let t = Instant::now();
    let sample = loop {
        window.active()?;
        require(t.elapsed() < Duration::from_millis(2200), UNAVAILABLE)?;
        if let Ok(frame) = pool.0.TryGetNextFrame() {
            break Sample(frame);
        }
        thread::sleep(Duration::from_millis(10));
    };
    // End acquisition before CPU readback. Exactly one sample is accepted.
    drop(session);
    require(window.verify()? == expected, CHANGED)?;
    let data = read_frame(&device, &sample, width, height, window)?;
    require(window.verify()? == expected, CHANGED)?;
    Ok(data)
}
const LIMIT: &str =
    "Window diagnostics currently support only eligible Calculator, Clock and Paint windows.";
const POLICY: &str =
    "window-frame.v1:approved:visible:foreground:one-sample:native-hash-only:no-input";
fn approved_app(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "calculatorapp" | "calculator" | "time" | "clock" | "mspaint" | "paint"
    )
}
#[derive(Serialize)]
pub struct Report {
    pub anchor: Anchor,
    pub app: String,
    pub width: u32,
    pub height: u32,
    pub sha256: String,
    pub message: String,
}
#[derive(PartialEq, Eq)]
struct Selection {
    display: Display,
    pin: String,
    app: String,
    pid: u32,
    hwnd: isize,
}
impl Selection {
    fn from_target(t: &crate::Task, target: &str) -> Result<Self> {
        let (display, pin, app, pid, hwnd) = t.access.capture_selection(&t.displays, target)?;
        require(approved_app(&app), LIMIT)?;
        require(hwnd > 0 && pid != 0 && pid != std::process::id(), CHANGED)?;
        Ok(Self {
            display,
            pin,
            app,
            pid,
            hwnd,
        })
    }
    fn prompt(&self) -> String {
        format!("Check one visible {} window on {}?\n\nWindows will capture one frame of this application. SwarmOS will check it locally, discard its pixels and keep a signed receipt with the size and image digest. No image goes to a model, network, clipboard or file. No control will be operated.\n\nOnly approve if the entire window contains no sensitive content. After approval, switch to that window within 10 seconds and keep it fully visible. Press Escape to cancel.",self.app,self.display.id)
    }
    fn measure(&self, stop: &AtomicBool) -> Result<(u32, u32, String)> {
        let _thread = initialize()?;
        let window = Window {
            hwnd: HWND(self.hwnd as _),
            pid: self.pid,
            display: &self.display,
            stop,
        };
        window.wait()?;
        let expected = window.verify()?;
        // Both checks bind the same exact process, start time, image, caption,
        // class, desktop handle, physical rectangle and approved display pin.
        access::capture_check(&self.display, &self.pin, stop)?;
        require(window.verify()? == expected, CHANGED)?;
        let image = one(&window, expected)?;
        let metadata = (image.width, image.height, hash(image.rgba.as_slice()));
        drop(image);
        access::capture_check(&self.display, &self.pin, stop)?;
        require(window.verify()? == expected, CHANGED)?;
        Ok(metadata)
    }
}
#[tauri::command]
pub async fn capture_once(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    target: String,
) -> Result<Report> {
    work(state,move|t,stop|{
        check(stop)?;
        let pick=Selection::from_target(t,&target)?;
        require(displays()?==t.displays,CHANGED)?;
        let focus=super::focus::acquire(stop)?;
        permissions::approve_leased(&focus,&app,"Check one window frame?",&pick.prompt(),stop)?;
        check(stop)?;
        require(Selection::from_target(t,&target)?==pick&&displays()?==t.displays,CHANGED)?;
        let base=root(&app)?;
        let run=token();
        let dir=base.join(format!("capture-{run}"));
        let manifest=bytes(&(POLICY,&run,&pick.pin,hash(bytes(&pick.display)?),option_env!("SWARM_HOST_SHA256")))?;
        let bind=hash(&manifest);
        let policy=hash(POLICY);
        fs::create_dir(&dir).map_err(|_|"Cannot create a fresh diagnostic receipt.")?;
        directory(&dir)?;
        create(&dir.join("plan.json"),&manifest)?;
        let file=dir.join("receipts.jsonl");
        let mut chain=Chain::new(&file,&run,&hash(rand::random::<[u8;32]>()),identity(&base)?)?;
        chain.record(&bind,&policy,&pick.pin,&pick.pin,"capture.approve","prepared","none")?;
        // Only dimensions and the digest cross the worker boundary.
        let result=thread::scope(|s|s.spawn(||pick.measure(stop)).join().map_err(|_|UNAVAILABLE.to_string())?)
            .and_then(|result|{
                check(stop)?;
                require(Selection::from_target(t,&target)?==pick&&displays()?==t.displays,CHANGED)?;
                Ok(result)
            });
        let (status,post)=match &result{
            Ok(metadata)=>("observed",hash(bytes(metadata)?)),
            Err(_)=>("failed",pick.pin.clone()),
        };
        chain.record(&bind,&policy,&pick.pin,&post,"capture.frame",status,"none")?;
        let anchor=chain.anchor.clone();drop(chain);
        verify(&read_output(&file,65536)?,&anchor)?;
        require(hash(read_output(&dir.join("plan.json"),16384)?)==bind,CHANGED)?;
        create(&dir.join("anchor.json"),&bytes(&anchor)?)?;
        let (width,height,sha256)=result?;
        Ok(Report{anchor,app:pick.app,width,height,sha256,
            message:"One Windows frame checked locally. Its pixels were discarded. No model or app control was used.".into()})
    }).await
}
#[cfg(test)]
mod tests {
    use super::*;
    fn monitor() -> Display {
        serde_json::from_str(r#"{"id":"\\\\.\\DISPLAY2","x":-4096,"y":-180,"width":4096,"height":2160,"primary":false,"dpi":144}"#).unwrap()
    }
    #[test]
    fn signed_physical_bounds() {
        let display = monitor();
        let r = RECT {
            left: -4096,
            top: -180,
            right: -3072,
            bottom: 844,
        };
        assert_eq!(size(r, &display).unwrap(), (1024, 1024));
        for bad in [
            RECT { left: -4097, ..r },
            RECT { top: -181, ..r },
            RECT { right: 1, ..r },
            RECT { right: -4096, ..r },
            RECT {
                left: i32::MIN,
                ..r
            },
            RECT {
                right: 0,
                bottom: 1900,
                ..r
            },
        ] {
            assert!(size(bad, &display).is_err());
        }
        assert!(!overlap(
            r,
            RECT {
                left: -3072,
                right: -2500,
                ..r
            }
        ));
        assert!(overlap(
            r,
            RECT {
                left: -3073,
                right: -2500,
                ..r
            }
        ));
    }
    #[test]
    fn strict_row_pitch_and_budget() {
        assert_eq!(stride(488, 313, 2048).unwrap(), (1952, 2048));
        for (w, h, pitch) in [
            (0, 313, 2048),
            (488, 313, 1900),
            (488, 313, u32::MAX),
            (4096, 1800, 16384),
            (u32::MAX, 99, 128),
        ] {
            assert!(stride(w, h, pitch).is_err());
        }
    }
    #[test]
    fn no_arbitrary_app_or_input() {
        for name in ["CalculatorApp", "MSPaint", "Time"] {
            assert!(approved_app(name))
        }
        for name in [
            "Calculator.exe",
            "Calculator ",
            "word",
            "edge",
            "Notes",
            "Clock /x",
            "calc.exe",
            "",
        ] {
            assert!(!approved_app(name))
        }
        assert!(check(&AtomicBool::new(true)).is_err());
    }
}
