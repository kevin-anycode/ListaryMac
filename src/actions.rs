//! File actions, built-in commands and user-defined commands/actions.

use std::fs;
use std::io;
use std::os::unix::fs as unix_fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

use anyhow::{Context, Result, anyhow, bail};

use crate::config::{ActionConfig, CommandConfig, expand_tilde};
use crate::model::{EntryKind, FileEntry};
use crate::query::BuiltinCommand;

// ---------------------------------------------------------------------------------------------
// Opening items
// ---------------------------------------------------------------------------------------------

/// Open a file, folder or application with its default handler.
pub fn open_path(path: &Path) -> Result<()> {
    if !path.exists() {
        bail!("Path no longer exists: {}", path.display());
    }
    open::that_detached(path).with_context(|| format!("opening {}", path.display()))
}

pub fn open_entry(entry: &FileEntry) -> Result<()> {
    open_path(Path::new(entry.path.as_ref()))
}

/// Reveal an item in Finder (`open -R`).
pub fn reveal_path(path: &Path) -> Result<()> {
    spawn_detached(Command::new("/usr/bin/open").arg("-R").arg(path))
        .with_context(|| format!("revealing {}", path.display()))
}

pub fn open_parent_folder(entry: &FileEntry) -> Result<()> {
    let parent = Path::new(entry.parent());
    open_path(parent)
}

/// Open Terminal.app in `dir` (or the parent folder when given a file).
pub fn open_in_terminal(dir: &Path) -> Result<()> {
    let dir = if dir.is_file() {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    let dir = if dir.as_os_str().is_empty() {
        Path::new("/")
    } else {
        dir
    };
    match Command::new("/usr/bin/open")
        .args(["-a", "Terminal"])
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(())
        }
        Err(_) => {
            let fallback = "/System/Applications/Utilities/Terminal.app";
            if Path::new(fallback).exists() {
                spawn_detached(
                    Command::new("/usr/bin/open")
                        .args(["-a", fallback])
                        .arg(dir),
                )
                .context("opening Terminal.app")
            } else {
                bail!("Terminal.app was not found");
            }
        }
    }
}

/// Spawn a child and reap it on a helper thread so it never becomes a zombie.
fn spawn_detached(cmd: &mut Command) -> io::Result<()> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = cmd.spawn()?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Commands and custom actions
// ---------------------------------------------------------------------------------------------

/// Substitute `{query}` / `{current_folder}` in a single argument.
pub fn substitute_command_arg(arg: &str, query: &str, current_folder: &str) -> String {
    arg.replace("{query}", query)
        .replace("{current_folder}", current_folder)
}

/// Substitute `{action_path}` / `{action_path:parent}` in a single argument.
pub fn substitute_action_arg(arg: &str, path: &str, parent: &str) -> String {
    arg.replace("{action_path:parent}", parent)
        .replace("{action_path}", path)
}

fn split_template(template: &str) -> Vec<String> {
    if template.trim().is_empty() {
        return Vec::new();
    }
    shlex::split(template).unwrap_or_else(|| vec![template.to_string()])
}

fn resolve_workdir(template: &str, default_dir: &str) -> PathBuf {
    let t = template.trim();
    if t.is_empty() {
        let p = PathBuf::from(default_dir);
        if p.as_os_str().is_empty() {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
        } else {
            p
        }
    } else {
        expand_tilde(t)
    }
}

