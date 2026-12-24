//! Windows Raw Input collector for the keyboard/mouse statistics page.
//!
//! A dedicated thread owns a message-only window. It counts input in memory and
//! flushes aggregated batches to `input.db`, so no key content, input history or
//! foreground application is ever stored. The listener is independent from the
//! foreground-window tracker: it still receives input while Tai is in the tray.
//!
//! Limits worth knowing: input is only observed while Tai is running and awake.
//! Mouse distance is an estimate from pointer travel and the system DPI, not a
//! measurement of the physical surface or of a mouse's sensor CPI.

use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use chrono::Local;
use windows_sys::w;
use windows_sys::Win32::Foundation::{GetLastError, POINT};
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, KillTimer,
    SetTimer, HWND_MESSAGE, MSG, RI_KEY_BREAK, RI_KEY_E0, RI_MOUSE_HWHEEL,
    RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_DOWN,
    RI_MOUSE_WHEEL,
};

use crate::input_stats::{ClickButton, InputBatch, InputStore, InputTracker, VK_NUMPAD_ENTER};
use crate::session::State as TrackState;
use crate::tracker::Shared;

const RI_MOUSE_BUTTON_4_DOWN: u16 = 0x0040;
const RI_MOUSE_BUTTON_5_DOWN: u16 = 0x0100;
const HID_USAGE_PAGE_GENERIC: u16 = 0x01;
const HID_USAGE_GENERIC_MOUSE: u16 = 0x02;
const HID_USAGE_GENERIC_KEYBOARD: u16 = 0x06;
const FLUSH_INTERVAL: Duration = Duration::from_secs(2);
const TIMER_ID: usize = 1;
const TIMER_MS: u32 = 100;
/// A jump larger than this between two samples is treated as a cursor teleport
/// (display switch, remote desktop, unlock), not as miles moved by the mouse.
const MAX_SAMPLE_JUMP_PX: f64 = 2000.0;

/// Owns the collector thread. Dropping the handle stops it and flushes the last
/// aggregate batch; the Tauri shell may also call [`stop`] explicitly on exit.
pub struct InputCollector {
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl InputCollector {
    /// Starts the message-only Raw Input sink. It must be called after the
    /// single-instance check. Returns an error if the sink cannot register, in
    /// which case the caller may keep Tai running without the input page.
    pub fn start(shared: Arc<Shared>, store: Arc<InputStore>) -> Result<Self> {
        let shutdown = Arc::new(AtomicBool::new(false));
        let stop = shutdown.clone();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let thread = thread::Builder::new()
            .name("tai-input".to_string())
            .spawn(move || {
                let result = run(shared, store, shutdown, ready_tx.clone());
                if let Err(error) = result {
                    let message = format!("{error:#}");
                    let _ = ready_tx.try_send(Err(message.clone()));
                    log::warn!("input stats collector stopped with an error: {message}");
                }
            })
            .context("spawn tai-input collector thread")?;

        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self {
                shutdown: stop,
                thread: Some(thread),
            }),
            Ok(Err(message)) => {
                stop.store(true, Ordering::SeqCst);
                let _ = thread.join();
                Err(anyhow!("input stats unavailable: {message}"))
            }
            Err(error) => {
                stop.store(true, Ordering::SeqCst);
                let _ = thread.join();
                Err(anyhow!(
                    "input stats collector did not become ready: {error}"
                ))
            }
        }
    }

    /// Stops the listener and flushes the last partial batch before returning.
    pub fn stop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                log::warn!("input stats collector thread panicked");
            }
        }
    }
}

impl Drop for InputCollector {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What the WndProc sees, reduced to the values we use for counting.
#[derive(Debug)]
enum RawEvent {
    Key {
        vk: u16,
        pressed: bool,
    },
    Mouse {
        button_flags: u16,
        wheel_delta: i32,
        moved: bool,
    },
}

fn run(
    shared: Arc<Shared>,
    store: Arc<InputStore>,
    shutdown: Arc<AtomicBool>,
    ready: mpsc::SyncSender<Result<(), String>>,
) -> Result<()> {
    // SAFETY: the message-only window is used only on this thread until it is
    // destroyed below; the raw input buffer is zeroed and sized for RAWINPUT.
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            w!("STATIC"),
            w!("TaiInputSink"),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err(anyhow!("CreateWindowExW failed: {}", last_error()));
        }
        let devices = [
            RAWINPUTDEVICE {
                usUsagePage: HID_USAGE_PAGE_GENERIC,
                usUsage: HID_USAGE_GENERIC_KEYBOARD,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            },
            RAWINPUTDEVICE {
                usUsagePage: HID_USAGE_PAGE_GENERIC,
                usUsage: HID_USAGE_GENERIC_MOUSE,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            },
        ];
        if RegisterRawInputDevices(
            devices.as_ptr(),
            devices.len() as u32,
            size_of::<RAWINPUTDEVICE>() as u32,
        ) == 0
        {
            let error = last_error();
            DestroyWindow(hwnd);
            return Err(anyhow!("RegisterRawInputDevices failed: {error}"));
        }
        if SetTimer(hwnd, TIMER_ID, TIMER_MS, None) == 0 {
            let error = last_error();
            DestroyWindow(hwnd);
            return Err(anyhow!("SetTimer failed: {error}"));
        }
        // From here on startup succeeded; later errors are simply logged.
        let _ = ready.send(Ok(()));

