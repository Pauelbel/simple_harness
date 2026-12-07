use serde::Serialize;
use std::{fs, path::Path};

pub(crate) fn write_app_json<T: Serialize + ?Sized>(file: &Path, value: &T) -> std::io::Result<()> {
    let directory = file.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer(temporary.as_file_mut(), value)?;
    temporary.persist(file)?;
    Ok(())
}
