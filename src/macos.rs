//! macOS integration: frontmost application tracking, Global Quick Switch keystroke injection
//! (CoreGraphics + Accessibility), Finder clipboard, login item and permission helpers.

use std::ffi::c_void;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};

// ---------------------------------------------------------------------------------------------
// CoreGraphics / ApplicationServices FFI
// ---------------------------------------------------------------------------------------------

type CGEventRef = *mut c_void;
type CGKeyCode = u16;
type CGEventFlags = u64;
type Pid = i32;

const FLAG_SHIFT: CGEventFlags = 1 << 17;
const FLAG_CMD: CGEventFlags = 1 << 20;

const KEY_G: CGKeyCode = 5;
const KEY_RETURN: CGKeyCode = 36;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreateKeyboardEvent(
        source: *mut c_void,
        virtual_key: CGKeyCode,
        key_down: bool,
    ) -> CGEventRef;
    fn CGEventSetFlags(event: CGEventRef, flags: CGEventFlags);
    fn CGEventKeyboardSetUnicodeString(
        event: CGEventRef,
        string_length: usize,
        unicode_string: *const u16,
    );
    fn CGEventPostToPid(pid: Pid, event: CGEventRef);
    fn CFRelease(cf: *const c_void);
}

/// Whether this process may use Accessibility APIs and post synthetic keyboard events.
pub fn is_accessibility_trusted() -> bool {
    // SAFETY: simple C query without arguments.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Open System Settings → Privacy & Security → Accessibility.
pub fn open_accessibility_settings() {
    let _ = Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn send_key(pid: Pid, key: CGKeyCode, flags: CGEventFlags) {
    unsafe {
        for down in [true, false] {
            let ev = CGEventCreateKeyboardEvent(std::ptr::null_mut(), key, down);
            if ev.is_null() {
                continue;
            }
            if flags != 0 {
                CGEventSetFlags(ev, flags);
            }
            CGEventPostToPid(pid, ev);
            CFRelease(ev as *const c_void);
        }
    }
    thread::sleep(Duration::from_millis(35));
}

fn type_unicode(pid: Pid, text: &str) {
    let units: Vec<u16> = text.encode_utf16().collect();
    // CGEventKeyboardSetUnicodeString accepts at most 20 UTF-16 code units per event.
    for chunk in units.chunks(16) {
        unsafe {
            let ev = CGEventCreateKeyboardEvent(std::ptr::null_mut(), 0, true);
            if ev.is_null() {
                continue;
            }
            CGEventKeyboardSetUnicodeString(ev, chunk.len(), chunk.as_ptr());
            CGEventPostToPid(pid, ev);
            CFRelease(ev as *const c_void);

            let up = CGEventCreateKeyboardEvent(std::ptr::null_mut(), 0, false);
            if !up.is_null() {
                CGEventKeyboardSetUnicodeString(up, chunk.len(), chunk.as_ptr());
                CGEventPostToPid(pid, up);
                CFRelease(up as *const c_void);
            }
        }
        thread::sleep(Duration::from_millis(12));
    }
}

// ---------------------------------------------------------------------------------------------
// Frontmost application
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontApp {
    pub pid: i32,
    pub name: String,
    pub bundle_id: String,
}

/// Parse `lsappinfo` output. Kept separate from process spawning so it can be unit tested.
pub fn parse_lsappinfo(text: &str) -> Option<FrontApp> {
    let mut name = String::new();
    let mut pid: Option<i32> = None;
    let mut bundle_id = String::new();

    for (i, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if i == 0
            && trimmed.starts_with('"')
            && let Some(end) = trimmed[1..].find('"')
        {
            name = trimmed[1..1 + end].to_string();
        }
        if pid.is_none()
            && let Some(pos) = trimmed.find("pid = ")
        {
            let digits: String = trimmed[pos + 6..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(p) = digits.parse::<i32>() {
                pid = Some(p);
            }
        }
        if bundle_id.is_empty() && trimmed.starts_with("bundleID=") {
            let value = trimmed.trim_start_matches("bundleID=").trim();
            let value = value.trim_matches('"');
            if !value.is_empty() && value != "NULL" {
                bundle_id = value.to_string();
            }
        }
    }

    pid.map(|pid| FrontApp {
        pid,
        name,
        bundle_id,
    })
}

/// Return the current frontmost GUI application.
pub fn frontmost_app() -> Option<FrontApp> {
    let front = Command::new("/usr/bin/lsappinfo")
        .arg("front")
        .output()
        .ok()?;
    let asn = String::from_utf8_lossy(&front.stdout).trim().to_string();
    if asn.is_empty() {
        return None;
    }
    let info = Command::new("/usr/bin/lsappinfo")
        .arg("info")
        .arg(&asn)
        .output()
        .ok()?;
    parse_lsappinfo(&String::from_utf8_lossy(&info.stdout))
}

/// Bring another application to the front (blocking; call from a background thread).
pub fn activate_app(app: &FrontApp) -> bool {
    if !app.bundle_id.is_empty()
        && let Ok(status) = Command::new("/usr/bin/open")
            .args(["-b", &app.bundle_id])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        && status.success()
    {
        return true;
    }
    if !app.name.is_empty()
        && let Ok(status) = Command::new("/usr/bin/open")
            .args(["-a", &app.name])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        && status.success()
    {
        return true;
    }
    false
}

/// Jump the file dialog owned by `app` to `folder`:
/// activate the app → ⌘⇧G (Go to Folder) → type the path → Return.
///
/// Requires Accessibility permission for ListaryMac (System Settings → Privacy & Security →
/// Accessibility). Returns immediately; keystrokes are delivered from a worker thread.
pub fn perform_quick_switch(app: &FrontApp, folder: &Path) -> Result<()> {
    if !is_accessibility_trusted() {
        bail!("Accessibility permission is required for Quick Switch");
    }
    let folder = folder.to_path_buf();
    if !folder.is_dir() {
        bail!("Not a folder: {}", folder.display());
    }
    let app = app.clone();
    let path = folder.to_string_lossy().into_owned();
    thread::Builder::new()
        .name("listary-quick-switch".into())
        .spawn(move || {
            // Let the launcher hide first, then activate the dialog owner app.
            thread::sleep(Duration::from_millis(180));
            let _ = activate_app(&app);
            thread::sleep(Duration::from_millis(360));
            send_key(app.pid, KEY_G, FLAG_CMD | FLAG_SHIFT);
            // Give the "Go to Folder" sheet time to appear before typing.
            thread::sleep(Duration::from_millis(560));
            type_unicode(app.pid, &path);
            thread::sleep(Duration::from_millis(400));
            send_key(app.pid, KEY_RETURN, 0);
        })
        .context("spawning Quick Switch worker")?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Clipboards
// ---------------------------------------------------------------------------------------------

/// Put plain text (e.g. a file path) on the system clipboard.
pub fn copy_text_to_clipboard(text: &str) -> Result<()> {
    let mut cb = arboard::Clipboard::new().context("opening system clipboard")?;
    cb.set_text(text.to_string()).context("writing clipboard")?;
    Ok(())
}

fn applescript_string(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Put Finder-compatible file references on the system clipboard so the user can paste copied
/// files into Finder or other macOS apps.
pub fn copy_files_to_system_clipboard(paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let refs: Vec<String> = paths
        .iter()
        .map(|p| format!("POSIX file \"{}\"", applescript_string(p)))
        .collect();
    let list = if refs.len() == 1 {
        refs[0].clone()
    } else {
        format!("{{{}}}", refs.join(", "))
    };
    let script = format!("set the clipboard to {list}");
    let status = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("running osascript for file clipboard")?;
    if !status.success() {
        bail!("osascript failed to set the file clipboard");
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Launch at login
// ---------------------------------------------------------------------------------------------

fn launch_agent_path() -> Option<std::path::PathBuf> {
    let home = directories::BaseDirs::new()?.home_dir().to_path_buf();
    Some(home.join("Library/LaunchAgents/com.listarymac.app.plist"))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Enable or disable "Start ListaryMac at login" via a per-user LaunchAgent.
pub fn set_launch_at_login(enable: bool) -> Result<()> {
    let Some(plist) = launch_agent_path() else {
        bail!("Cannot locate home directory");
    };
    let uid = unsafe { libc_getuid() };
    if enable {
        let exe = std::env::current_exe().context("locating current executable")?;
        if let Some(parent) = plist.parent() {
            fs::create_dir_all(parent)?;
        }
        let exe_str = xml_escape(&exe.to_string_lossy());
        let content = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.listarymac.app</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe_str}</string>
        <string>--background</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>ProcessType</key>
    <string>Interactive</string>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
</dict>
</plist>
"#
        );
        fs::write(&plist, content).with_context(|| format!("writing {}", plist.display()))?;
        let _ = Command::new("/bin/launchctl")
            .args(["bootstrap", &format!("gui/{uid}")])
            .arg(&plist)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    } else {
        if plist.exists() {
            let _ = Command::new("/bin/launchctl")
                .args(["bootout", &format!("gui/{uid}")])
                .arg(&plist)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = fs::remove_file(&plist);
        }
    }
    Ok(())
}

unsafe extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lsappinfo_output() {
        let sample = r#""豆包" ASN:0x0-0x76076: (in front) 
    bundleID="com.bot.neotix.doubao"
    bundle path=[ NULL ] 
    executable path=[ NULL ] 
    pid = 4015 !cgsConnection !signalled type=[ NULL ]  flavor=[ NULL ]  Version=[ NULL ]  Arch=!!none 
"#;
        let app = parse_lsappinfo(sample).unwrap();
        assert_eq!(app.pid, 4015);
        assert_eq!(app.name, "豆包");
        assert_eq!(app.bundle_id, "com.bot.neotix.doubao");
    }

    #[test]
    fn quick_switch_requires_permission_and_folder() {
        // When untrusted this returns an error; when trusted the folder check still applies.
        let app = FrontApp {
            pid: 1,
            name: "Finder".into(),
            bundle_id: "com.apple.finder".into(),
        };
        let res = perform_quick_switch(&app, Path::new("/definitely/not/a/folder"));
        assert!(res.is_err());
    }

    #[test]
    fn quick_switch_fails_cleanly_without_accessibility() {
        if is_accessibility_trusted() {
            return;
        }
        let app = FrontApp {
            pid: 1,
            name: "Finder".into(),
            bundle_id: "com.apple.finder".into(),
        };
        let err = perform_quick_switch(&app, Path::new("/tmp")).unwrap_err();
        assert!(err.to_string().contains("Accessibility"));
    }
}
