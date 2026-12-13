#!/bin/bash
set -euo pipefail
root=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -f "$tmp/passwd"; rmdir "$tmp"' EXIT
printf 'qa:x:1000:1000:QA:/tmp:/bin/false\n' > "$tmp/passwd"
for sr in 038 044 086 096 102 104 114 120 189 195 211 218 219 220 222 223 224 228; do
  echo "SR-$sr"
  timeout 90s bwrap --unshare-all --die-with-parent --new-session \
    --ro-bind /usr /usr --ro-bind /lib /lib --ro-bind /lib64 /lib64 \
    --proc /proc --dev /dev --tmpfs /tmp --dir /etc --ro-bind "$tmp/passwd" /etc/passwd \
    --ro-bind "$root/sr-$sr" /src --chdir /src --clearenv \
    --setenv PATH /usr/bin:/bin --setenv HOME /tmp --setenv TMPDIR /tmp \
    --setenv LANG C.UTF-8 --setenv PYTHONDONTWRITEBYTECODE 1 \
    /usr/bin/python3 -B -m unittest discover -s tests -t .
done