fn run_program(program: &str, args: &[String], workdir: &Path, admin: bool) -> Result<()> {
    let program = program.trim();
    if program.is_empty() {
        bail!("No program configured");
    }
    let program_expanded = expand_tilde(program);
    if admin {
        return run_as_admin(&program_expanded, args, workdir);
    }
    let mut cmd = Command::new(&program_expanded);
    cmd.args(args).current_dir(workdir);
    spawn_detached(&mut cmd).with_context(|| format!("running {}", program_expanded.display()))
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn applescript_quote(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Run a command with administrator privileges via the standard macOS authorization prompt.
fn run_as_admin(program: &Path, args: &[String], workdir: &Path) -> Result<()> {
    let mut command_line = String::new();
    if workdir.is_dir() {
        command_line.push_str("cd ");
        command_line.push_str(&shell_quote(&workdir.to_string_lossy()));
        command_line.push_str(" && ");
    }
    command_line.push_str(&shell_quote(&program.to_string_lossy()));
    for a in args {
        command_line.push(' ');
        command_line.push_str(&shell_quote(a));
    }
    let script = format!(
        "do shell script \"{}\" with administrator privileges",
        applescript_quote(&command_line)
    );
    let mut cmd = Command::new("/usr/bin/osascript");
    cmd.arg("-e").arg(script);
    spawn_detached(&mut cmd).context("requesting administrator privileges")
}

/// Execute a user-defined command (`keyword query`). Returns the substituted argv[0] for display.
pub fn run_custom_command(cfg: &CommandConfig, query: &str, current_folder: &str) -> Result<()> {
    let args: Vec<String> = split_template(&cfg.args)
        .iter()
        .map(|a| substitute_command_arg(a, query, current_folder))
        .collect();
    let workdir_t = substitute_command_arg(&cfg.workdir, query, current_folder);
    let workdir = resolve_workdir(&workdir_t, current_folder);
    let program = substitute_command_arg(&cfg.program, query, current_folder);
    run_program(&program, &args, &workdir, cfg.admin)
}

/// Execute a user-defined action on an entry.
pub fn run_custom_action(cfg: &ActionConfig, entry: &FileEntry) -> Result<()> {
    let path = entry.path.as_ref();
    let parent = entry.parent();
    let args: Vec<String> = split_template(&cfg.args)
        .iter()
        .map(|a| substitute_action_arg(a, path, parent))
        .collect();
    let workdir_t = substitute_action_arg(&cfg.workdir, path, parent);
    let workdir = resolve_workdir(&workdir_t, parent);
    let program = substitute_action_arg(&cfg.program, path, parent);
    run_program(&program, &args, &workdir, cfg.admin)
}

/// Resolve the target path of `mkdir <name>` / `touch <name>` relative to `base`.
pub fn resolve_builtin_target(base: &Path, q: &str) -> PathBuf {
    if Path::new(q).is_absolute() {
        PathBuf::from(q)
    } else if q == "~" || q.starts_with("~/") {
        expand_tilde(q)
    } else {
        base.join(q)
    }
}

/// Execute a built-in command. `Options` is handled by the UI itself.
pub fn run_builtin_command(
    cmd: BuiltinCommand,
    query: &str,
    current_folder: &str,
) -> Result<Option<String>> {
    let base = if current_folder.trim().is_empty() {
        directories::BaseDirs::new()
            .map(|b| b.home_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        PathBuf::from(current_folder)
    };
    let q = query.trim();
    match cmd {
        BuiltinCommand::Options => Ok(None),
        BuiltinCommand::Terminal => {
            let cwd = if base.is_dir() {
                base
            } else {
                directories::BaseDirs::new()
                    .map(|b| b.home_dir().to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("/"))
            };
            open_in_terminal(&cwd)?;
            Ok(Some(format!("Terminal · {}", cwd.display())))
        }
        BuiltinCommand::Mkdir => {
            if q.is_empty() {
                bail!("Usage: mkdir <folder name>");
            }
            let target = resolve_builtin_target(&base, q);
            fs::create_dir_all(&target)
                .with_context(|| format!("creating {}", target.display()))?;
            Ok(Some(format!("Created folder · {}", target.display())))
        }
        BuiltinCommand::Touch => {
            if q.is_empty() {
                bail!("Usage: touch <file name>");
            }
            let target = resolve_builtin_target(&base, q);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&target)
                .with_context(|| format!("creating {}", target.display()))?;
            Ok(Some(format!("Created file · {}", target.display())))
        }
        BuiltinCommand::Hosts => {
            open::that_detached("/etc/hosts").context("opening /etc/hosts")?;
            Ok(Some("/etc/hosts".to_string()))
        }
        BuiltinCommand::Sleep => {
            let mut cmd = Command::new("/usr/bin/pmset");
            cmd.arg("sleepnow");
            spawn_detached(&mut cmd).context("putting the Mac to sleep")?;
            Ok(Some("Sleep".to_string()))
        }
        BuiltinCommand::Lock => {
            let mut cmd = Command::new("/usr/bin/pmset");
            cmd.arg("displaysleepnow");
            spawn_detached(&mut cmd).context("locking the screen")?;
            Ok(Some("Lock Screen".to_string()))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Copy / cut / paste / trash
// ---------------------------------------------------------------------------------------------

/// In-app file clipboard (copy/cut/paste between Listary results).
#[derive(Clone, Debug, Default)]
pub struct FileClipboard {
    pub paths: Vec<String>,
    pub cut: bool,
}

impl FileClipboard {
    pub fn has_items(&self) -> bool {
        !self.paths.is_empty()
    }
}

/// Move paths to the macOS Trash.
pub fn move_to_trash(path: &Path) -> Result<()> {
    trash::delete(path).with_context(|| format!("moving {} to Trash", path.display()))
}

fn copy_recursively(src: &Path, dest: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        let target = fs::read_link(src)?;
        if dest.symlink_metadata().is_ok() {
            if dest.is_dir() {
                fs::remove_dir_all(dest)?;
            } else {
                fs::remove_file(dest)?;
            }
        }
        unix_fs::symlink(target, dest)?;
        return Ok(());
    }
    if meta.is_dir() {
        fs::create_dir_all(dest)?;
        for child in fs::read_dir(src)? {
            let child = child?;
            copy_recursively(&child.path(), &dest.join(child.file_name()))?;
        }
        let _ = fs::set_permissions(dest, meta.permissions());
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(src, dest)?;
    let _ = fs::set_permissions(dest, meta.permissions());
    Ok(())
}

/// If `dest` exists, add ` copy`, ` copy 2`, … before the extension.
pub fn unique_destination(dest: &Path) -> PathBuf {
    if !dest.exists() {
        return dest.to_path_buf();
    }
    let parent = dest.parent().unwrap_or_else(|| Path::new(""));
    let file_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "item".to_string());
    let (stem, ext) = match file_name.rfind('.') {
        Some(i) if i > 0 => (&file_name[..i], &file_name[i..]),
        _ => (file_name.as_str(), ""),
    };
    let mut n = 1u32;
    loop {
        let candidate_name = if n == 1 {
            format!("{stem} copy{ext}")
        } else {
            format!("{stem} copy {n}{ext}")
        };
        let candidate = parent.join(candidate_name);
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

/// Paste clipboard items into `target_dir`. Returns the created destination paths.
pub fn paste_into(clipboard: &FileClipboard, target_dir: &Path) -> Result<Vec<PathBuf>> {
    if !target_dir.is_dir() {
        bail!("Paste target is not a folder: {}", target_dir.display());
    }
    let mut created = Vec::new();
    for src_str in &clipboard.paths {
        let src = Path::new(src_str);
        if !src.exists() {
            bail!("Source no longer exists: {}", src.display());
        }
        let name = src
            .file_name()
            .ok_or_else(|| anyhow!("Cannot paste {}", src.display()))?;
        let dest_in_same_dir = src.parent() == Some(target_dir);
        let candidate = target_dir.join(name);
        // Never overwrite: conflicts become "name copy", "name copy 2", … like Finder.
        let dest = if dest_in_same_dir || candidate.exists() {
            unique_destination(&candidate)
        } else {
            candidate
        };

        if clipboard.cut && !dest_in_same_dir {
            match fs::rename(src, &dest) {
                Ok(()) => {}
                Err(_) => {
                    // Cross-volume move: copy then delete the source.
                    copy_recursively(src, &dest)?;
                    if src.is_dir() {
                        fs::remove_dir_all(src)?;
                    } else {
                        fs::remove_file(src)?;
                    }
                }
            }
        } else {
            copy_recursively(src, &dest)?;
        }
        created.push(dest);
    }
    Ok(created)
}

/// Remove every path in `paths` from the index (used after move/trash/paste by the UI).
pub fn kind_of_path(path: &Path) -> EntryKind {
    let meta = fs::symlink_metadata(path).ok();
    match meta {
        Some(m) if m.is_dir() => {
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_lowercase().ends_with(".app"))
            {
                EntryKind::App
            } else {
                EntryKind::Dir
            }
        }
        _ => EntryKind::File,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutions() {
        assert_eq!(
            substitute_command_arg("--search \"{query}\"", "rust lang", "/tmp"),
            "--search \"rust lang\""
        );
        assert_eq!(
            substitute_action_arg("{action_path:parent}", "/a/b/c.txt", "/a/b"),
            "/a/b"
        );
        let args: Vec<String> = split_template("--cd=\"{action_path:parent}\" \"{action_path}\"")
            .iter()
            .map(|a| substitute_action_arg(a, "/a/b/c.txt", "/a/b"))
            .collect();
        assert_eq!(args, vec!["--cd=/a/b", "/a/b/c.txt"]);
    }

    #[test]
    fn copy_and_paste_roundtrip() {
        let root = std::env::temp_dir().join(format!(
            "listary-mac-actions-{}-{}",
            std::process::id(),
            crate::model::now_secs()
        ));
        let _ = fs::remove_dir_all(&root);
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        fs::create_dir_all(src_dir.join("folder/sub")).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();
        fs::write(src_dir.join("folder/a.txt"), "hello").unwrap();
        fs::write(src_dir.join("folder/sub/b.txt"), "world").unwrap();

        let clip = FileClipboard {
            paths: vec![src_dir.join("folder").to_string_lossy().into_owned()],
            cut: false,
        };
        let created = paste_into(&clip, &dst_dir).unwrap();
        assert_eq!(created.len(), 1);
        assert_eq!(
            fs::read_to_string(created[0].join("a.txt")).unwrap(),
            "hello"
        );
        assert_eq!(
            fs::read_to_string(created[0].join("sub/b.txt")).unwrap(),
            "world"
        );
        assert!(src_dir.join("folder/a.txt").exists());

        // Copying again produces "folder copy".
        let created2 = paste_into(&clip, &dst_dir).unwrap();
        assert!(
            created2[0]
                .file_name()
                .unwrap()
                .to_string_lossy()
                .contains("copy")
        );

        // Cut moves the directory into a fresh target folder.
        let dst2 = root.join("dst2");
        fs::create_dir_all(&dst2).unwrap();
        let clip_cut = FileClipboard {
            paths: vec![src_dir.join("folder").to_string_lossy().into_owned()],
            cut: true,
        };
        let moved = paste_into(&clip_cut, &dst2).unwrap();
        assert!(dst2.join("folder").exists());
        assert!(!src_dir.join("folder").exists());
        assert!(!moved.is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