        let dpi = GetDpiForSystem();
        let mm_per_px = 25.4 / f64::from(if dpi == 0 { 96 } else { dpi });
        let mut tracker = InputTracker::new();
        let mut last_cursor: Option<(i32, i32)> = None;
        let mut last_active: Option<bool> = None;
        let mut last_flush = Instant::now();
        let mut failing_flush = false;
        let mut msg: MSG = std::mem::zeroed();

        loop {
            let received = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if received <= 0 {
                if received < 0 {
                    log::warn!("input stats message loop ended: {}", last_error());
                }
                break;
            }
            if msg.message == 0x00FF
            /* WM_INPUT */
            {
                // Deliberately read the raw data while this WM_INPUT is being
                // handled (RID_INPUT does not require the RIM_INPUT cleanup path).
                let mut raw: RAWINPUT = std::mem::zeroed();
                let mut size = size_of::<RAWINPUT>() as u32;
                let copied = GetRawInputData(
                    msg.lParam as _,
                    RID_INPUT,
                    &mut raw as *mut _ as *mut _,
                    &mut size,
                    size_of::<RAWINPUTHEADER>() as u32,
                );
                if copied != u32::MAX && copied != 0 {
                    let event = decode_raw(&raw);
                    let active = recording_now(&shared);
                    if last_active != Some(active) {
                        tracker.set_active(active);
                        if active {
                            // Do not turn cursor movement while away into distance.
                            last_cursor = None;
                        }
                        last_active = Some(active);
                    }
                    match event {
                        Some(RawEvent::Key { vk, pressed }) => {
                            tracker.key_event(vk, pressed, Local::now());
                        }
                        Some(RawEvent::Mouse {
                            button_flags,
                            wheel_delta,
                            moved,
                        }) => {
                            // A single Raw Input packet can carry a button
                            // transition, a wheel delta and movement at once.
                            // Consume all of them instead of returning after the
                            // first one.
                            let clicked_at = Local::now();
                            for (flag, button) in [
                                (RI_MOUSE_LEFT_BUTTON_DOWN, ClickButton::Left),
                                (RI_MOUSE_RIGHT_BUTTON_DOWN, ClickButton::Right),
                                (RI_MOUSE_MIDDLE_BUTTON_DOWN, ClickButton::Middle),
                            ] {
                                if button_flags & flag as u16 != 0 {
                                    tracker.add_click(button, clicked_at);
                                }
                            }
                            if button_flags
                                & (RI_MOUSE_BUTTON_4_DOWN | RI_MOUSE_BUTTON_5_DOWN) as u16
                                != 0
                            {
                                tracker.add_click(ClickButton::Other, clicked_at);
                            }
                            if button_flags & RI_MOUSE_WHEEL as u16 != 0 {
                                tracker.add_scroll_delta(wheel_delta, false, clicked_at);
                            }
                            if button_flags & RI_MOUSE_HWHEEL as u16 != 0 {
                                tracker.add_scroll_delta(wheel_delta, true, clicked_at);
                            }
                            if moved {
                                let mut point = POINT::default();
                                if GetCursorPos(&mut point) != 0 {
                                    let now = (point.x, point.y);
                                    if active {
                                        if let Some(previous) = last_cursor {
                                            let dx = f64::from(now.0 - previous.0);
                                            let dy = f64::from(now.1 - previous.1);
                                            let distance = (dx * dx + dy * dy).sqrt();
                                            if distance <= MAX_SAMPLE_JUMP_PX {
                                                tracker.add_mouse_mm(
                                                    distance * mm_per_px,
                                                    Local::now(),
                                                );
                                            }
                                        }
                                    }
                                    last_cursor = Some(now);
                                }
                            }
                        }
                        None => {}
                    }
                }
            } else {
                DispatchMessageW(&msg);
            }
            // WM_TIMER (0x0113) wakes GetMessageW regularly even when no input arrives.
            if shutdown.load(Ordering::SeqCst) {
                break;
            }
            if last_flush.elapsed() >= FLUSH_INTERVAL {
                last_flush = Instant::now();
                if flush(&mut tracker, &store) {
                    failing_flush = false;
                } else if !failing_flush {
                    failing_flush = true;
                    log::warn!("input stats: could not write the aggregate batch; it stays in memory for retry");
                }
            }
        }

        KillTimer(hwnd, TIMER_ID);
        DestroyWindow(hwnd);
        flush(&mut tracker, &store);
    }
    Ok(())
}

/// True only while Tai is actually recording: not paused by the user and not in
/// any of Tai's away / locked / error states. A key pressed after a long idle
/// gap wakes the tracker; it may be counted from the next event, not the waking one.
fn recording_now(shared: &Shared) -> bool {
    if shared.is_paused() {
        return false;
    }
    !matches!(
        shared.status().state,
        TrackState::Away | TrackState::Locked | TrackState::Paused | TrackState::Error
    )
}

