#!/bin/bash
# Explicit isolated QA only. Never installs/changes AppArmor, host seccomp, or production.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
browser=$(cd "$here/../.." && pwd)
test "$#" = 1 || { echo 'Usage: run.sh /path/to/exact-reviewed-project-seccomp.json';exit 2; }
base=$(realpath "$1");expected=$(cut -d' ' -f1 "$here/base-seccomp.sha256")
test "$(sha256sum "$base" | cut -d' ' -f1)" = "$expected"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
chmod 755 "$tmp";mkdir "$tmp/src";chmod 755 "$tmp/src"
for f in sessions.mjs native-auth.mjs native-transport.mjs; do install -m644 "$browser/$f" "$tmp/src/$f";done
python3 - "$base" "$tmp/seccomp.json" <<'PY'
import json,pathlib,sys
p=pathlib.Path(sys.argv[1]);j=json.loads(p.read_bytes());assert j['defaultAction']=='SCMP_ACT_ERRNO'
j['syscalls'].append({'names':['chroot'],'action':'SCMP_ACT_ALLOW','args':[],'comment':'Nested user namespace kernel-local capability; parent must fail chroot and have zero bounding/effective capabilities.'})
pathlib.Path(sys.argv[2]).write_text(json.dumps(j,indent=2)+'\n')
PY
# Only fixed confinement. No host credential, data mount, port, external network or added capability.
timeout -k 5s 65s docker run --rm --pull=never --network none --read-only --cap-drop ALL --security-opt no-new-privileges=true --security-opt apparmor=docker-default --security-opt "seccomp=$tmp/seccomp.json" --pids-limit 160 --memory 768m --cpus 1 --shm-size 128m --tmpfs /tmp:rw,nosuid,nodev,mode=1777 --tmpfs /home/pwuser:rw,nosuid,nodev,uid=1001,gid=1001,mode=0700 --user 1001:1001 --mount "type=bind,src=$tmp/src,dst=/src,readonly" --mount "type=bind,src=$here/probe.mjs,dst=/probe.mjs,readonly" --entrypoint node tara-playwright-desktop:1.64.1 /probe.mjs
