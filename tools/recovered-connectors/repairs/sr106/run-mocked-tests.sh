#!/bin/bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
python3 - "$root" "$tmp" <<'PY'
import pathlib,sys,hashlib,json,shutil
root,tmp=map(pathlib.Path,sys.argv[1:]);src=root/'sr-105'
m=json.loads((root/'provenance/sr-105.json').read_text())
for p,v in m['files'].items():
 b=(src/p).read_bytes();assert hashlib.sha256(b).hexdigest()==v['sha256'],p
shutil.copytree(src,tmp/'src')
PY
patch -d "$tmp/src" -p1 --batch --forward < "$here/repair.patch"
printf 'qa:x:1000:1000:QA:/tmp:/bin/false\n' > "$tmp/passwd"
timeout 95s bwrap --unshare-all --die-with-parent --new-session --ro-bind /usr /usr --ro-bind /lib /lib --ro-bind /lib64 /lib64 --proc /proc --dev /dev --tmpfs /tmp --dir /etc --ro-bind "$tmp/passwd" /etc/passwd --ro-bind "$tmp/src" /src --chdir /src --clearenv --setenv PATH /usr/bin:/bin --setenv HOME /tmp --setenv TMPDIR /tmp --setenv LANG C.UTF-8 --setenv PYTHONDONTWRITEBYTECODE 1 /usr/bin/python3 -B -m unittest discover -s tests -t .
