#![cfg(windows)]
//! Optional Windows native resident startup supervisor.
//!
//! Shows a native splash in a few milliseconds, spawns the packaged Electron
//! executable with a cleaned environment, and stays resident so every later
//! double-click wakes the existing instance through a per-user named pipe.

use dsh_windows_accelerator::resolve_app_executable;
use std::ffi::{CString, OsString};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::Instant;

type HANDLE = *mut std::ffi::c_void;
type HWND = *mut std::ffi::c_void;
type HINSTANCE = *mut std::ffi::c_void;
type DWORD = u32;
type BOOL = i32;
type LRESULT = isize;
type WPARAM = usize;
type LPARAM = isize;
type ATOM = u16;

const GENERIC_WRITE: DWORD = 0x40000000;
const OPEN_EXISTING: DWORD = 3;
const PIPE_ACCESS_DUPLEX: DWORD = 0x00000003;
const PIPE_TYPE_MESSAGE: DWORD = 0x00000004;
const PIPE_READMODE_MESSAGE: DWORD = 0x00000002;
const PIPE_WAIT: DWORD = 0x00000000;
const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;
const SW_RESTORE: i32 = 9;
const SW_SHOW: i32 = 5;
const WM_CLOSE: DWORD = 0x0010;
const WM_DESTROY: DWORD = 0x0002;
const WM_PAINT: DWORD = 0x000F;
const WS_POPUP: DWORD = 0x80000000;
const WS_VISIBLE: DWORD = 0x10000000;
const IDI_APPLICATION: *const u8 = 32512 as *const u8;
const COLOR_WINDOW: i32 = 5;

#[repr(C)]
struct SecurityAttributes {
    n_length: DWORD,
    lp_security_descriptor: *mut std::ffi::c_void,
    b_inherit_handle: BOOL,
}
#[repr(C)]
struct StartupInfoA {
    cb: DWORD, lp_reserved: *const u8, lp_desktop: *const u8, lp_title: *const u8,
    dw_x: DWORD, dw_y: DWORD, dw_x_size: DWORD, dw_y_size: DWORD,
    dw_fill_attribute: DWORD, dw_flags: DWORD, w_show_window: u16,
    cb_reserved2: u16, lp_reserved2: *const u8, h_input: HANDLE, h_output: HANDLE, h_error: HANDLE,
}
#[repr(C)]
struct ProcessInformation {
    h_process: HANDLE, h_thread: HANDLE, dw_process_id: DWORD, dw_thread_id: DWORD,
}
#[repr(C)]
struct Point { x: i32, y: i32 }
#[repr(C)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)]
struct PaintStruct { hdc: HANDLE, f_erase: BOOL, rc_paint: Rect, f_restore: BOOL, f_inc_update: BOOL }
#[repr(C)]
struct WndClassA {
    style: DWORD,
    lpfn_wnd_proc: Option<extern "system" fn(HWND, DWORD, WPARAM, LPARAM) -> LRESULT>,
    cb_cls_extra: i32, cb_wnd_extra: i32,
    h_instance: HINSTANCE, h_icon: *const u8, h_cursor: *const u8,
    hbr_background: HANDLE, lpsz_menu_name: *const u8, lpsz_class_name: *const u8,
}
#[repr(C)]
struct Msg { hwnd: HWND, message: DWORD, w_param: WPARAM, l_param: LPARAM, time: DWORD, pt: Point }

