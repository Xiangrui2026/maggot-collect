#!/bin/bash
set -euo pipefail
cd /opt/maggot-collect
umask 077
exec 9>deploy.lock
flock -n 9 || exit 0
# Fetch artifacts for a planned database cutover without starting services.
stage=
if [[ ${1:-} == --stage ]]; then
 stage=${2:?expected revision required}
 [[ $stage =~ ^[0-9a-f]{40}$ ]]
else
 [[ ! -e pg-hold && -e pg-enabled ]] || exit 0
 grep -q '^COLLECT_DATABASE_URL=postgres' service.env
fi
export GIT_TERMINAL_PROMPT=0
url=https://github.com/Xiangrui2026/maggot-collect.git
previous=$(cat current 2>/dev/null || true)
if [[ -z $stage && $previous =~ ^[a-f0-9]{40}$ ]]; then
 bash ingress.sh
 if [[ -z $(REVISION="$previous" docker compose ps -q api) ]]; then
  REVISION="$previous" docker compose up -d --wait --pull never
 fi
fi
test -d channel.git || git init -q --bare channel.git
repo=(git --git-dir=channel.git)
head=$(timeout 35 git ls-remote --exit-code "$url" refs/heads/production | cut -f1)
[[ $head =~ ^[0-9a-f]{40}$ ]]
if [[ -z $stage && $head = "$(cat channel-head 2>/dev/null || true)" && $previous =~ ^[0-9a-f]{40}$ ]]; then exit 0; fi
timeout 180 "${repo[@]}" fetch -q --depth=1 "$url" refs/heads/production
commit=$("${repo[@]}" rev-parse FETCH_HEAD)
export REVISION
REVISION=$("${repo[@]}" show "$commit:revision")
[[ $REVISION =~ ^[0-9a-f]{40}$ ]]
[[ -z $stage || $REVISION == "$stage" ]]
[[ $("${repo[@]}" show "$commit:storage") == postgres-v1 ]]
dir=releases/$REVISION
install -d -m 0700 releases
if [[ ! -d $dir ]]; then
 work=$(mktemp -d -p releases)
 for f in collect web.tar.gz checksums; do "${repo[@]}" show "$commit:$f" > "$work/$f"; done
 (
   cd "$work"
   sha256sum collect web.tar.gz | cmp - checksums
   chmod 555 collect
   mkdir web
   python3 - <<'PY'
import tarfile
with tarfile.open('web.tar.gz') as tar:
    if any(not (m.isfile() or m.isdir()) for m in tar):
        raise ValueError('Unexpected web archive entry')
    tar.extractall('web',filter='data')
PY
   chmod -R a+rX web
   grep -q '<mc-root' web/index.html
 )
 mv "$work" "$dir"
fi
if [[ -n $stage ]]; then
 echo "$commit" > "staged-$REVISION"
 echo "Prepared PostgreSQL release $REVISION"
 exit 0
fi
verify() {
 docker compose up --wait --wait-timeout 80 -d --pull never || return 1
 bash ingress.sh || return 1
 curl -fsS --retry 10 --retry-delay 3 --retry-all-errors --max-time 9 https://collect.shitpool.click/api/health | jq -e '.ok==true' || return 1
 curl -fsS --max-time 10 https://collect.shitpool.click/ | grep '<mc-root' >/dev/null
}
if ! verify; then
 if [[ $previous =~ ^[0-9a-f]{40}$ && -f releases/$previous/postgres-v1 ]]; then
   REVISION="$previous" docker compose up --wait --wait-timeout 80 -d --pull never
 else
   echo 'No schema-compatible rollback available; manual diagnosis required.' >&2
 fi
 exit 1
fi
touch "$dir/postgres-v1"
if [[ $previous != "$REVISION" ]];then echo "$previous" > previous;fi
echo "$REVISION" > current.new
mv current.new current
echo "$commit" > channel-head
echo "Maggot Collect running $REVISION"
git --git-dir=channel.git gc --auto
