"""Local file helpers for downloads (write into ONE configured directory) and upload sources (read from ONE directory).
No network. Symlinks are never followed; files are created 0600 with O_EXCL (never overwrite); secret-looking names refused."""
import hashlib
import os
import stat

from .content import looks_secret_name, safe_local_name
from .errors import LocalPathError

_NOFOLLOW = getattr(os, "O_NOFOLLOW", 0)
_BINARY = getattr(os, "O_BINARY", 0)


def checked_dir(path, what):
    """The configured directory must exist and be a real directory. Returns its canonical path."""
    if not path or not isinstance(path, str):
        raise LocalPathError("%s is not configured" % what)
    real = os.path.realpath(path)
    try:
        st = os.lstat(real)
    except OSError:
        raise LocalPathError("%s does not exist" % what) from None
    if not stat.S_ISDIR(st.st_mode):
        raise LocalPathError("%s is not a directory" % what)
    return real


def write_new_file(directory, remote_name, data):
    """Create a NEW file <directory>/<safe name> (suffix ' (n)' on collision). Returns (path, size, sha256)."""
    base = checked_dir(directory, "download_dir")
    name = safe_local_name(remote_name)
    stem, dot, ext = name.rpartition(".")
    if not dot or not stem:
        stem, ext = name, ""
    else:
        ext = "." + ext
    for i in range(100):
        cand = name if i == 0 else "%s (%d)%s" % (stem, i, ext)
        path = os.path.join(base, cand)
        try:
            fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | _NOFOLLOW | _BINARY, 0o600)
        except FileExistsError:
            continue
        except OSError:
            raise LocalPathError("could not create the download file") from None
        try:
            with os.fdopen(fd, "wb") as fh:
                fh.write(data)
                fh.flush()
                os.fsync(fh.fileno())
        except BaseException:
            try:
                os.unlink(path)
            except OSError:
                pass
            raise
        return path, len(data), hashlib.sha256(data).hexdigest()
    raise LocalPathError("too many files with the same name in download_dir")


def remove_quietly(path):
    try:
        os.unlink(path)
    except OSError:
        pass


def read_upload_source(directory, rel_path, max_bytes):
    """rel_path is relative to upload_dir, no '..', no absolute path, no symlink anywhere, regular file, <= max_bytes,
    not secret-looking. Returns (basename, data, size, sha256)."""
    base = checked_dir(directory, "upload_dir")
    if not isinstance(rel_path, str) or not rel_path or "\x00" in rel_path or os.path.isabs(rel_path) or "\\" in rel_path:
        raise LocalPathError("local_path must be a relative path inside upload_dir")
    parts = rel_path.split("/")
    if any(p in ("", ".", "..") for p in parts):
        raise LocalPathError("local_path must be a relative path inside upload_dir")
    if any(looks_secret_name(p) for p in parts):
        raise LocalPathError("refusing to upload a file or folder with a secret-looking name")
    cur = base
    for i, p in enumerate(parts):
        cur = os.path.join(cur, p)
        try:
            st = os.lstat(cur)
        except OSError:
            raise LocalPathError("local file not found in upload_dir") from None
        if stat.S_ISLNK(st.st_mode):
            raise LocalPathError("symlinks are not followed")
        if i < len(parts) - 1 and not stat.S_ISDIR(st.st_mode):
            raise LocalPathError("local_path is not inside a directory")
    if not stat.S_ISREG(st.st_mode):
        raise LocalPathError("local_path is not a regular file")
    if st.st_size > max_bytes:
        raise LocalPathError("file is larger than max_upload_bytes (%d)" % max_bytes)
    try:
        fd = os.open(cur, os.O_RDONLY | _NOFOLLOW | _BINARY)
        with os.fdopen(fd, "rb") as fh:
            data = fh.read(max_bytes + 1)
    except OSError:
        raise LocalPathError("local file not readable") from None
    if len(data) > max_bytes:
        raise LocalPathError("file is larger than max_upload_bytes (%d)" % max_bytes)
    return parts[-1], data, len(data), hashlib.sha256(data).hexdigest()
