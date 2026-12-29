//! Lossless dialog, file-list and drop admission. No filesystem calls on the UI thread.
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathError {
    NeedOneFile,
    InvalidPath,
    UnsupportedFormat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Package,
    OpenRaster,
    Png,
}

fn absolute(path: &Path) -> Result<(), PathError> {
    #[cfg(windows)]
    if path
        .components()
        .any(|part| matches!(part, Component::Normal(name) if name.to_str().is_some_and(|s|s.contains(':'))))
    {
        return Err(PathError::InvalidPath);
    }
    if !path.is_absolute()
        || path.to_str().is_none_or(|s| s.contains('\0'))
        || path.components().any(|p| matches!(p, Component::ParentDir))
    {
        return Err(PathError::InvalidPath);
    }
    Ok(())
}

fn suffix(path: &Path) -> Result<&str, PathError> {
    absolute(path)?;
    let raw = path.as_os_str();
    let name = path.file_name().ok_or(PathError::InvalidPath)?;
    if !raw.as_encoded_bytes().ends_with(name.as_encoded_bytes()) {
        return Err(PathError::InvalidPath);
    }
    path.extension().and_then(|value| value.to_str()).ok_or(PathError::UnsupportedFormat)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Asset {
    path: PathBuf,
    format: Format,
}

impl Asset {
    pub fn single(paths: &[PathBuf]) -> Result<Self, PathError> {
        let [path] = paths else { return Err(PathError::NeedOneFile) };
        let format = match suffix(path)?.to_ascii_lowercase().as_str() {
            "procraft" | "procreate" => Format::Package,
            "ora" => Format::OpenRaster,
            "png" => Format::Png,
            _ => return Err(PathError::UnsupportedFormat),
        };
        Ok(Self { path: path.clone(), format })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn format(&self) -> Format {
        self.format
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Destination(PathBuf);

impl Destination {
    pub fn new(path: PathBuf) -> Result<Self, PathError> {
        if !suffix(&path)?.eq_ignore_ascii_case("procraft") {
            return Err(PathError::UnsupportedFormat);
        }
        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

pub fn check_suggestion(directory: &Path, name: &str) -> Result<(), PathError> {
    absolute(directory)?;
    if name.is_empty() || name.contains(['/', '\\', ':', '\0']) {
        return Err(PathError::InvalidPath);
    }
    Destination::new(directory.join(name)).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_paths_survive_the_event_buffer() -> Result<(), PathError> {
        let root = std::env::temp_dir();
        for (name, format) in [
            ("水彩.PROCRAFT", Format::Package),
            ("ink.ProCreate", Format::Package),
            ("many.dots.ora", Format::OpenRaster),
            ("photo.PnG", Format::Png),
        ] {
            let event = vec![root.join(name)];
            let chosen = Asset::single(&event)?;
            drop(event);
            assert_eq!(chosen.path(), root.join(name));
            assert_eq!(chosen.format(), format);
        }
        Ok(())
    }

    #[test]
    fn never_guess_which_file_or_change_a_selected_extension() {
        let root = std::env::temp_dir();
        assert_eq!(Asset::single(&[]), Err(PathError::NeedOneFile));
        assert_eq!(Asset::single(&[root.join("a.png"), root.join("b.png")]), Err(PathError::NeedOneFile));
        for path in [
            PathBuf::from("relative.ora"),
            root.join("bad.png/"),
            root.join("../x.png"),
            root.join("x.zip"),
            root.join("x.png.exe"),
            root.join("x\0.png"),
            root.join(".png"),
        ] {
            assert!(Asset::single(&[path]).is_err());
        }
        for name in ["", "dir/file.procraft", "..\\bad.procraft", "other:stream.procraft", "x\0.procraft", "a.png", "a"]
        {
            assert!(check_suggestion(&root, name).is_err());
        }
        assert!(check_suggestion(&root, "art.v1.procraft").is_ok());
        assert!(Destination::new(root.join("art.png")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_lossy_core_paths() {
        use std::os::unix::ffi::OsStrExt;
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(b"/bad\xff.png"));
        assert_eq!(Asset::single(&[path]), Err(PathError::InvalidPath));
    }
}
