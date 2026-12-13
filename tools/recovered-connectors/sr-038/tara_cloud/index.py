"""Local file side: scanning the allow-listed sync paths, chunking and safe restore writes. Symlinks are never
followed, only regular files under sync_root are read, secrets-looking names are excluded (best effort, not DLP)."""
import fnmatch
import os
import stat
import tempfile

from .errors import (ChangedDuringSync, IntegrityError, InvalidPath, LimitExceeded, PathNotAllowed)
from .manifest import make_entry, validate_relpath

TRASH = ".tara_cloud_trash"
_NOFOLLOW = getattr(os, "O_NOFOLLOW", 0)


def is_excluded(rel, patterns):
    parts = rel.split("/")
    for pat in patterns:
        if fnmatch.fnmatchcase(rel, pat) or any(fnmatch.fnmatchcase(p, pat) for p in parts):
            return True
    return False


def open_regular(path):
    """Open read-only without following symlinks; must be a regular file. Returns (file object, stat)."""
    try:
        fd = os.open(path, os.O_RDONLY | _NOFOLLOW)
    except OSError:
        raise ChangedDuringSync("file vanished or is not readable") from None
    st = os.fstat(fd)
    if not stat.S_ISREG(st.st_mode):
        os.close(fd)
        raise ChangedDuringSync("not a regular file")
    return os.fdopen(fd, "rb"), st


def iter_chunks(path, chunk_size, size):
    """Yield chunk bytes; raises ChangedDuringSync if the size differs from the indexed size."""
    f, st = open_regular(path)
    total = 0
    with f:
        while True:
            data = f.read(chunk_size)
            if not data:
                break
            total += len(data)
            if total > size:
                break
            yield data
    if total != size:
        raise ChangedDuringSync("file changed while reading")


def _no_symlink_parts(root, rel):
    cur = root
    for part in rel.split("/"):
        cur = os.path.join(cur, part)
        if os.path.islink(cur):
            return False
    return True


def scan(cfg, sealer):
    """-> (files {rel: entry}, skipped [(rel, reason)]). Raises LimitExceeded / PathNotAllowed."""
    if not cfg.sync_root or not os.path.isdir(cfg.sync_root):
        raise PathNotAllowed("sync_root is not configured or not a directory")
    if not cfg.sync_paths:
        raise PathNotAllowed("no sync_paths configured: nothing is allowed to leave this device")
    root = os.path.realpath(cfg.sync_root)
    files, skipped, total = {}, [], 0

    def skip(rel, why):
        if len(skipped) < 500:
            skipped.append((rel, why))

    def add(rel):
        nonlocal total
        validate_relpath(rel)
        if rel in files:
            return
        full = os.path.join(root, rel)
        try:
            st = os.lstat(full)
        except OSError:
            return skip(rel, "unreadable")
        if not stat.S_ISREG(st.st_mode):
            return skip(rel, "not a regular file")
        if st.st_size > cfg.max_file_bytes:
            return skip(rel, "too large")
        if len(files) >= cfg.max_files:
            raise LimitExceeded("more than %d files" % cfg.max_files)
        total += st.st_size
        if total > cfg.max_total_bytes:
            raise LimitExceeded("more than %d bytes in total" % cfg.max_total_bytes)
        fh = sealer.new_hasher(b"file")
        ids = []
        for data in iter_chunks(full, cfg.chunk_size, st.st_size):
            fh.update(data)
            ids.append(sealer.keyed_id(b"chunk", data))
        files[rel] = make_entry(st.st_size, fh.hexdigest(), st.st_mode, st.st_mtime, ids)

    for sp in cfg.sync_paths:
        if is_excluded(sp, cfg.exclude_patterns):
            skip(sp, "excluded")
            continue
        if not _no_symlink_parts(root, sp):
            skip(sp, "symlink")
            continue
        full = os.path.join(root, sp)
        if os.path.isfile(full):
            add(sp)
        elif os.path.isdir(full):
            for dirpath, dirs, names in os.walk(full, followlinks=False):
                rel_dir = os.path.relpath(dirpath, root).replace(os.sep, "/")
                keep = []
                for d in sorted(dirs):
                    r = rel_dir + "/" + d
                    if is_excluded(r, cfg.exclude_patterns):
                        skip(r, "excluded")
                    elif os.path.islink(os.path.join(dirpath, d)):
                        skip(r, "symlink")
                    else:
                        keep.append(d)
                dirs[:] = keep
                for n in sorted(names):
                    r = rel_dir + "/" + n
                    if is_excluded(r, cfg.exclude_patterns):
                        skip(r, "excluded")
                    else:
                        try:
                            add(r)
                        except InvalidPath:
                            skip(r, "invalid name")
        else:
            skip(sp, "missing")
    return files, skipped