#[link(name = "kernel32")]
extern "system" {
    fn CreateNamedPipeA(name: *const u8, flags: DWORD, pipe_mode: DWORD, max_instances: DWORD,
        out_buffer: DWORD, in_buffer: DWORD, default_timeout: DWORD, sa: *const SecurityAttributes) -> HANDLE;
    fn ConnectNamedPipe(h: HANDLE, overlapped: *mut std::ffi::c_void) -> BOOL;
    fn DisconnectNamedPipe(h: HANDLE) -> BOOL;
    fn CreateFileA(name: *const u8, access: DWORD, share: DWORD, sa: *const SecurityAttributes,
        creation: DWORD, flags: DWORD, template: HANDLE) -> HANDLE;
    fn ReadFile(h: HANDLE, buf: *mut u8, size: DWORD, read: *mut DWORD, overlapped: *mut std::ffi::c_void) -> BOOL;
    fn WriteFile(h: HANDLE, buf: *const u8, size: DWORD, written: *mut DWORD, overlapped: *mut std::ffi::c_void) -> BOOL;
    fn CloseHandle(h: HANDLE) -> BOOL;
    fn SetFilePointer(h: HANDLE, dist: i32, dist_high: *mut i32, whence: u32) -> DWORD;
    fn SetEnvironmentVariableA(name: *const u8, value: *const u8) -> BOOL;
    fn CreateProcessA(app: *const u8, cmd: *mut u8, proc_sa: *const SecurityAttributes,
        thread_sa: *const SecurityAttributes, inherit: BOOL, flags: DWORD, env: *const std::ffi::c_void,
        cwd: *const u8, si: *const StartupInfoA, pi: *mut ProcessInformation) -> BOOL;
    fn WaitForSingleObject(h: HANDLE, ms: DWORD) -> DWORD;
    fn TerminateProcess(h: HANDLE, code: u32) -> BOOL;
    fn GetExitCodeProcess(h: HANDLE, code: *mut DWORD) -> BOOL;
}
#[link(name = "advapi32")]
extern "system" {
    fn GetUserNameA(buf: *mut u8, size: *mut DWORD) -> BOOL;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(color: u32) -> HANDLE;
    fn DeleteObject(obj: HANDLE) -> BOOL;
}
#[link(name = "user32")]
extern "system" {
    fn RegisterClassA(lp: *const WndClassA) -> ATOM;
    fn CreateWindowExA(ex: DWORD, class: *const u8, title: *const u8, style: DWORD,
        x: i32, y: i32, w: i32, h: i32, parent: HWND, menu: *const u8, inst: HINSTANCE, param: *mut std::ffi::c_void) -> HWND;
    fn ShowWindow(hwnd: HWND, cmd: i32) -> BOOL;
    fn UpdateWindow(hwnd: HWND) -> BOOL;
    fn DestroyWindow(hwnd: HWND) -> BOOL;
    fn PeekMessageA(msg: *mut Msg, hwnd: HWND, min: u32, max: u32, remove: u32) -> BOOL;
    fn DispatchMessageA(msg: *const Msg) -> LRESULT;
    fn DefWindowProcA(hwnd: HWND, msg: DWORD, wp: WPARAM, lp: LPARAM) -> LRESULT;
    fn SetForegroundWindow(hwnd: HWND) -> BOOL;
    fn BringWindowToTop(hwnd: HWND) -> BOOL;
    fn IsWindow(hwnd: HWND) -> BOOL;
    fn IsWindowVisible(hwnd: HWND) -> BOOL;
    fn IsIconic(hwnd: HWND) -> BOOL;
    fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut DWORD) -> DWORD;
    fn GetWindowTextA(hwnd: HWND, buf: *mut u8, max: i32) -> i32;
    fn EnumWindows(cb: Option<extern "system" fn(HWND, LPARAM) -> BOOL>, lparam: LPARAM) -> BOOL;
    fn GetSystemMetrics(index: i32) -> i32;
    fn LoadCursorA(inst: HINSTANCE, name: *const u8) -> *const u8;
    fn LoadIconA(inst: HINSTANCE, name: *const u8) -> *const u8;
    fn BeginPaint(hwnd: HWND, ps: *mut PaintStruct) -> HANDLE;
    fn EndPaint(hwnd: HWND, ps: *const PaintStruct) -> BOOL;
    fn GetClientRect(hwnd: HWND, rc: *mut Rect) -> BOOL;
    fn FillRect(hdc: HANDLE, rc: *const Rect, brush: HANDLE) -> i32;
    fn DrawTextA(hdc: HANDLE, text: *const u8, len: i32, rc: *mut Rect, flags: u32) -> i32;
    fn PostMessageA(hwnd: HWND, msg: DWORD, wp: WPARAM, lp: LPARAM) -> BOOL;
    fn GetModuleHandleA(name: *const u8) -> HINSTANCE;
}

