//! The Agent's Media library (see CONTEXT.md): pictures and videos copied into PocketDeck's own
//! folder, so they can go to any phone without choosing them from disk again. Files are stored
//! as `<sha256>.<ext>`, so adding the same file twice keeps one copy.

use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime},
};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{agent::random_hex, media};

pub struct Library {
    dir: PathBuf,
    /// One change at a time: adds copy into the folder that lists and deletes read.
    lock: Mutex<()>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    /// `<sha256>.<ext>`: also the item's ID.
    pub name: String,
    /// Where the file is, for the window's thumbnail (served from the library folder only).
    pub path: PathBuf,
    pub size: u64,
    pub video: bool,
    /// A still picture of a video, made by the PC (the window can't draw a frame of some videos).
    pub thumb: Option<PathBuf>,
}

#[derive(Debug, Default, Serialize)]
pub struct AddReport {
    pub added: usize,
    /// Already in the library, so not copied again.
    pub duplicates: usize,
    /// One message per file that couldn't be added.
    pub problems: Vec<String>,
    /// The library item each picked file is now (added or already there), in picking order.
    pub names: Vec<String>,
}

impl Library {
    pub fn new(dir: PathBuf) -> Library {
        let _ = fs::create_dir_all(&dir);
        Library {
            dir,
            lock: Mutex::new(()),
        }
    }

    /// Everything in the library, oldest first.
    pub fn items(&self) -> Vec<Item> {
        let _one = self.lock.lock().unwrap();
        let mut files: Vec<_> = fs::read_dir(&self.dir)
            .map(|d| d.flatten().collect())
            .unwrap_or_default();
        files.retain(|f| f.file_name().to_str().is_some_and(is_library_name));
        files.sort_by_key(|f| (f.metadata().and_then(|m| m.modified()).ok(), f.file_name()));
        files
            .iter()
            .map(|f| {
                let name = f.file_name().to_string_lossy().into_owned();
                let thumb = self.thumb_path(&name);
                Item {
                    thumb: thumb.exists().then_some(thumb),
                    video: media::is_video(&name),
                    size: f.metadata().map_or(0, |m| m.len()),
                    path: f.path(),
                    name,
                }
            })
            .collect()
    }

    /// Copies each file in (blocking: reads every byte). Bad files are reported, not fatal.
    pub fn add(&self, paths: &[PathBuf]) -> AddReport {
        self.add_with_progress(paths, |_, _| {})
    }

    /// [Self::add], calling `progress(index in paths, percent copied)` whenever a file's whole
    /// percent changes (and 100 once it's in, or turned down).
    pub fn add_with_progress(&self, paths: &[PathBuf], progress: impl Fn(usize, u64)) -> AddReport {
        let mut report = AddReport::default();
        for (i, path) in paths.iter().enumerate() {
            let result = self.add_one(path, |p| progress(i, p));
            progress(i, 100);
            match result {
                Ok((true, name)) => {
                    report.added += 1;
                    report.names.push(name);
                }
                Ok((false, name)) => {
                    report.duplicates += 1;
                    report.names.push(name);
                }
                Err(e) => report.problems.push(e),
            }
        }
        report
    }

