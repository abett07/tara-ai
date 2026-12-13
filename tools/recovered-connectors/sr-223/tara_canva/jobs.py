"""Async-job polling, local export writing and upload reading. All time/sleep/transport are injectable."""
import hashlib
import os
import re
import stat
import time

from .errors import ExportError, JobFailed, JobTimeout, UploadError
from .config import UPLOAD_EXTENSIONS

_MAGIC = {"pdf": (b"%PDF-",), "png": (b"\x89PNG\r\n\x1a\n",), "jpg": (b"\xff\xd8\xff",)}
_SECRET_NAMES = re.compile(r"(?i)(^\.env|\.(pem|key|p12|pfx|kdbx)(\.|$)|^id_(rsa|dsa|ecdsa|ed25519)|credential|secret|passwd|password|token)")
_SAFE_NAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9 ._\-]{0,99}$")


def poll_job(fetch, job_id, timeout, interval, max_interval, sleep=time.sleep, clock=time.monotonic):
    """Call fetch(job_id) -> job dict until status is success (returned) or failed (JobFailed).
    in_progress / unknown statuses keep polling. Backs off x1.5 up to max_interval. JobTimeout after
    `timeout` seconds (it carries job_id; the job may still finish remotely)."""
    start, delay = clock(), max(interval, 0.05)      # never spin: at least 50 ms between polls
    max_interval = max(max_interval, delay)
    while True:
        job = fetch(job_id)
        status = job.get("status") if isinstance(job, dict) else None
        if status == "success":
            return job
        if status == "failed":
            err = job.get("error") if isinstance(job.get("error"), dict) else {}
            raise JobFailed("job failed: %s" % str(err.get("code") or "unknown")[:60])
        if clock() - start + delay > timeout:
            raise JobTimeout("job still running after %.0fs; check it later with its job id" % timeout, job_id)
        sleep(delay)
        delay = min(delay * 1.5, max_interval)


def check_magic(fmt, data):
    return any(data.startswith(m) for m in _MAGIC.get(fmt, ()))


def safe_export_dir(path):
    """Resolve and (if needed) create the export dir with mode 700. Returns the real path."""
    if not path:
        raise ExportError("no export_dir configured")
    os.makedirs(path, mode=0o700, exist_ok=True)
    real = os.path.realpath(path)
    if not os.path.isdir(real):
        raise ExportError("export_dir is not a directory")
    return real


def write_export_file(export_dir, name, data):
    """Create a NEW file (never overwrite), mode 600, no symlink following. Returns (path, sha256)."""
    if not re.match(r"^[A-Za-z0-9][A-Za-z0-9._\-]{0,150}$", name) or ".." in name:
        raise ExportError("unsafe export file name")
    path = os.path.join(export_dir, name)
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
    try:
        fd = os.open(path, flags, 0o600)
    except FileExistsError:
        raise ExportError("export file already exists; refusing to overwrite") from None
    except OSError:
        raise ExportError("cannot create export file") from None
    with os.fdopen(fd, "wb") as fh:
        fh.write(data)
    return path, hashlib.sha256(data).hexdigest()


def read_upload(upload_dir, relpath, max_bytes):
    """Read one allow-listed local file for an asset upload. Returns (name, bytes, sha256).
    Refuses absolute paths, '..', symlinks (file or parent), non-regular files, secret-looking names,
    non-image extensions, empty files and files over max_bytes."""
    if not upload_dir:
        raise UploadError("uploads are disabled (no upload_dir configured)")
    if not isinstance(relpath, str) or not relpath or os.path.isabs(relpath) or "\x00" in relpath:
        raise UploadError("path must be relative to upload_dir")
    parts = relpath.replace("\\", "/").split("/")
    if any(p in ("", ".", "..") for p in parts):
        raise UploadError("path must not contain empty, '.' or '..' parts")
    base = os.path.realpath(upload_dir)
    cur = base
    for p in parts:
        cur = os.path.join(cur, p)
        if os.path.islink(cur):
            raise UploadError("symlinks are not followed")
    name = parts[-1]
    if _SECRET_NAMES.search(name) or not _SAFE_NAME.match(name):
        raise UploadError("file name is not allowed")
    if os.path.splitext(name)[1].lower() not in UPLOAD_EXTENSIONS:
        raise UploadError("file type is not allowed")
    try:
        fd = os.open(cur, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
    except OSError:
        raise UploadError("file not readable") from None
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode):
            raise UploadError("not a regular file")
        if st.st_size == 0 or st.st_size > max_bytes:
            raise UploadError("file is empty or larger than the %d byte cap" % max_bytes)
        data = b""
        while len(data) <= max_bytes:
            chunk = os.read(fd, 1024 * 1024)
            if not chunk:
                break
            data += chunk
    finally:
        os.close(fd)
    if len(data) > max_bytes:
        raise UploadError("file grew past the size cap")
    return name, data, hashlib.sha256(data).hexdigest()
