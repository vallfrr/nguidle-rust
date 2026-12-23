//! Access to the prepared data: folder (PC) or single `ngu.pak` archive (Vita), + log.
use std::collections::HashMap;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::sync::Mutex;

struct Pak {
    f: std::fs::File,
    idx: HashMap<String, (u64, u64)>,
}

static PAK: Mutex<Option<Pak>> = Mutex::new(None);
static DIR: Mutex<String> = Mutex::new(String::new());
static LOG: Mutex<Option<Log>> = Mutex::new(None);

enum Log {
    File(std::fs::File),
    Worker(std::sync::mpsc::Sender<String>),
}

/// `dir`: data folder. If `dir/ngu.pak` exists it is used.
pub fn init(dir: &str) {
    *DIR.lock().unwrap() = dir.to_string();
    if let Some(pak) = open_pak(&format!("{}/ngu.pak", dir)) {
        *PAK.lock().unwrap() = Some(pak);
    }
}

fn open_pak(path: &str) -> Option<Pak> {
    let file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut f = BufReader::new(file);
    let mut hdr = [0u8; 12];
    f.read_exact(&mut hdr).ok()?;
    if &hdr[..8] != b"NGUPAK1\0" {
        return None;
    }
    let n = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize;
    let mut idx = HashMap::new();
    for _ in 0..n {
        let mut l = [0u8; 2];
        if f.read_exact(&mut l).is_err() {
            break;
        }
        let nl = u16::from_le_bytes(l) as usize;
        let mut name = vec![0u8; nl];
        let mut rest = [0u8; 16];
        if f.read_exact(&mut name).is_err() || f.read_exact(&mut rest).is_err() {
            break;
        }
        let off = u64::from_le_bytes(rest[..8].try_into().unwrap());
        let size = u64::from_le_bytes(rest[8..].try_into().unwrap());
        // a cut or damaged archive must not ask for more memory than it holds
        if off.checked_add(size).is_some_and(|end| end <= len) {
            idx.insert(String::from_utf8_lossy(&name).to_string(), (off, size));
        }
    }
    Some(Pak { f: f.into_inner(), idx })
}

pub fn read(rel: &str) -> Option<Vec<u8>> {
    if let Some(glyph) = crate::glyphs::embedded(rel) {
        return Some(glyph);
    }
    if let Some(p) = PAK.lock().unwrap().as_mut() {
        if let Some(&(off, size)) = p.idx.get(rel) {
            let mut buf = vec![0u8; size as usize];
            let mut fill = |f: &mut std::fs::File| f.seek(SeekFrom::Start(off)).and_then(|_| f.read_exact(&mut buf));
            if fill(&mut p.f).is_err() {
                // a console can close open files while it sleeps: open the archive again once
                p.f = std::fs::File::open(format!("{}/ngu.pak", DIR.lock().unwrap())).ok()?;
                fill(&mut p.f).ok()?;
            }
            return Some(buf);
        }
        return None;
    }
    let d = DIR.lock().unwrap().clone();
    std::fs::read(format!("{}/{}", d, rel)).ok()
}

pub fn read_string(rel: &str) -> Option<String> {
    read(rel).map(|b| String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

pub fn set_log(path: &str) {
    if let Ok(f) = std::fs::File::create(path) {
        *LOG.lock().unwrap() = Some(Log::File(f));
    }
}

/// From now on a worker thread writes the log: a memory card can hold one line for several seconds, and the game with it.
/// Until this call each line is on the storage when `log` returns, so a failed start leaves its reason.
pub fn log_in_background() {
    let mut log = LOG.lock().unwrap();
    let Some(Log::File(mut file)) = log.take() else { return };
    let (sender, receiver) = std::sync::mpsc::channel::<String>();
    let worker = std::thread::Builder::new().name("ngu-log".into()).stack_size(64 * 1024);
    if worker.spawn(move || receiver.iter().for_each(|line| drop(writeln!(file, "{line}")))).is_ok() {
        *log = Some(Log::Worker(sender));
    }
}

pub fn log(s: &str) {
    match LOG.lock().unwrap().as_mut() {
        Some(Log::File(f)) => drop(writeln!(f, "{s}")),
        Some(Log::Worker(sender)) => drop(sender.send(s.to_string())),
        None => eprintln!("{s}"),
    }
}

#[macro_export]
macro_rules! elog {
    ($($arg:tt)*) => {
        $crate::assets::log(&format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_worker_keeps_every_line_in_order() {
        let path = std::env::temp_dir().join(format!("ngu-log-{}.txt", std::process::id()));
        super::set_log(path.to_str().unwrap());
        super::log("first");
        super::log_in_background();
        super::log("second");
        super::log("third");
        *super::LOG.lock().unwrap() = None;
        // other tests may log meanwhile
        let lines = || std::fs::read_to_string(&path).unwrap().lines().filter(|l| ["first", "second", "third"].contains(l)).count();
        let start = std::time::Instant::now();
        while lines() < 3 && start.elapsed().as_secs() < 10 { std::thread::yield_now(); }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.find("first") < text.find("second") && text.find("second") < text.find("third"), "{text}");
        assert_eq!(lines(), 3);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_file_larger_than_the_archive_is_left_out() {
        let mut b = b"NGUPAK1\0".to_vec();
        b.extend(2u32.to_le_bytes());
        for (name, off, size) in [("good", 60u64, 4u64), ("huge", 60, u64::MAX / 2)] {
            b.extend((name.len() as u16).to_le_bytes());
            b.extend(name.as_bytes());
            b.extend(off.to_le_bytes());
            b.extend(size.to_le_bytes());
        }
        b.resize(64, 7);
        let path = std::env::temp_dir().join(format!("ngu-pak-{}", std::process::id()));
        std::fs::write(&path, b).unwrap();
        let pak = super::open_pak(path.to_str().unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(pak.idx.contains_key("good") && !pak.idx.contains_key("huge"));
    }
}