    /// The item's library name, and true if copied in or false if it was already there.
    fn add_one(&self, path: &Path, progress: impl Fn(u64)) -> Result<(bool, String), String> {
        let name = display_name(path);
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !media::is_supported(&ext) {
            return Err(format!(
                "\"{name}\" isn't a picture or video the phone can show."
            ));
        }
        let size = fs::metadata(path)
            .ok()
            .filter(|m| m.is_file())
            .ok_or_else(|| format!("Couldn't read \"{name}\"."))?
            .len();
        if size > media::MAX_FILE_BYTES {
            return Err(format!("\"{name}\" is bigger than 500 MB."));
        }
        // Copy and hash in one pass, into a temporary file inside the library folder (so the
        // final rename can't cross disks), then name it by its checksum.
        let temp = self.dir.join(format!(".adding-{}.tmp", random_hex(6)));
        let copied = (|| -> std::io::Result<String> {
            let mut from = File::open(path)?;
            let mut to = File::create(&temp)?;
            let mut hash = Sha256::new();
            let mut buf = vec![0u8; 256 * 1024];
            let (mut copied, mut shown) = (0u64, 0u64);
            loop {
                let n = from.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hash.update(&buf[..n]);
                to.write_all(&buf[..n])?;
                copied += n as u64;
                let now = percent(copied, size);
                if now != shown {
                    shown = now;
                    progress(now);
                }
            }
            to.sync_all()?;
            Ok(hex::encode(hash.finalize()))
        })();
        let result = match copied {
            Ok(sha) => {
                let _one = self.lock.lock().unwrap();
                let item = format!("{sha}.{ext}");
                let target = self.dir.join(&item);
                if target.exists() {
                    Ok((false, item))
                } else {
                    let newest = self.newest_modified();
                    // No early return here: the temporary file is removed below either way.
                    if let Err(e) = fs::rename(&temp, &target) {
                        let _ = fs::remove_file(&temp);
                        return Err(format!("Couldn't save \"{name}\": {e}"));
                    }
                    // Listed by modification time: keep the order things were added even when
                    // several land within the same second.
                    let stamp = SystemTime::now().max(newest + Duration::from_secs(1));
                    let _ = File::options()
                        .write(true)
                        .open(&target)
                        .and_then(|f| f.set_modified(stamp));
                    Ok((true, item))
                }
            }
            Err(e) => Err(format!("Couldn't copy \"{name}\": {e}")),
        };
        let _ = fs::remove_file(&temp);
        result
    }

    fn newest_modified(&self) -> SystemTime {
        fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| f.file_name().to_str().is_some_and(is_library_name))
            .filter_map(|f| f.metadata().and_then(|m| m.modified()).ok())
            .max()
            .unwrap_or(SystemTime::UNIX_EPOCH)
    }

    pub fn delete(&self, name: &str) -> Result<(), String> {
        if !is_library_name(name) {
            return Err("That isn't in the library.".into());
        }
        let _one = self.lock.lock().unwrap();
        let _ = fs::remove_file(self.thumb_path(name));
        fs::remove_file(self.dir.join(name)).map_err(|e| format!("Couldn't delete it: {e}"))
    }

    /// `thumbs/<name>.png`: the name the system previewer writes.
    fn thumb_path(&self, name: &str) -> PathBuf {
        self.dir.join("thumbs").join(format!("{name}.png"))
    }

    /// Makes the missing video thumbnails (blocking: about a second each). Videos without one
    /// still show in the window, drawn by the web view where it can.
    pub fn make_thumbs(&self) {
        let videos: Vec<String> = self
            .items()
            .into_iter()
            .filter(|i| i.video && i.thumb.is_none())
            .map(|i| i.name)
            .collect();
        for name in videos {
            make_thumb(&self.dir.join(&name), &self.dir.join("thumbs"));
        }
    }
}

