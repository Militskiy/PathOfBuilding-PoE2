//! Native launch smoke test. Never switch desktops, capture the user's screen,
//! enumerate other desktops, or deliver input to an existing application.
use anyhow::{Result, bail, ensure};
use std::{
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM},
        System::{StationsAndDesktops::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, PCWSTR, PWSTR},
};

struct Desktop(HDESK);
impl Drop for Desktop {
    fn drop(&mut self) {
        // SAFETY: this test is the sole owner of the handle.
        unsafe {
            let _ = CloseDesktop(self.0);
        }
    }
}
struct Child(PROCESS_INFORMATION);
impl Drop for Child {
    fn drop(&mut self) {
        // SAFETY: the handles came from this test's own CreateProcessW call.
        unsafe {
            if WaitForSingleObject(self.0.hProcess, 0) == WAIT_TIMEOUT {
                let _ = TerminateProcess(self.0.hProcess, 1);
                WaitForSingleObject(self.0.hProcess, 5000);
            }
            let _ = CloseHandle(self.0.hProcess);
            let _ = CloseHandle(self.0.hThread);
        }
    }
}
struct Search {
    pid: u32,
    found: Option<HWND>,
}
unsafe extern "system" fn inspect(window: HWND, param: LPARAM) -> BOOL {
    // SAFETY: enumeration is synchronous. The context lives for that call.
    let target = unsafe { &mut *(param.0 as *mut Search) };
    let mut pid = 0;
    let mut title = [0u16; 96];
    // SAFETY: the output pointers refer to local storage of the documented size.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid == target.pid && IsWindowVisible(window).as_bool() {
            let len = GetWindowTextW(window, &mut title);
            if len > 0 && String::from_utf16_lossy(&title[..len as usize]) == "PoE2 Assistant" {
                target.found = Some(window);
            }
        }
    }
    BOOL(1)
}
fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}
pub(super) fn check(exe: &Path, home: &Path, environment: Vec<(&str, PathBuf)>) -> Result<()> {
    let mut name = wide(OsStr::new(&format!(
        "PoE2Test{}",
        rand_core::RngCore::next_u64(&mut rand_core::OsRng)
    )));
    let cwd = wide(home.as_os_str());
    let path = wide(exe.canonicalize()?.as_os_str());
    let mut vars = Vec::new();
    for (key, value) in environment {
        vars.extend(format!("{key}=").encode_utf16());
        vars.extend(wide(value.as_os_str()));
    }
    vars.push(0);
    let access = DESKTOP_CREATEWINDOW.0
        | DESKTOP_CREATEMENU.0
        | DESKTOP_READOBJECTS.0
        | DESKTOP_WRITEOBJECTS.0
        | DESKTOP_ENUMERATE.0;
    // SAFETY: all strings are nul terminated. The new desktop is never activated.
    let desktop = Desktop(unsafe {
        CreateDesktopW(
            PCWSTR(name.as_ptr()),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            access,
            None,
        )?
    });
    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(name.as_mut_ptr()),
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    let start = Instant::now();
    // SAFETY: environment is a sorted, double-nul-terminated Unicode block.
    // The test passes only its own validated binary and synthetic directories.
    unsafe {
        CreateProcessW(
            PCWSTR(path.as_ptr()),
            None,
            None,
            None,
            false,
            CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
            Some(vars.as_ptr().cast()),
            PCWSTR(cwd.as_ptr()),
            &si,
            &mut process,
        )?
    };
    let child = Child(process);
    let mut search = Search {
        pid: child.0.dwProcessId,
        found: None,
    };
    while search.found.is_none() {
        // SAFETY: enumerate only the temporary desktop. Only our test's process
        // is accepted and the search object is borrowed solely during this call.
        unsafe {
            if WaitForSingleObject(child.0.hProcess, 30) == WAIT_OBJECT_0 {
                let mut exit = 0;
                GetExitCodeProcess(child.0.hProcess, &mut exit)?;
                bail!("Window exited before becoming visible (exit {exit})")
            }
            EnumDesktopWindows(
                Some(desktop.0),
                Some(inspect),
                LPARAM(std::ptr::addr_of_mut!(search) as isize),
            )?;
        }
        ensure!(
            start.elapsed() < Duration::from_secs(30),
            "First window did not appear on the test desktop"
        );
    }
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    std::thread::sleep(Duration::from_millis(450));
    // SAFETY: post a normal close request only to the window just found and
    // verify its owner once more before allowing it to shut down.
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(search.found.unwrap(), Some(&mut pid));
        ensure!(pid == child.0.dwProcessId);
        PostMessageW(search.found, WM_CLOSE, WPARAM(0), LPARAM(0))?;
        ensure!(
            WaitForSingleObject(child.0.hProcess, 10000) == WAIT_OBJECT_0,
            "Test window did not close"
        );
        let mut exit = 0;
        GetExitCodeProcess(child.0.hProcess, &mut exit)?;
        ensure!(exit == 0, "Test window exited with code {exit}");
    }
    println!("Visible application window on private desktop within {elapsed:.1} ms. Clean close.");
    Ok(())
}