static mut SPLASH_TEXT: [u8; 256] = [0; 256];
static mut TARGET_PID: DWORD = 0;
static mut FOUND_HWND: HWND = null_mut();

extern "system" fn splash_proc(hwnd: HWND, msg: DWORD, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_PAINT {
            let mut ps: PaintStruct = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: Rect = zeroed();
            GetClientRect(hwnd, &mut rc);
            let brush = CreateSolidBrush(0x141414);
            FillRect(hdc, &rc, brush);
            DeleteObject(brush);
            let mut tr = Rect { left: 24, top: 42, right: rc.right - 24, bottom: rc.bottom - 20 };
            let text = &*std::ptr::addr_of!(SPLASH_TEXT);
            let p = text.as_ptr();
            let n = text.iter().position(|&c| c == 0).unwrap_or(0) as i32;
            DrawTextA(hdc, p, n, &mut tr, 0);
            EndPaint(hwnd, &ps);
            return 0;
        }
        if msg == WM_DESTROY { return 0; }
        DefWindowProcA(hwnd, msg, wp, lp)
    }
}

extern "system" fn enum_cb(hwnd: HWND, _lp: LPARAM) -> BOOL {
    unsafe {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 { return 1; }
        let mut pid: DWORD = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let target = TARGET_PID;
        if target != 0 && pid != target { return 1; }
        let mut buf = [0u8; 256];
        let n = GetWindowTextA(hwnd, buf.as_mut_ptr(), 256);
        if n > 0 {
            let title = String::from_utf8_lossy(&buf[..n as usize]);
            if title.contains("DeepSeek Harness") && !title.contains("DevTools") {
                FOUND_HWND = hwnd;
                return 0;
            }
        }
        1
    }
}

fn find_window(pid: DWORD) -> Option<HWND> {
    unsafe {
        TARGET_PID = pid;
        FOUND_HWND = null_mut();
        EnumWindows(Some(enum_cb), 0);
        if FOUND_HWND.is_null() { None } else { Some(FOUND_HWND) }
    }
}

fn pump() {
    unsafe {
        let mut m: Msg = zeroed();
        while PeekMessageA(&mut m, null_mut(), 0, 0, 1) != 0 {
            DispatchMessageA(&m);
        }
    }
}

/// A per-user named pipe avoids a globally well-known pipe name.
fn pipe_name() -> CString {
    if let Ok(custom) = std::env::var("DSH_FAST_PIPE") {
        if !custom.is_empty() {
            return CString::new(custom).unwrap_or_else(|_| CString::new(r"\\.\pipe\dsh-fast-core-v1").unwrap());
        }
    }
    let mut user = [0u8; 256];
    let mut len: DWORD = user.len() as DWORD;
    let suffix = unsafe {
        if GetUserNameA(user.as_mut_ptr(), &mut len) != 0 && len > 1 {
            let name = String::from_utf8_lossy(&user[..(len as usize).saturating_sub(1)]);
            let filtered: String = name.chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                .take(64)
                .collect();
            filtered
        } else {
            String::new()
        }
    };
    let name = if suffix.is_empty() {
        r"\\.\pipe\dsh-fast-core-v1".to_string()
    } else {
        format!(r"\\.\pipe\dsh-fast-core-v1-{}", suffix)
    };
    CString::new(name).unwrap()
}

