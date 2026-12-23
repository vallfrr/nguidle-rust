//! Host tuning: how the engine adapts to slow or limited storage and processors, chosen by the host.
use crate::save_slots::{atomic_write, record_autosave_slot};
use crate::Vm;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{fs, path::Path};

/// Behaviors a host with little memory, slow storage and a slow processor can switch on. All are off by
/// default; except `console_always`, none changes what the player sees or what a save contains.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostTuning {
    /// Write autosaves on a worker thread instead of inside the frame.
    pub background_autosave: bool,
    /// The save folder has no hard links and only this process writes to it.
    pub single_writer_storage: bool,
    /// Parse the startup fonts while the scene loads, and read the small pictures of hidden pages ahead, on worker threads.
    pub loading_workers: bool,
    /// Measure the layout time of each frame, for the host's trace (`ngu_layout_us`).
    pub time_layout: bool,
    /// The console mode is always on and its on / off setting is not offered (consoles). Unlike the other behaviors
    /// this one changes what the player sees; the scale choice stays.
    pub console_always: bool,
}

impl HostTuning {
    /// The bit values used by the C ABI function `ngu_set_host_tuning`.
    pub const BACKGROUND_AUTOSAVE: u32 = 1;
    /// See [`HostTuning::single_writer_storage`].
    pub const SINGLE_WRITER_STORAGE: u32 = 2;
    /// See [`HostTuning::loading_workers`].
    pub const LOADING_WORKERS: u32 = 4;
    /// See [`HostTuning::time_layout`].
    pub const TIME_LAYOUT: u32 = 8;
    /// See [`HostTuning::console_always`].
    pub const CONSOLE_ALWAYS: u32 = 16;

    /// Build from the C ABI bit set.
    pub fn from_bits(bits: u32) -> Self {
        Self {
            background_autosave: bits & Self::BACKGROUND_AUTOSAVE != 0,
            single_writer_storage: bits & Self::SINGLE_WRITER_STORAGE != 0,
            loading_workers: bits & Self::LOADING_WORKERS != 0,
            time_layout: bits & Self::TIME_LAYOUT != 0,
            console_always: bits & Self::CONSOLE_ALWAYS != 0,
        }
    }

    fn bits(self) -> u32 {
        [
            (self.background_autosave, Self::BACKGROUND_AUTOSAVE),
            (self.single_writer_storage, Self::SINGLE_WRITER_STORAGE),
            (self.loading_workers, Self::LOADING_WORKERS),
            (self.time_layout, Self::TIME_LAYOUT),
            (self.console_always, Self::CONSOLE_ALWAYS),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .fold(0, |bits, (_, bit)| bits | bit)
    }
}

static TUNING: AtomicU32 = AtomicU32::new(0);

/// Choose the tuning before opening a session. It applies to the whole process.
pub fn set_host_tuning(tuning: HostTuning) {
    TUNING.store(tuning.bits(), Ordering::Relaxed);
}

/// The tuning in force.
pub fn host_tuning() -> HostTuning {
    HostTuning::from_bits(TUNING.load(Ordering::Relaxed))
}

pub(crate) fn save_process_id() -> u32 {
    #[cfg(not(target_family = "wasm"))]
    if !host_tuning().single_writer_storage {
        return std::process::id();
    }
    0
}

/// Where the file replaced on a single-writer storage stays until the next replacement: `NGUSaveSteam.txt.previous`.
pub(crate) fn previous_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(PREVIOUS);
    name.into()
}
const PREVIOUS: &str = ".previous";

/// Puts a written file in the place of the old one. The Vita's rename first removes its target: there the old file is set
/// aside, so that a power cut between the two never leaves the player without a save.
pub(crate) fn replace_save(temp: &Path, path: &Path) -> std::io::Result<()> {
    if host_tuning().single_writer_storage && path.is_file() {
        fs::rename(path, previous_of(path))?;
    }
    fs::rename(temp, path)
}

