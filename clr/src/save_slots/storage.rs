use super::*;
use std::collections::HashMap;

fn member<'a>(node: &'a N, field: &str) -> Option<&'a N> {
    let N::Obj(obj) = node else { return None };
    obj.meta
        .names
        .iter()
        .position(|n| n == field)
        .and_then(|i| obj.vals.get(i))
}

pub(super) fn meta(save: &str) -> Result<Metadata, String> {
    let outer = nrbf::parse(&b64_dec(save)).map_err(|_| "Unsupported save format.")?;
    let (Some(N::Str(_, inner)), Some(N::Str(_, checksum))) = (
        member(&outer.root, "playerData"),
        member(&outer.root, "checksum"),
    ) else {
        return Err("Missing save data or checksum.".into());
    };
    let bytes = b64_dec(inner);
    if b64_enc(&Md5::digest(&bytes)) != checksum.as_ref() {
        return Err("Save checksum does not match.".into());
    }
    let game = nrbf::parse(&bytes).map_err(|_| "Could not read the saved character.")?;
    if !matches!(&game.root, N::Obj(obj) if obj.meta.name == "PlayerData") {
        return Err("This file does not contain a saved character.".into());
    }
    let resolve = |node: &N| match node {
        N::Ref(i) => game.index.get(i).cloned(),
        other => Some(other.clone()),
    };
    let player = match member(&game.root, "playerName").and_then(resolve) {
        Some(N::Str(_, n)) => clean_label(&n, 34),
        _ => "".into(),
    };
    let time = member(&game.root, "totalPlaytime").and_then(resolve);
    let seconds = match time.as_ref().and_then(|t| member(t, "totalseconds")) {
        Some(N::P(Pv::F64(seconds))) if seconds.is_finite() && *seconds >= 0.0 => Some(*seconds),
        _ => None,
    };
    Ok(Metadata { player, seconds })
}

pub(super) fn clean_label(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect()
}

pub(super) fn read_save(path: &Path) -> Result<(String, Metadata), String> {
    let mut data = String::new();
    File::open(path)
        .and_then(|f| f.take(MAX_SAVE_BYTES + 1).read_to_string(&mut data))
        .map_err(|e| format!("Could not read the file: {e}"))?;
    if data.len() as u64 > MAX_SAVE_BYTES {
        return Err("The save file is too large.".into());
    }
    let metadata = meta(&data)?;
    Ok((data, metadata))
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_save_file(path, bytes, true)
}