fn core_log(line: &str, t0: &Instant) {
    let Ok(path) = std::env::var("DSH_FAST_LOG") else { return };
    if path.is_empty() { return; }
    let Ok(path) = CString::new(path) else { return };
    unsafe {
        let h = CreateFileA(path.as_ptr() as *const u8, GENERIC_WRITE, 0, null(), 4, 0, null_mut());
        if h == INVALID_HANDLE_VALUE { return; }
        SetFilePointer(h, 0, null_mut(), 2);
        let msg = format!("{}ms {}\n", t0.elapsed().as_millis(), line);
        let mut n: DWORD = 0;
        WriteFile(h, msg.as_ptr(), msg.len() as DWORD, &mut n, null_mut());
        CloseHandle(h);
    }
}

fn send_command(name: &CString, cmd: &[u8]) -> bool {
    unsafe {
        let h = CreateFileA(name.as_ptr() as *const u8, GENERIC_WRITE, 0, null(), OPEN_EXISTING, 0, null_mut());
        if h == INVALID_HANDLE_VALUE { return false; }
        let mut written: DWORD = 0;
        WriteFile(h, cmd.as_ptr(), cmd.len() as DWORD, &mut written, null_mut());
        CloseHandle(h);
        true
    }
}

fn spawn_app(app: &CString, cwd: &CString) -> Option<ProcessInformation> {
    unsafe {
        let mut si: StartupInfoA = zeroed();
        si.cb = size_of::<StartupInfoA>() as DWORD;
        let mut pi: ProcessInformation = zeroed();
        let ok = CreateProcessA(app.as_ptr() as *const u8, null_mut(), null(), null(), 0, 0, null(),
            cwd.as_ptr() as *const u8, &si, &mut pi);
        if ok == 0 { None } else { Some(pi) }
    }
}

