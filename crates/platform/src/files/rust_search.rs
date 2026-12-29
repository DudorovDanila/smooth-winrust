//! Local client for WinRust 0.9's rs-search-<drive> pipe protocol.
//! See HuhDept/WinRust, common/src/search and plugins/rust-search/src/main.rs.
//! No rs.exe invocations, volume scans, extra indexes or persistent query logs.
use super::Hit;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::path::Path;
use std::sync::{mpsc, Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LocalFree, ERROR_PIPE_BUSY, ERROR_SUCCESS, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
use windows::Win32::Security::{IsWellKnownSid, WinBuiltinAdministratorsSid, WinLocalSystemSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID};
use windows::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION;

const REQUEST_LIMIT: usize = 4096;
const REPLY_LIMIT: usize = 1024 * 1024;
const TIMEOUT: Duration = Duration::from_millis(800);

// Use the same trust boundary as rs-launcher. A regular user can squat a pipe name.
fn service_owned(file: &File) -> bool {
    let mut owner = PSID::default();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the file outlives the call. The owner SID is borrowed from the returned
    // descriptor, which we release exactly once after checking it.
    unsafe {
        let h = HANDLE(file.as_raw_handle());
        if GetSecurityInfo(h, SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut owner), None, None, None, Some(&mut sd)) != ERROR_SUCCESS {
            return false;
        }
        let trusted = !owner.0.is_null() && (IsWellKnownSid(owner, WinLocalSystemSid).as_bool() || IsWellKnownSid(owner, WinBuiltinAdministratorsSid).as_bool());
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        trusted
    }
}

fn ask(drive: char, request: &str) -> Option<String> {
    let pipe = format!(r"\\.\pipe\rs-search-{drive}");
    let mut options = OpenOptions::new();
    options.read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0);
    let mut retries = 4;
    let mut file = loop {
        match options.open(&pipe) {
            Ok(file) => break file,
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) && retries > 0 => {
                retries -= 1;
                thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return None,
        }
    };
    if !service_owned(&file) || file.write(request.as_bytes()).ok()? != request.len() {
        return None;
    }
    let mut bytes = Vec::new();
    let mut buf = [0; 16384];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) if bytes.len() + n <= REPLY_LIMIT => bytes.extend_from_slice(&buf[..n]),
            // The server ends a reply, including a zero-result reply, by disconnecting.
            Err(e) if matches!(e.raw_os_error(), Some(109 | 233)) => break,
            _ => return None,
        }
    }
    String::from_utf8(bytes).ok()
}

struct Job {
    request: Arc<str>,
    deadline: Instant,
    reply: mpsc::Sender<(char, String)>,
}

// A stalled drive cannot block the UI or accumulate search threads. Workers sleep
// on a channel between requests and connect only while Start is searching.
fn worker(drive: char) -> Option<&'static mpsc::SyncSender<Job>> {
    static WORKERS: [OnceLock<Option<mpsc::SyncSender<Job>>>; 26] = [const { OnceLock::new() }; 26];
    WORKERS[drive as usize - 'A' as usize]
        .get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<Job>(1);
            thread::Builder::new()
                .name(format!("rs-{drive}"))
                .spawn(move || {
                    for job in rx {
                        if Instant::now() < job.deadline {
                            if let Some(paths) = ask(drive, &job.request) {
                                let _ = job.reply.send((drive, paths));
                            }
                        }
                    }
                })
                .ok()?;
            Some(tx)
        })
        .as_ref()
}

// Match WinRust's case-insensitive, whole-component exclusions. An anchored
// rule starts with a drive. A relative rule begins with a backslash.
fn rules(text: &str) -> Vec<String> {
    let defaults = ["AppData", "Start Menu", "$Recycle.Bin", "System Volume Information", "Windows\\WinSxS", "WindowsApps"];
    text.trim_start_matches('\u{feff}')
        .lines()
        .chain(defaults)
        .filter_map(|line| {
            let s = line.trim().replace('/', "\\").to_lowercase();
            if s.is_empty() || s.starts_with('#') {
                return None;
            }
            let (root, rest) = match s.as_bytes() {
                [b'a'..=b'z', b':', ..] => s.split_at(2),
                _ => ("", s.as_str()),
            };
            let tail = rest.split('\\').map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\\");
            (!root.is_empty() || !tail.is_empty()).then(|| format!("{root}\\{tail}"))
        })
        .collect()
}

fn request(query: &str, rules: &[String]) -> Option<Arc<str>> {
    // Do not let pasted text inject exclusion lines or the daemon's LIST opcode.
    let query = query.trim();
    if query.len() > REQUEST_LIMIT || query.chars().count() < 2 || query.contains(char::is_control) {
        return None;
    }
    let mut out = query.to_string();
    for rule in rules {
        if out.len() + 1 + rule.len() <= REQUEST_LIMIT {
            out.push('\n');
            out.push_str(rule);
        }
    }
    Some(out.into())
}

