#!/bin/bash
set -euo pipefail
root=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -f "$tmp/passwd"; rmdir "$tmp"' EXIT
printf 'qa:x:1000:1000:QA:/tmp:/bin/false\n' > "$tmp/passwd"
for sr in 103 105 217 221 227; do
  args=(discover -s tests -t .)
  if [ "$sr" = 217 ]; then args=(discover -s tests); fi
  echo "SR-$sr"
  timeout 90s bwrap --unshare-all --die-with-parent --new-session \
    --ro-bind /usr /usr --ro-bind /lib /lib --ro-bind /lib64 /lib64 \
    --proc /proc --dev /dev --tmpfs /tmp --dir /etc --ro-bind "$tmp/passwd" /etc/passwd \
    --ro-bind "$root/sr-$sr" /src --chdir /src --clearenv \
    --setenv PATH /usr/bin:/bin --setenv HOME /tmp --setenv TMPDIR /tmp \
    --setenv LANG C.UTF-8 --setenv PYTHONDONTWRITEBYTECODE 1 \
    /usr/bin/python3 -B -m unittest "${args[@]}"
done