fn main() {
    let t0 = Instant::now();
    let args: Vec<OsString> = std::env::args_os().collect();
    let quit = args.iter().any(|a| a.to_string_lossy() == "--quit");
    let name = pipe_name();

    let command: &[u8] = if quit { b"QUIT\0" } else { b"WAKE\0" };
    if send_command(&name, command) {
        return;
    }

    let exe = match std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        Some(dir) => dir,
        None => return,
    };
    let app_path = match resolve_app_executable(&exe, std::env::var("DSH_FAST_APP").ok().as_deref()) {
        Some(path) => path,
        None => {
            core_log("target executable not found", &t0);
            return;
        }
    };
    let app = match CString::new(app_path.to_string_lossy().as_bytes()) {
        Ok(c) => c,
        Err(_) => return,
    };
    let cwd = match app_path.parent() {
        Some(dir) => match CString::new(dir.to_string_lossy().as_bytes()) { Ok(c) => c, Err(_) => return },
        None => return,
    };

    unsafe {
        let mut sa: SecurityAttributes = zeroed();
        sa.n_length = size_of::<SecurityAttributes>() as DWORD;
        let server = CreateNamedPipeA(
            name.as_ptr() as *const u8, PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT,
            1, 4096, 4096, 0, &sa,
        );
        if server == INVALID_HANDLE_VALUE { return; }
        core_log(&format!("pipe {}", name.to_string_lossy()), &t0);

        let splash_disabled = std::env::var("DSH_FAST_SPLASH").as_deref() == Ok("0");
        let mut splash: HWND = null_mut();
        if !splash_disabled {
            let inst = GetModuleHandleA(null());
            let cls = CString::new("DshFastSplash").unwrap();
            let title = CString::new("DeepSeek Harness").unwrap();
            let msg = "DeepSeek Harness   |   native core starting...\0";
            SPLASH_TEXT[..msg.len()].copy_from_slice(msg.as_bytes());
            let wc = WndClassA {
                style: 0, lpfn_wnd_proc: Some(splash_proc), cb_cls_extra: 0, cb_wnd_extra: 0,
                h_instance: inst, h_icon: LoadIconA(inst, IDI_APPLICATION),
                h_cursor: LoadCursorA(null_mut(), 0x7F00 as *const u8),
                hbr_background: (COLOR_WINDOW + 1) as HANDLE, lpsz_menu_name: null(),
                lpsz_class_name: cls.as_ptr() as *const u8,
            };
            RegisterClassA(&wc);
            let sw = 440; let sh = 110;
            let sx = (GetSystemMetrics(0) - sw) / 2;
            let sy = (GetSystemMetrics(1) - sh) / 2;
            splash = CreateWindowExA(0, cls.as_ptr() as *const u8, title.as_ptr() as *const u8,
                WS_POPUP | WS_VISIBLE, sx, sy, sw, sh, null_mut(), null(), inst, null_mut());
            ShowWindow(splash, SW_SHOW);
            UpdateWindow(splash);
            pump();
            core_log("splash-up", &t0);
        }

        // Clean environment inherited from shortcuts and developer shells.
        SetEnvironmentVariableA(b"ELECTRON_RUN_AS_NODE\0".as_ptr() as *const u8, null());
        SetEnvironmentVariableA(b"NODE_OPTIONS\0".as_ptr() as *const u8, null());
        SetEnvironmentVariableA(b"NODE_COMPILE_CACHE\0".as_ptr() as *const u8, null());

        let pi = match spawn_app(&app, &cwd) {
            Some(pi) => pi,
            None => {
                core_log("CreateProcessA failed", &t0);
                if !splash.is_null() { DestroyWindow(splash); }
                CloseHandle(server);
                return;
            }
        };
        let pid = pi.dw_process_id;
        core_log(&format!("spawned pid={}", pid), &t0);

        let mut hwnd: HWND = null_mut();
        while t0.elapsed().as_secs() < 60 {
            pump();
            if let Some(h) = find_window(pid) { hwnd = h; break; }
            // Electron's single-instance handoff exits the newly spawned process
            // after focusing the existing primary window.
            let mut code: DWORD = 0;
            if GetExitCodeProcess(pi.h_process, &mut code) != 0 && code != 259 {
                core_log(&format!("child exited code={} checking handoff", code), &t0);
                hwnd = find_window(0).unwrap_or(null_mut());
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if !splash.is_null() { DestroyWindow(splash); core_log("splash-down", &t0); }
        if hwnd.is_null() {
            core_log("window-not-found", &t0);
            CloseHandle(server);
            return;
        }

        // Resident supervisor loop: later double-clicks wake in <10ms.
        let mut buf = [0u8; 64];
        loop {
            ConnectNamedPipe(server, null_mut());
            let mut n: DWORD = 0;
            let read_ok = ReadFile(server, buf.as_mut_ptr(), buf.len() as DWORD, &mut n, null_mut());
            if read_ok != 0 && n > 0 {
                let cmd = &buf[..n as usize];
                if cmd.starts_with(b"WAKE") {
                    let h = find_window(0).unwrap_or(hwnd);
                    if IsWindow(h) != 0 {
                        hwnd = h;
                        ShowWindow(h, SW_RESTORE);
                        ShowWindow(h, SW_SHOW);
                        SetForegroundWindow(h);
                        BringWindowToTop(h);
                    }
                    // Also route through Electron's single-instance handler.
                    if let Some(pi2) = spawn_app(&app, &cwd) {
                        if !pi2.h_process.is_null() { CloseHandle(pi2.h_process); }
                        if !pi2.h_thread.is_null() { CloseHandle(pi2.h_thread); }
                    }
                    core_log("wake", &t0);
                } else if cmd.starts_with(b"QUIT") {
                    PostMessageA(hwnd, WM_CLOSE, 0, 0);
                    WaitForSingleObject(pi.h_process, 3000);
                    if WaitForSingleObject(pi.h_process, 0) != 0 {
                        TerminateProcess(pi.h_process, 0);
                    }
                    DisconnectNamedPipe(server);
                    CloseHandle(server);
                    return;
                }
            }
            DisconnectNamedPipe(server);
        }
    }
}

