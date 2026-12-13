"""Local evidence-file checks. A file may be uploaded only if ALL of these hold:
  * config.upload_dirs (the allow-list, empty by default) is non-empty and the file is inside one of those directories;
  * the path is absolute, contains no symlink anywhere (realpath == abspath), and is a regular, non-hidden file;
  * the extension is on a fixed list of document/evidence types and the name uses only plain characters;
  * 0 < size <= config.max_upload_bytes (hard ceiling 20 MiB), re-checked on the bytes actually read.
The file is opened with O_NOFOLLOW and read once into memory. Its SHA-256 goes into the draft; the same checks and the
same hash are required again at apply time (a changed file is refused). File CONTENT is never shown to the model."""
import hashlib
import os
import re
import stat

from .errors import UploadRefused

TYPES = {".pdf": "application/pdf", ".png": "image/png", ".jpg": "image/jpeg", ".jpeg": "image/jpeg",
         ".txt": "text/plain", ".csv": "text/csv", ".json": "application/json", ".md": "text/markdown",
         ".doc": "application/msword", ".docx": "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
         ".xls": "application/vnd.ms-excel", ".xlsx": "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"}
_NAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._ \-]{0,99}$")


def read_upload(cfg, path):
    """-> (info dict, bytes). info = {real_path, file_name, size, sha256, content_type}. Raises UploadRefused."""
    if not cfg.upload_dirs:
        raise UploadRefused("uploads are not configured (upload_dirs is empty)")
    if not isinstance(path, str) or not path or "\x00" in path or not os.path.isabs(path):
        raise UploadRefused("file_path must be an absolute path")
    if any(part in (".", "..") for part in path.split(os.sep)) or "//" in path:
        raise UploadRefused("the path must be normalized (no '.', '..' or empty parts)")
    real = os.path.realpath(path)
    if real != os.path.abspath(path):
        raise UploadRefused("the path contains a symbolic link or is not normalized; pass the real path")
    if not any(real != d and real.startswith(d.rstrip(os.sep) + os.sep) for d in cfg.upload_dirs):
        raise UploadRefused("file is not inside an allow-listed upload directory")
    name = os.path.basename(real)
    ext = os.path.splitext(name)[1].lower()
    if name.startswith(".") or not _NAME.match(name) or ext not in TYPES:
        raise UploadRefused("file name or type is not allowed (plain name, one of: %s)" % " ".join(sorted(TYPES)))
    try:
        st = os.lstat(real)
    except OSError:
        raise UploadRefused("file not found or not readable") from None
    if not stat.S_ISREG(st.st_mode):
        raise UploadRefused("not a regular file")
    cap = cfg.max_upload_bytes
    if st.st_size <= 0 or st.st_size > cap:
        raise UploadRefused("file is empty or larger than the %d byte cap" % cap)
    try:
        fd = os.open(real, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
    except OSError:
        raise UploadRefused("file not found or not readable") from None
    with os.fdopen(fd, "rb") as fh:
        data = fh.read(cap + 1)
    if not data or len(data) > cap or len(data) != st.st_size:
        raise UploadRefused("file changed while reading or is too large; refusing")
    return {"real_path": real, "file_name": name, "size": len(data), "sha256": hashlib.sha256(data).hexdigest(),
            "content_type": TYPES[ext]}, data