fn decode_raw(raw: &RAWINPUT) -> Option<RawEvent> {
    let kind = raw.header.dwType;
    if kind == RIM_TYPEKEYBOARD {
        let keyboard = unsafe { raw.data.keyboard };
        let vk = keyboard.VKey;
        if vk == 0 || vk == 0xFF {
            return None;
        }
        // Raw Input normally reports left/right modifier keys. Normalize the
        // generic VK_SHIFT / VK_CONTROL / VK_MENU variants using their scan info,
        // so shortcuts still see the right modifier side.
        let extended = u32::from(keyboard.Flags) & RI_KEY_E0 != 0;
        let vk = match vk {
            0x10 => {
                if keyboard.MakeCode == 0x36 {
                    0xA1
                } else {
                    0xA0
                }
            }
            0x11 => {
                if extended {
                    0xA3
                } else {
                    0xA2
                }
            }
            0x12 => {
                if extended {
                    0xA5
                } else {
                    0xA4
                }
            }
            other => other,
        };
        // Numpad Enter has scan code E0 1C and arrives with E0 set; the main
        // Enter has no E0. Keep them apart so the full board can show each key.
        let vk = if vk == 0x0D && extended {
            VK_NUMPAD_ENTER
        } else {
            vk
        };
        let pressed = u32::from(keyboard.Flags) & RI_KEY_BREAK == 0;
        return Some(RawEvent::Key { vk, pressed });
    }
    if kind != RIM_TYPEMOUSE {
        return None;
    }
    let mouse = unsafe { raw.data.mouse };
    let button_flags = unsafe { mouse.Anonymous.Anonymous.usButtonFlags };
    let wheel_delta = unsafe { mouse.Anonymous.Anonymous.usButtonData as i16 as i32 };
    let moved = mouse.lLastX != 0 || mouse.lLastY != 0;
    (button_flags != 0 || moved).then_some(RawEvent::Mouse {
        button_flags,
        wheel_delta,
        moved,
    })
}

/// Writes the pending batch. On failure the batch is restored, not dropped; the
/// collector retries on its next timer tick. Returns whether this flush succeeded.
fn flush(tracker: &mut InputTracker, store: &InputStore) -> bool {
    let batch: InputBatch = tracker.take_batch();
    if batch.is_empty() {
        return true;
    }
    match store.record(&batch) {
        Ok(()) => true,
        Err(error) => {
            log::warn!("input stats flush: {error:#}");
            tracker.restore_batch(batch);
            false
        }
    }
}

fn last_error() -> std::io::Error {
    std::io::Error::from_raw_os_error(unsafe { GetLastError() } as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, Db};

    #[test]
    fn collector_sink_starts_and_stops_cleanly() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = Arc::new(Db::open(&dir.path().join("data.db")).expect("open main database"));
        let shared = Shared::new(db, dir.path().to_path_buf(), Config::default());
        let store =
            Arc::new(InputStore::open(&dir.path().join("input.db")).expect("open input database"));
        let mut collector = InputCollector::start(shared, store).expect("register raw input sink");
        collector.stop();
    }

    #[test]
    fn one_mouse_packet_keeps_all_its_aggregates() {
        // Raw Input may combine events. Decode must keep every flag and the
        // movement bit so a click or wheel turn does not hide distance.
        let mut raw: RAWINPUT = unsafe { std::mem::zeroed() };
        raw.header.dwType = RIM_TYPEMOUSE;
        raw.data.mouse.Anonymous.Anonymous.usButtonFlags =
            (RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_WHEEL) as u16;
        raw.data.mouse.Anonymous.Anonymous.usButtonData = 120;
        raw.data.mouse.lLastX = 3;
        raw.data.mouse.lLastY = 4;
        match decode_raw(&raw) {
            Some(RawEvent::Mouse {
                button_flags,
                wheel_delta,
                moved,
            }) => {
                assert_ne!(button_flags & RI_MOUSE_LEFT_BUTTON_DOWN as u16, 0);
                assert_ne!(button_flags & RI_MOUSE_WHEEL as u16, 0);
                assert_eq!(wheel_delta, 120);
                assert!(moved);
            }
            other => panic!("expected mouse packet, got {other:?}"),
        }
    }

    #[test]
    fn extended_enter_decodes_as_numpad_enter() {
        for (flags, expected) in [(RI_KEY_E0 as u16, VK_NUMPAD_ENTER), (0, 0x0D)] {
            let mut raw: RAWINPUT = unsafe { std::mem::zeroed() };
            raw.header.dwType = RIM_TYPEKEYBOARD;
            raw.data.keyboard.VKey = 0x0D;
            raw.data.keyboard.MakeCode = 0x1C;
            raw.data.keyboard.Flags = flags;
            match decode_raw(&raw) {
                Some(RawEvent::Key { vk, pressed }) => {
                    assert_eq!(vk, expected);
                    assert!(pressed);
                }
                other => panic!("expected keyboard packet, got {other:?}"),
            }
        }
    }
}
