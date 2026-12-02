//! The Windows calls behind `source::rename`: a move that never replaces, and file identity.
use std::io;
use std::path::{Component, Path, Prefix};

/// `path` as a NUL-terminated wide string, in the `\\?\` form for an absolute path so that
/// long paths work as they do through `std::fs`.
#[must_use]
pub fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt as _;
    let mut components = path.components();
    let verbatim = match components.next() {
        Some(Component::Prefix(prefix))
            if components
                .clone()
                .all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
                && path.is_absolute() =>
        {
            let rest = components
                .filter_map(|c| match c {
                    Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\\");
            match prefix.kind() {
                Prefix::Disk(letter) => Some(format!("\\\\?\\{}:\\{rest}", char::from(letter))),
                Prefix::UNC(server, share) => Some(format!(
                    "\\\\?\\UNC\\{}\\{}\\{rest}",
                    server.to_string_lossy(),
                    share.to_string_lossy()
                )),
                _ => None,
            }
        }
        _ => None,
    };
    // A lossy name (unpaired surrogates) keeps the path as given.
    let lossless = verbatim.filter(|_| path.to_str().is_some());
    lossless
        .map_or_else(
            || path.as_os_str().encode_wide().collect::<Vec<_>>(),
            |text| text.encode_utf16().collect(),
        )
        .into_iter()
        .chain(std::iter::once(0))
        .collect()
}

/// The volume serial number and file index of the item at `path`, not following a link.
///
/// # Errors
/// Returns the error opening or querying the item.
pub fn file_id(path: &Path) -> io::Result<(u32, u32, u32)> {
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        GetFileInformationByHandle,
    };
    let file = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open for the duration of the call and `info` is a valid buffer.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

/// Moves `from` to `to`, never over an item.
///
/// `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` fails when `to` exists, atomically, whatever the file system (NTFS, `ReFS`, exFAT, FAT32, SMB);
/// `std::fs::rename` would replace it. Hard links, which FAT volumes lack, are not needed.
///
/// # Errors
/// Returns [`io::ErrorKind::AlreadyExists`] when `to` exists, or the move's error.
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both arguments are NUL-terminated UTF-16 strings that outlive the call.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