def resolve_target(cfg, target):
    """A restore target must be sync_root or inside it, or inside a configured restore_targets directory."""
    if not isinstance(target, str) or not os.path.isabs(target):
        raise PathNotAllowed("restore target must be an absolute path")
    real = os.path.realpath(target)
    allowed = [cfg.sync_root] if cfg.sync_root else []
    for a in list(allowed) + list(cfg.restore_targets):
        ra = os.path.realpath(a)
        if real == ra or real.startswith(ra.rstrip("/") + "/"):
            return real
    raise PathNotAllowed("restore target is not inside sync_root or restore_targets")


def safe_dest(target, rel):
    """Destination path for rel under target; refuses symlinked parents or a symlink/directory destination."""
    validate_relpath(rel)
    cur = target
    parts = rel.split("/")
    for part in parts[:-1]:
        cur = os.path.join(cur, part)
        if os.path.islink(cur) or (os.path.exists(cur) and not os.path.isdir(cur)):
            raise PathNotAllowed("restore path crosses a symlink or a non-directory")
    dest = os.path.join(cur, parts[-1])
    if os.path.islink(dest) or os.path.isdir(dest):
        raise PathNotAllowed("restore destination is a symlink or a directory")
    return dest


def write_restored(target, rel, entry, chunks_iter, sealer, trash_dir):
    """Write rel atomically: stream chunks into a temp file, verify the file digest, move any existing file into the
    trash directory (never deleted), then rename the temp file into place. Returns True if something was replaced."""
    dest = safe_dest(target, rel)
    d = os.path.dirname(dest)
    if not (os.path.realpath(d) + "/").startswith(os.path.realpath(target).rstrip("/") + "/"):
        raise PathNotAllowed("restore path escapes the target")
    os.makedirs(d, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=d, prefix=".tara-restore-")
    try:
        fh, n = sealer.new_hasher(b"file"), 0
        with os.fdopen(fd, "wb") as f:
            for data in chunks_iter:
                fh.update(data)
                n += len(data)
                if n > entry["size"]:
                    break
                f.write(data)
            f.flush()
            os.fsync(f.fileno())
        if n != entry["size"] or fh.hexdigest() != entry["sha"]:
            raise IntegrityError("restored file failed its integrity check; nothing was replaced")
        os.chmod(tmp, entry["mode"] & 0o777 or 0o600)
        replaced = os.path.lexists(dest)
        if replaced:
            t = safe_dest(trash_dir, rel)
            os.makedirs(os.path.dirname(t), exist_ok=True)
            os.replace(dest, t)
        os.replace(tmp, dest)
        return replaced
    except BaseException:
        if os.path.exists(tmp):
            os.unlink(tmp)
        raise


def file_digest(path, sealer, chunk_size):
    """Keyed digest of an existing local regular file, or None if absent/unreadable/not a regular file."""
    try:
        f, st = open_regular(path)
    except ChangedDuringSync:
        return None
    fh = sealer.new_hasher(b"file")
    with f:
        while True:
            data = f.read(chunk_size)
            if not data:
                break
            fh.update(data)
    return fh.hexdigest()
