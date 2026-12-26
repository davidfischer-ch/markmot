//! The extended attributes of a page, which the file replacing it takes.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io;

use rustix::fs::{
    XattrFlags, fgetxattr, fgetxattr_query, flistxattr, flistxattr_query, fremovexattr, fsetxattr,
};
use rustix::io::Errno;

/// The attribute holding a file's access control list on Linux.
pub(super) const ACCESS_LIST: &CStr = c"system.posix_acl_access";

/// Give `file` the extended attributes of `page`. The access control list of the folder, which a
/// new file takes, stays only on a page that has one. A file system without attributes has none to
/// copy.
pub(super) fn copy(page: &File, file: &File) -> io::Result<()> {
    let kept = |name: &CStr, error: io::Error| {
        let name = name.to_string_lossy();
        io::Error::new(
            error.kind(),
            format!("its attribute {name} cannot be kept: {error}"),
        )
    };
    let (names, own) = (names(page)?, names(file)?);
    for name in &names {
        let held = value(page, name).map_err(|error| kept(name, error))?;
        // One the system gave the new file already may be one no user sets.
        if own.contains(name) && value(file, name).is_ok_and(|own| own == held) {
            continue;
        }
        fsetxattr(file, name, &held, XattrFlags::empty())
            .map_err(|error| kept(name, error.into()))?;
    }
    let holds_list = |names: &[CString]| names.iter().any(|name| name.as_c_str() == ACCESS_LIST);
    if holds_list(&own) && !holds_list(&names) {
        fremovexattr(file, ACCESS_LIST)?;
    }
    Ok(())
}

/// Return the names of the extended attributes of `file`, none on a file system without them.
fn names(file: &File) -> io::Result<Vec<CString>> {
    let list = match read_whole(|| flistxattr_query(file), |buffer| flistxattr(file, buffer)) {
        Err(Errno::NOTSUP) => Vec::new(),
        list => list?,
    };
    Ok(list
        .split(|&byte| byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| CString::new(name).expect("the list is split at its zeros"))
        .collect())
}

/// Return the value of the extended attribute `name` of `file`.
pub(super) fn value(file: &File, name: &CStr) -> io::Result<Vec<u8>> {
    Ok(read_whole(
        || fgetxattr_query(file, name),
        |buffer| fgetxattr(file, name, buffer),
    )?)
}

/// Return the bytes `read` fills a buffer of the length `length` gives with, read again when they
/// have grown in between.
fn read_whole(
    length: impl Fn() -> rustix::io::Result<usize>,
    read: impl Fn(&mut [u8]) -> rustix::io::Result<usize>,
) -> rustix::io::Result<Vec<u8>> {
    loop {
        let mut buffer = vec![0; length()?];
        match read(&mut buffer) {
            Err(Errno::RANGE) => {}
            count => {
                buffer.truncate(count?);
                return Ok(buffer);
            }
        }
    }
}
