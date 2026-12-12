"""Configure the installed proposal worker for an explicitly selected v11 DB.
No credential access, no silent migration, no automatic start."""
import os
import pathlib
import sqlite3
import stat
import sys

def main():
    if len(sys.argv) != 2:
        raise SystemExit("Usage: configure-proposal-worker.py /absolute/path/to/current-v11.sqlite3")
    p = pathlib.Path(sys.argv[1])
    if not p.is_absolute() or any(c in str(p) for c in ('\n','\r','"','\\','\0')):
        raise SystemExit("Use an absolute workspace path without control characters.")
    info = p.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_nlink != 1 or info.st_mode & 0o077:
        raise SystemExit("Workspace must be an existing private owner-only regular file.")
    with sqlite3.connect(p.as_uri() + "?mode=ro", uri=True) as db:
        if db.execute("PRAGMA user_version").fetchone()[0] != 11:
            raise SystemExit("Open/migrate the chosen workspace in the current native app first.")
        if not db.execute("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='scheduled_proposals')").fetchone()[0]:
            raise SystemExit("Current scheduling schema required.")
    root = pathlib.Path.home()/".config"/"tara"
    root.mkdir(mode=0o700, parents=True, exist_ok=True)
    if root.is_symlink() or root.stat().st_uid != os.getuid() or root.stat().st_mode & 0o022:
        raise SystemExit("Private configuration directory required.")
    fd = os.open(root/"proposal-worker.env", os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd,"w") as f:
        f.write(f'STILLROOM_DB_PATH="{p}"\n')
        f.flush()
        os.fsync(f.fileno())
    print("Worker workspace configured. Start explicitly: systemctl --user enable --now tara-proposal-worker.service")

if __name__=="__main__":
    main()