/// Brings back the files whose replacement was interrupted (see `replace_save`). Called once, before anything is read.
pub(crate) fn restore_interrupted(dir: &Path) {
    for folder in [dir.to_path_buf(), dir.join("slots")] {
        for file in fs::read_dir(folder).into_iter().flatten().flatten() {
            let previous = file.path();
            let Some(path) = previous.to_str().and_then(|p| p.strip_suffix(PREVIOUS)).map(PathBuf::from) else { continue };
            if !path.exists() {
                crate::elog!("[save] {} was brought back after an interrupted write", path.display());
                let _ = fs::copy(&previous, &path);
            }
        }
    }
}

pub(crate) fn publish_new_save(temp: &Path, path: &Path) -> std::io::Result<()> {
    if host_tuning().single_writer_storage {
        // No hard links on this storage and the game has one writer.
        if path.try_exists()? {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        return fs::rename(temp, path);
    }
    // Publishing with a link fails atomically if another process filled the slot.
    fs::hard_link(temp, path)
}

enum AutosaveWork {
    Write(PathBuf, String, Option<usize>),
    Flush(std::sync::mpsc::SyncSender<()>),
}

pub(crate) struct BackgroundAutosave(std::sync::mpsc::SyncSender<AutosaveWork>);

impl BackgroundAutosave {
    fn new(profile: bool) -> std::io::Result<Self> {
        let (sender, receiver) = std::sync::mpsc::sync_channel(2);
        std::thread::Builder::new()
            .name("ngu-autosave".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                while let Ok(work) = receiver.recv() {
                    match work {
                        AutosaveWork::Write(path, data, slot) => {
                            let start = profile.then(std::time::Instant::now);
                            match atomic_write(&path, data.as_bytes()) {
                                Ok(()) => {
                                    if let (Some(dir), Some(slot)) = (path.parent(), slot) {
                                        record_autosave_slot(dir, slot, data.as_bytes());
                                    }
                                    if let Some(start) = start {
                                        crate::elog!(
                                            "[autosave] {} bytes written in {:?}",
                                            data.len(),
                                            start.elapsed()
                                        );
                                    }
                                }
                                Err(error) => crate::save_slots::autosave_failed(&error),
                            }
                        }
                        AutosaveWork::Flush(reply) => {
                            let _ = reply.send(());
                        }
                    }
                }
            })?;
        Ok(Self(sender))
    }

    fn flush(&self) {
        let (reply, complete) = std::sync::mpsc::sync_channel(0);
        if self.0.send(AutosaveWork::Flush(reply)).is_ok() {
            let _ = complete.recv();
        }
    }
}

pub(crate) fn flush_pending_autosave(vm: &Vm) {
    if let Some(writer) = &vm.eng.autosave_writer {
        writer.flush();
    }
}

pub(crate) fn before_managed_read(vm: &Vm, path: &Path) {
    if is_autosave_path(vm, path) {
        flush_pending_autosave(vm);
    }
}

fn is_autosave_path(vm: &Vm, path: &Path) -> bool {
    path.parent() == Some(Path::new(&vm.eng.save_dir))
        && matches!(
            path.file_name().and_then(|name| name.to_str()),
            Some("NGUSaveSteam.txt" | "NGUSave.txt")
        )
}

pub(crate) fn defer_autosave(vm: &mut Vm, filename: &str, data: String) -> Option<String> {
    if !host_tuning().background_autosave {
        return Some(data);
    }
    let data = if vm.eng.save_slots.has_home()
        && !data.is_empty()
        && is_autosave_path(vm, Path::new(filename))
    {
        if vm.eng.autosave_writer.is_none() {
            let profile = std::env::var_os("NGU_SAVE_DIR").is_some();
            vm.eng.autosave_writer = BackgroundAutosave::new(profile).ok();
        }
        if let Some(writer) = &vm.eng.autosave_writer {
            let job = AutosaveWork::Write(
                PathBuf::from(filename),
                data,
                vm.eng.save_slots.active_slot(),
            );
            match writer.0.send(job) {
                Ok(()) => return None,
                Err(std::sync::mpsc::SendError(AutosaveWork::Write(_, data, _))) => data,
                Err(_) => unreachable!(),
            }
        } else {
            data
        }
    } else {
        data
    };
    Some(data)
}
