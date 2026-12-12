//! Windows-only trusted path resolution. Pins ancestors and rejects reparse points and aliases.
use std::{
    ffi::c_void,
    fs::{File, OpenOptions},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};

const REPARSE: u32 = 0x400;
const BACKUP: u32 = 0x02000000;
const NO_FOLLOW: u32 = 0x00200000;
const SHARE_READ: u32 = 1;

#[repr(C)]
struct FileInfo {
    attributes: u32,
    creation: [u32; 2],
    access: [u32; 2],
    written: [u32; 2],
    volume: u32,
    size_high: u32,
    size_low: u32,
    links: u32,
    index_high: u32,
    index_low: u32,
}
#[link(name = "kernel32")]
extern "system" {
    fn SetFileInformationByHandle(file: *mut c_void, class: i32, info: *const u8, size: u32)
        -> i32;
    fn GetFileInformationByHandle(file: *mut c_void, info: *mut FileInfo) -> i32;
    fn GetFinalPathNameByHandleW(file: *mut c_void, path: *mut u16, length: u32, flags: u32)
        -> u32;
}

fn valid_name(s: &str) -> bool {
    let base = s
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !s.is_empty()
        && s.len() <= 255
        && !s.ends_with(['.', ' '])
        && !s.contains([':', '/', '\\', '<', '>', '"', '|', '?', '*', '~'])
        && !s.chars().any(|c| c.is_control())
        && !matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            base.strip_prefix(prefix).is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}
pub(super) fn clean(path: &str) -> Result<PathBuf, String> {
    let path = Path::new(path);
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err("Нужен абсолютный путь на локальном диске.".into());
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return Err("Сетевые и специальные пути запрещены.".into());
    };
    if parts.next() != Some(Component::RootDir) {
        return Err("Нужен абсолютный путь на локальном диске.".into());
    }
    let mut out = PathBuf::from(format!("{}:\\", (letter as char).to_ascii_uppercase()));
    for part in parts {
        let Component::Normal(name) = part else {
            return Err("Переходы по относительным путям запрещены.".into());
        };
        let name = name
            .to_str()
            .filter(|name| valid_name(name))
            .ok_or("Недопустимое имя файла или папки.")?;
        out.push(name);
    }
    Ok(out)
}

fn folded(path: &Path) -> String {
    path.to_string_lossy().to_uppercase()
}
pub(super) fn inside(path: &Path, root: &Path) -> bool {
    let path = folded(path);
    let root = folded(root);
    path == root
        || path
            .strip_prefix(root.trim_end_matches('\\'))
            .is_some_and(|tail| tail.starts_with('\\'))
}

fn open(path: &Path, directory: bool, write: bool) -> Result<File, String> {
    let file = OpenOptions::new()
        .read(true)
        .write(write)
        .share_mode(if write { 0 } else { SHARE_READ })
        .custom_flags(NO_FOLLOW | if directory { BACKUP } else { 0 })
        .open(path)
        .map_err(|e| format!("Не удалось открыть выбранный объект: {e}"))?;
    inspect(&file, directory)?;
    check_name(&file, path)?;
    Ok(file)
}