pub(super) fn write_save_file(path: &Path, bytes: &[u8], replace: bool) -> std::io::Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let process = crate::host_platform::save_process_id();
    let temp = dir.join(format!(".save-{process}-{stamp}.tmp"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let written = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = written.and_then(|_| {
        if replace {
            crate::host_platform::replace_save(&temp, path)
        } else {
            crate::host_platform::publish_new_save(&temp, path)
        }
    });
    if !replace || result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

pub(super) fn slot_path(dir: &Path, slot: usize) -> PathBuf {
    if slot == 0 {
        ["NGUSaveSteam.txt", "NGUSave.txt"]
            .into_iter()
            .map(|n| dir.join(n))
            .filter(|p| p.is_file())
            .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
            .unwrap_or_else(|| dir.join("NGUSaveSteam.txt"))
    } else {
        dir.join("slots").join(format!("slot-{slot}.txt"))
    }
}

pub(crate) fn record_autosave_slot(dir: &Path, slot: usize, data: &[u8]) {
    let metadata = format!("{slot}\n{:x}", Md5::digest(data));
    if let Err(error) = atomic_write(&dir.join("autosave-slot.txt"), metadata.as_bytes()) {
        crate::elog!("Could not remember the autosave slot: {error}");
    }
}

pub(crate) fn autosave_written(vm: &Vm, path: &Path, data: &[u8]) {
    let state = &vm.eng.save_slots;
    if let Some(slot) = state.active_slot.filter(|_| state.home.is_some()) {
        let dir = Path::new(&vm.eng.save_dir);
        if path.parent() == Some(dir)
            && matches!(path.file_name().and_then(|name| name.to_str()), Some("NGUSaveSteam.txt" | "NGUSave.txt"))
            && !data.is_empty() {
            record_autosave_slot(dir, slot, data);
        }
    }
}

pub(crate) fn write_managed_file(vm: &mut Vm, filename: String, data: String) {
    let Some(data) = crate::host_platform::defer_autosave(vm, &filename, data) else {
        return;
    };
    let path = Path::new(&filename);
    match atomic_write(path, data.as_bytes()) {
        Ok(()) => autosave_written(vm, path, data.as_bytes()),
        Err(error) => autosave_failed(&error),
    }
}

/// The last autosave error, from the game's thread or the background writer, until the player is told.
static AUTOSAVE_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub(crate) fn autosave_failed(error: &std::io::Error) {
    crate::elog!("Could not write the autosave: {error}");
    *AUTOSAVE_ERROR.lock().unwrap() = Some(format!("Your game could not be saved! ({error})"));
}

/// Shows a failed autosave in the game's own message box and log. The original only wrote it to its debug log.
pub(crate) fn report_failed_autosave(vm: &mut Vm) {
    let Some(message) = AUTOSAVE_ERROR.lock().unwrap().take() else { return };
    if let Some(tooltip) = game_component(vm, "HoverTooltip") {
        let _ = game_call(vm, &tooltip, "showOverrideTooltip", vec![Value::str(&message), Value::F32(5.0)]);
    }
}

pub(super) fn autosave_slot(dir: &Path, path: &Path) -> Option<usize> {
    if fs::metadata(path).ok()?.len() > MAX_SAVE_BYTES { return None; }
    let data = fs::read(path).ok()?;
    if let Ok(info) = fs::read_to_string(dir.join("autosave-slot.txt")) {
        if let Some((slot, digest)) = info.split_once('\n') {
            if let Ok(index @ 0..=SLOT_COUNT) = slot.parse::<usize>() {
                if digest == format!("{:x}", Md5::digest(&data)) {
                    return (index > 0 && slot_path(dir, index).is_file()).then_some(index);
                }
            }
        }
    }
    // Older profiles can be associated only when exactly one slot matches.
    let mut matches = (1..ROW_COUNT).filter(|&index| {
        let slot = slot_path(dir, index);
        fs::metadata(&slot).is_ok_and(|m| m.len() == data.len() as u64)
            && fs::read(slot).is_ok_and(|save| save == data)
    });
    let index = matches.next()?;
    matches.next().is_none().then_some(index)
}

pub(super) fn play_time(seconds: f64) -> String {
    let s = seconds as u64;
    if s >= 86400 {
        format!("{}d {}h {:02}m", s / 86400, s / 3600 % 24, s / 60 % 60)
    } else if s >= 3600 {
        format!("{}h {:02}m", s / 3600, s / 60 % 60)
    } else {
        format!("{}m {:02}s", s / 60, s % 60)
    }
}

pub(super) fn date(time: SystemTime) -> String {
    let s = time
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let (year, month, day) = civil_from_days(s / 86400);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        s / 3600 % 24,
        s / 60 % 60
    )
}

thread_local! {
    /// What each save file said, with the size and the date it had then: decoding one takes about 0.1 s on a PS Vita.
    static READ: RefCell<HashMap<PathBuf, (u64, SystemTime, Metadata)>> = RefCell::default();
}

/// Name and play time of a save, decoded again only when its file changed. Loading always reads and checks the file itself.
fn known_meta(path: &Path) -> Result<Metadata, String> {
    let stamp = fs::metadata(path).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
    let known = READ.with_borrow(|read| {
        read.get(path).filter(|(len, date, _)| Some((*len, *date)) == stamp).map(|(.., info)| info.clone())
    });
    if let Some(info) = known {
        return Ok(info);
    }
    let (_, info) = read_save(path)?;
    if let Some((len, date)) = stamp {
        READ.with_borrow_mut(|read| read.insert(path.to_path_buf(), (len, date, info.clone())));
    }
    Ok(info)
}

pub(super) fn load_entries(dir: &Path) -> Vec<Entry> {
    (0..ROW_COUNT)
        .map(|i| {
            let path = slot_path(dir, i);
            if !path.exists() {
                return Entry::Empty;
            }
            match known_meta(&path) {
                Ok(info) => {
                    Entry::Save(info, fs::metadata(&path).and_then(|m| m.modified()).ok())
                }
                Err(_) => Entry::Invalid,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_write_keeps_the_previous_save() {
        let dir = std::env::temp_dir().join(format!("ngu-atomic-{}", std::process::id()));
        let save = dir.join("NGUSaveSteam.txt");
        atomic_write(&save, b"first").unwrap();
        atomic_write(&save, b"second").unwrap();
        assert_eq!(fs::read(&save).unwrap(), b"second");
        assert!(atomic_write(&save.join("inside-a-file.txt"), b"third").is_err());
        assert_eq!(fs::read(&save).unwrap(), b"second");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no temporary file is left");
        // the power went out after the old save was set aside and before the new one took its place
        fs::rename(&save, crate::host_platform::previous_of(&save)).unwrap();
        crate::host_platform::restore_interrupted(&dir);
        assert_eq!(fs::read(&save).unwrap(), b"second");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_save_is_decoded_again_once_its_file_changed() {
        let save = std::env::temp_dir().join(format!("ngu-known-{}.txt", std::process::id()));
        fs::write(&save, b"not a save").unwrap();
        assert!(known_meta(&save).is_err());
        let file = fs::metadata(&save).unwrap();
        let info = Metadata { player: "known".into(), seconds: None };
        READ.with_borrow_mut(|read| read.insert(save.clone(), (file.len(), file.modified().unwrap(), info)));
        assert!(known_meta(&save).is_ok_and(|info| info.player == "known"));
        fs::write(&save, b"another file").unwrap();
        assert!(known_meta(&save).is_err());
        fs::remove_file(&save).unwrap();
    }
}