/// macOS's own previewer, which decodes videos the web view won't.
#[cfg(target_os = "macos")]
fn make_thumb(video: &Path, out: &Path) {
    let _ = fs::create_dir_all(out);
    let _ = std::process::Command::new("qlmanage")
        .args(["-t", "-s", "256", "-o"])
        .arg(out)
        .arg(video)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

// shortcut: no PC-made thumbnails off macOS yet; add one (e.g. Windows' thumbnail cache) when PocketDeck ships there.
#[cfg(not(target_os = "macos"))]
fn make_thumb(_video: &Path, _out: &Path) {}

/// Whole percent of `size` done, 0–100 (an empty file counts as done).
fn percent(done: u64, size: u64) -> u64 {
    if size == 0 {
        100
    } else {
        done.min(size) * 100 / size
    }
}

/// `<64 hex>.<supported ext>`: anything else in the folder (or asked for) is ignored.
pub fn is_library_name(name: &str) -> bool {
    let Some((sha, ext)) = name.split_once('.') else {
        return false;
    };
    sha.len() == 64
        && sha
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        && media::is_supported(ext)
}

fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pocketdeck-lib-{}", random_hex(6)));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn copies_in_once_and_lists_oldest_first() {
        let src = temp_dir();
        let lib = Library::new(temp_dir());
        let a = file(&src, "sunset.PNG", b"sunset");
        let report = lib.add(&[a.clone(), file(&src, "clip.mp4", b"video")]);
        assert_eq!((report.added, report.duplicates), (2, 0));

        // Same bytes under another name: one copy.
        let again = lib.add(&[a, file(&src, "copy-of-sunset.png", b"sunset")]);
        assert_eq!((again.added, again.duplicates), (0, 2));
        // Both picks name the same item, so the window can tick it.
        assert_eq!(again.names.len(), 2);
        assert_eq!(again.names[0], again.names[1]);
        assert_eq!(report.names[0], again.names[0]);

        let items = lib.items();
        assert_eq!(items.len(), 2);
        assert!(items[0].name.ends_with(".png") && !items[0].video);
        assert!(items[1].video);
        assert_eq!(items[0].size, 6);
        // The original can go away: the library has its own copy.
        fs::remove_dir_all(&src).unwrap();
        assert!(lib.items()[0].path.exists());
        assert!(
            fs::read_dir(&lib.dir)
                .unwrap()
                .flatten()
                .all(|f| !f.file_name().to_string_lossy().ends_with(".tmp"))
        );
    }

    #[test]
    fn reports_copy_progress_per_file() {
        let src = temp_dir();
        let lib = Library::new(temp_dir());
        // 1 MiB: four 256 KiB pieces, so 25, 50, 75 and 100.
        let big = file(&src, "big.png", &vec![7u8; 1024 * 1024]);
        let seen = std::sync::Mutex::new(Vec::new());
        lib.add_with_progress(&[file(&src, "notes.txt", b"x"), big], |i, p| {
            seen.lock().unwrap().push((i, p))
        });
        let seen = seen.into_inner().unwrap();
        // A file that's turned down still finishes (so the window can drop its ring).
        assert_eq!(seen[0], (0, 100));
        assert_eq!(&seen[1..], &[(1, 25), (1, 50), (1, 75), (1, 100), (1, 100)]);
        assert_eq!(percent(0, 0), 100);
        assert_eq!(percent(5, 4), 100);
    }

    #[test]
    fn lists_in_the_order_things_were_added() {
        let src = temp_dir();
        let lib = Library::new(temp_dir());
        let paths: Vec<PathBuf> = (0..12)
            .map(|i| file(&src, &format!("{i}.png"), format!("item {i:02}").as_bytes()))
            .collect();
        lib.add(&paths);
        let names: Vec<String> = lib
            .items()
            .iter()
            .map(|i| fs::read_to_string(&i.path).unwrap())
            .collect();
        let expected: Vec<String> = (0..12).map(|i| format!("item {i:02}")).collect();
        assert_eq!(names, expected);
    }

    #[test]
    fn refuses_what_the_phone_cant_show() {
        let src = temp_dir();
        let lib = Library::new(temp_dir());
        let big = file(&src, "huge.mp4", b"");
        File::options()
            .write(true)
            .open(&big)
            .unwrap()
            .set_len(media::MAX_FILE_BYTES + 1)
            .unwrap();
        let report = lib.add(&[file(&src, "notes.txt", b"hi"), big, src.join("missing.png")]);
        assert_eq!(report.added, 0);
        assert_eq!(report.problems.len(), 3);
        assert!(report.problems[1].contains("500 MB"));
        assert!(lib.items().is_empty());
    }

    #[test]
    fn deletes_only_library_items() {
        let src = temp_dir();
        let lib = Library::new(temp_dir());
        lib.add(&[file(&src, "a.png", b"a")]);
        let name = lib.items()[0].name.clone();
        assert!(lib.delete("../../etc/passwd").is_err());
        assert!(lib.delete("notes.txt").is_err());
        lib.delete(&name).unwrap();
        assert!(lib.items().is_empty());
    }

    #[test]
    fn lists_and_deletes_a_videos_thumbnail() {
        let src = temp_dir();
        let lib = Library::new(temp_dir());
        lib.add(&[file(&src, "clip.mp4", b"video")]);
        let name = lib.items()[0].name.clone();
        assert_eq!(lib.items()[0].thumb, None);
        fs::create_dir_all(lib.dir.join("thumbs")).unwrap();
        fs::write(lib.thumb_path(&name), b"png").unwrap();
        // The thumbnails folder isn't an item itself.
        assert_eq!(lib.items().len(), 1);
        assert_eq!(lib.items()[0].thumb, Some(lib.thumb_path(&name)));
        lib.delete(&name).unwrap();
        assert!(!lib.thumb_path(&name).exists());
    }
}