fn usable(drive: char, path: &str, rules: &[String]) -> bool {
    // Reject paging notices, commands, foreign drives, UNC, traversal and alternate data streams.
    if !path.starts_with(drive)
        || path.get(1..3) != Some(":\\")
        || path[3..].contains([':', '/', '"', '<', '>', '|', '*', '?'])
        || path.contains(char::is_control)
        || path[3..].split('\\').any(|p| p.is_empty() || p.ends_with([' ', '.']))
    {
        return false;
    }
    // Recheck even the rules that didn't fit in the service's 4 KiB request.
    let lower = format!("{}\\", path.to_lowercase());
    !rules.iter().any(|rule| {
        if rule.ends_with('\\') {
            lower.starts_with(rule)
        } else if rule.starts_with('\\') {
            lower.match_indices(rule).any(|(i, _)| lower[i + rule.len()..].starts_with('\\'))
        } else {
            lower.strip_prefix(rule).is_some_and(|tail| tail.starts_with('\\'))
        }
    })
}

fn ranked(paths: &mut Vec<String>, query: &str, home: &str) {
    let q = query.to_lowercase();
    let first = q.split_whitespace().next().unwrap_or(&q);
    let home = format!("{}\\", home.to_lowercase());
    paths.sort_by_cached_key(|p| {
        let lower = p.to_lowercase();
        let name = lower.rsplit('\\').next().unwrap_or(&lower);
        let class = if name == q || name.rsplit_once('.').is_some_and(|(stem, _)| stem == q) {
            0
        } else if name.starts_with(&q) {
            1
        } else if name.starts_with(first) {
            2
        } else {
            3
        };
        (class, !lower.starts_with(&home), name.chars().count(), lower.len(), lower)
    });
    paths.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
}

/// None means no index replied. An empty successful search is final.
pub fn search(query: &str, max: usize) -> Option<Vec<Hit>> {
    let text = std::env::var_os("APPDATA").and_then(|dir| fs::read_to_string(Path::new(&dir).join(r"WinRust\search-exclude.txt")).ok()).unwrap_or_default();
    let exclusions = rules(&text);
    let Some(request) = request(query, &exclusions) else { return Some(vec![]) };
    let (tx, rx) = mpsc::channel();
    let deadline = Instant::now() + TIMEOUT;
    let mut answered = false;
    for drive in crate::stats::fixed() {
        if exclusions.contains(&format!("{}:\\", drive.to_ascii_lowercase())) {
            answered = true;
            continue;
        }
        if let Some(worker) = worker(drive) {
            let _ = worker.try_send(Job { request: request.clone(), deadline, reply: tx.clone() });
        }
    }
    drop(tx);
    let mut paths = Vec::new();
    while let Ok((drive, reply)) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        answered = true;
        paths.extend(reply.lines().filter(|p| usable(drive, p, &exclusions)).map(str::to_owned));
    }
    if !answered {
        return None;
    }
    ranked(&mut paths, query.trim(), &super::home().unwrap_or_default());
    Some(
        paths
            .into_iter()
            .filter_map(|path| {
                let name = Path::new(&path).file_name()?.to_str()?.to_owned();
                let folder = fs::symlink_metadata(&path).ok()?.is_dir();
                Some(Hit { name, path, folder })
            })
            .take(max)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_uses_one_query_and_bounded_utf8() {
        let filters = rules("\u{feff}# notes\nD:/Игры/Temp\nnode_modules\nE:");
        let wire = request("  Отчёт 2026  ", &filters).unwrap();
        assert!(wire.starts_with("Отчёт 2026\nd:\\игры\\temp\n\\node_modules\ne:\\\n"));
        for bad in ["", "я", "\u{2}list", "q\nD:", "foo\0bar", &"ю".repeat(2049)] {
            assert!(request(bad, &filters).is_none());
        }
        assert_eq!(request(&"ю".repeat(2048), &filters).unwrap().len(), REQUEST_LIMIT);
    }

    #[test]
    fn only_local_paths_matching_the_requested_drive() {
        for bad in [r"\\host\x", r"D:\file", r"C:\..\program.exe", r"C:\doc:stream", "C:", "... 11 more (page:2)", "\u{1}action", "https://example.test/"] {
            assert!(!usable('C', bad, &[]), "{bad}");
        }
        assert!(usable('C', r"C:\Фото\Моя семья.jpg", &[]));
    }

    #[test]
    fn exclusions_are_whole_components_and_apply_even_if_request_is_full() {
        let filters = rules("C:/Личное\nTemp\nD:\nA/B");
        assert!(!usable('D', r"D:\all", &filters));
        assert!(!usable('C', r"C:\ЛИЧНОЕ\example.txt", &filters));
        assert!(!usable('C', r"C:\work\TeMp\a.rs", &filters));
        assert!(!usable('C', r"C:\work\A\B", &filters));
        assert!(!usable('C', r"C:\Users\me\AppData\cache", &filters));
        assert!(usable('C', r"C:\Личное2\Tempest\a.rs", &filters));
        assert!(usable('E', r"E:\Личное\example.txt", &filters));
    }

    #[test]
    fn exact_match_then_prefix_then_substring_and_no_duplicates() {
        let mut paths = [r"C:\a\планета.txt", r"C:\доплан", r"E:\план.txt", r"C:\a\ПЛАНЕТА.txt"].map(str::to_string).to_vec();
        ranked(&mut paths, "ПЛАН", "C:\\a");
        assert_eq!(paths, [r"E:\план.txt", r"C:\a\планета.txt", r"C:\доплан"]);
    }
}