fn check_name(file: &File, path: &Path) -> Result<(), String> {
    let mut buffer = vec![0u16; 32768];
    let length = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            0,
        )
    } as usize;
    if length == 0 || length >= buffer.len() {
        return Err("Не удалось проверить точный путь.".into());
    }
    let final_path =
        String::from_utf16(&buffer[..length]).map_err(|_| "Неподдерживаемое имя объекта.")?;
    let actual = clean(
        final_path
            .strip_prefix(r"\\?\")
            .ok_or("Недопустимый конечный путь.")?,
    )?;
    if actual.as_os_str() != path.as_os_str() {
        return Err("Путь должен совпадать с фактическим именем и регистром файла.".into());
    }
    Ok(())
}
pub(super) fn inspect(file: &File, directory: bool) -> Result<(), String> {
    let metadata = file
        .metadata()
        .map_err(|_| "Невозможно проверить открытый объект.")?;
    if metadata.file_attributes() & REPARSE != 0 || metadata.is_dir() != directory {
        return Err("Ссылки, точки перенаправления и неожиданные типы объектов запрещены.".into());
    }
    if !directory {
        let mut info = std::mem::MaybeUninit::<FileInfo>::uninit();
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) };
        if ok == 0 || unsafe { info.assume_init() }.links != 1 {
            return Err("Файлы с несколькими ссылками запрещены.".into());
        }
    }
    Ok(())
}
fn disposition(file: &File, delete: u8) -> Result<(), String> {
    let ok = unsafe { SetFileInformationByHandle(file.as_raw_handle(), 4, &delete, 1) };
    if ok == 0 {
        return Err("Не удалось изменить состояние файла.".into());
    }
    Ok(())
}

#[cfg(test)]
pub(super) struct ReviewedDelete {
    pin: Pinned,
    file: File,
    revision: String,
}
#[cfg(test)]
impl ReviewedDelete {
    pub fn prepare(path: &Path) -> Result<Self, String> {
        if path.extension().and_then(|e| e.to_str()) != Some("txt") || super::critical(path) {
            return Err("Выберите обычный текстовый файл .txt.".into());
        }
        let pin = Pinned::parent(path.to_owned())?;
        let mut file = OpenOptions::new()
            .access_mode(0x80000000 | 0x00010000)
            .share_mode(0)
            .custom_flags(NO_FOLLOW)
            .open(path)
            .map_err(|_| "Файл недоступен.")?;
        inspect(&file, false)?;
        check_name(&file, path)?;
        let revision = super::operations::read(&mut file)?;
        Ok(Self {
            pin,
            file,
            revision,
        })
    }
    pub fn commit(mut self) -> Result<(), String> {
        use std::io::Seek;
        inspect(&self.file, false)?;
        check_name(&self.file, &self.pin.path)?;
        self.file
            .rewind()
            .map_err(|_| "Не удалось проверить ревизию.")?;
        if super::operations::read(&mut self.file)? != self.revision {
            return Err("Файл изменился.".into());
        }
        disposition(&self.file, 1)
    }
}

pub(super) struct Pinned {
    _ancestors: Vec<File>,
    pub path: PathBuf,
}
impl Pinned {
    pub fn parent(path: PathBuf) -> Result<Self, String> {
        let parent = path
            .parent()
            .ok_or("Путь не указывает на объект внутри папки.")?;
        let mut handles = Vec::new();
        let mut chain: Vec<_> = parent.ancestors().collect();
        chain.reverse();
        for folder in chain {
            handles.push(open(folder, true, false)?);
        }
        Ok(Self {
            _ancestors: handles,
            path,
        })
    }
    pub fn file(&self, write: bool) -> Result<File, String> {
        open(&self.path, false, write)
    }
    pub fn directory(&self) -> Result<File, String> {
        open(&self.path, true, false)
    }
    pub fn write_new(&self, bytes: &[u8]) -> Result<(), String> {
        use std::io::Write;
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .access_mode(0x40000000 | 0x00010000) // GENERIC_WRITE | DELETE for rollback
            .custom_flags(NO_FOLLOW)
            .open(&self.path)
            .map_err(|e| format!("Не удалось создать файл: {e}"))?;
        inspect(&file, false)?;
        check_name(&file, &self.path)?;
        // Mark only our newly created file for cleanup on close until its full contents are synced.
        disposition(&file, 1)?;
        (&file)
            .write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| "Не удалось записать новый файл.")?;
        disposition(&file, 0)
    }
}
pub(super) fn validate_directory(path: &Path) -> Result<(), String> {
    Pinned::parent(path.to_owned())?.directory().map(|_| ())
}
