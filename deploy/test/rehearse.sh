#!/usr/bin/env bash
# Sets the site up on a throwaway machine, releases it, backs it up, restores
# the backup, and releases a broken commit to see that the site survives it.
# Runs in GitHub Actions. Never run it on a machine you want to keep.
set -euo pipefail
[[ "${CI:-}" == true && $EUID -eq 0 ]] || { echo "only for CI, as root" >&2; exit 1; }
cd "$(dirname "$0")/../.."

REPO=/srv/zongrui/repo.git
WORK=/var/tmp/rehearsal

step() { printf '\n\033[1;34m#### %s\033[0m\n' "$*"; }
fail() { printf '\033[31mFAILED: %s\033[0m\n' "$*" >&2; journalctl -u 'zongrui*' -n 60 --no-pager; exit 1; }
site() { curl -sS --max-time 20 -H "Host: ${HOST:-zongruichd.cn}" "$@"; }

# expect STATUS PATH [HEADER-PATTERN]
expect() {
  local reply
  reply="$(site -o /dev/null -D - "http://127.0.0.1:18080$2")"
  head -n1 <<<"$reply" | grep -q " $1" || fail "$2: expected $1, got: $reply"
  [[ -z "${3:-}" ]] || grep -qiE "$3" <<<"$reply" || fail "$2: no header like $3 in: $reply"
  echo "ok $1 $2"
}

check_site() {
  expect 200 / "content-security-policy: default-src 'self'"
  expect 200 /archive/
  expect 200 /projects/
  expect 200 /gallery/
  expect 308 /about/ "location: /"
  expect 200 /console/ 'cache-control: no-store'
  expect 200 /speculation-rules.json 'speculationrules\+json'
  expect 200 /api/v1/site
  expect 200 /rss.xml
  expect 200 /articles/rss.xml
  expect 200 /sitemap.xml
  expect 200 /robots.txt
  expect 404 /nothing-here/
  expect 404 /_image/?href=/avatar.jpg
  expect 308 /articles/some-article/ 'location: /posts/some-article/'
  expect 200 "$(site http://127.0.0.1:18080/ | grep -oE '/_astro/[^"]+\.css' | head -n1)" immutable
  for old in www.zongruichd.cn zongrui.org www.zongrui.org v2.zongrui.org; do
    HOST=$old expect 301 '/archive/?tag=a' 'location: https://zongruichd.cn/archive/\?tag=a'
  done
  HOST=media.zongrui.org expect 301 /media/none.webp 'location: https://media.zongruichd.cn/media/none.webp'
  HOST=media.zongruichd.cn expect 404 /media/none.webp
  grep -q '<link rel="canonical" href="https://zongruichd.cn/' <<<"$(site http://127.0.0.1:18080/)" || fail "the pages name another domain"
}

# language WANTED [CURL-ARGUMENT...]: asks twice, for the second answer may
# come from the cache.
language() {
  local wanted="$1" page
  shift
  for _ in 1 2; do
    page="$(site "$@" http://127.0.0.1:18080/)"
    grep -q "<html lang=\"$wanted\"" <<<"$page" || fail "expected a page in $wanted for: $*"
  done
  echo "ok $wanted $*"
}

check_languages() {
  language zh-CN
  language zh-CN -H 'Accept-Language: zh-CN,zh;q=0.9,en;q=0.8'
  language zh-Hant -H 'Accept-Language: zh-TW,zh;q=0.9,en-US;q=0.8'
  language zh-Hant -H 'Accept-Language: zh-Hant-HK, en;q=0.5'
  language zh-CN -H 'Accept-Language: zh-Hans-HK'
  language en -H 'Accept-Language: en-US,en;q=0.9,zh-CN;q=0.8'
  language zh-Hant -H 'Accept-Language: ja, zh-HK;q=0.9, en;q=0.8'
  language en -H 'Accept-Language: fr-FR,fr;q=0.9'
  language en -H 'Accept-Language: zh-CN' -H 'Cookie: a=b; zr_lang=en'
  language zh-Hant -H 'Accept-Language: en' -H 'Cookie: zr_lang=zh-Hant'
  language en -H 'Accept-Language: en' -H 'Cookie: zr_lang=nonsense'
}

push() { runuser -u zongrui -- git -C "$WORK/clone" push --force "$REPO" "$1" 2>&1 | tee "$WORK/push.log"; }

# The site does not start without a Turnstile secret; the example value is refused.
configure() { sed -i "s/^ZR_TURNSTILE_SECRET=.*/ZR_TURNSTILE_SECRET=rehearsal/" /etc/zongrui/site.env; }

step "a server with BaoTa's nginx paths"
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq nginx sqlite3 >/dev/null
systemctl stop nginx
mkdir -p /www/server/nginx/{sbin,conf} /www/server/panel/vhost/nginx /www/wwwlogs "$WORK"
ln -sf /usr/sbin/nginx /www/server/nginx/sbin/nginx
cat > /etc/nginx/nginx.conf <<'CONF'
user www-data;
pid /run/nginx.pid;
events {}
http {
    include /etc/nginx/mime.types;
    # BaoTa caches every site.
    proxy_cache_path /var/cache/nginx-test keys_zone=cache_one:1m;
    proxy_cache cache_one;
    include /www/server/panel/vhost/nginx/*.conf;
}
CONF
cp /etc/nginx/nginx.conf /www/server/nginx/conf/nginx.conf
systemctl start nginx
ssh-keygen -q -t ed25519 -N '' -f "$WORK/key"
git clone -q . "$WORK/clone"

step "set up"
bash deploy/bootstrap.sh "$WORK/key.pub"
configure
chown -R zongrui:zongrui "$WORK/clone"

step "release"
push "HEAD:refs/heads/main"
grep -q 'done:' "$WORK/push.log" || fail "the release did not finish"
check_site
check_languages
systemctl is-active zongrui.service zongrui-web.service
! journalctl -u zongrui.service -u zongrui-web.service --no-pager | grep ERROR || fail "errors in the log"
zongrui-admin create-admin tester | grep -o 'https://zongruichd.cn/console/setup/' || fail "no setup link"

step "back up and restore"
cat > /etc/zongrui/restic.env <<'CONF'
RESTIC_REPOSITORY=/var/cache/zongrui-backup/repository
RESTIC_PASSWORD=rehearsal
CONF
install -d -o zongrui -g zongrui -m 0700 /var/cache/zongrui-backup
runuser -u zongrui -- env RESTIC_REPOSITORY=/var/cache/zongrui-backup/repository RESTIC_PASSWORD=rehearsal restic init --quiet
systemctl start zongrui-backup.service || fail "backup"
systemctl start zongrui-restore-check.service || fail "restore check"
journalctl -u zongrui-restore-check.service --no-pager | grep 'verified the database' || fail "nothing was verified"

step "a release that does not start"
GOOD="$(readlink -f /srv/zongrui/current)"
runuser -u zongrui -- sed -i 's/entry\.mjs/missing.mjs/' "$WORK/clone/deploy/systemd/zongrui-web.service"
runuser -u zongrui -- git -C "$WORK/clone" -c user.name=ci -c user.email=ci@localhost commit -qam broken
push "HEAD:refs/heads/main"
grep -q 'previous release is serving again' "$WORK/push.log" || fail "no rollback"
[[ "$(readlink -f /srv/zongrui/current)" == "$GOOD" ]] || fail "current was not switched back"
check_site

step "files of the release before"
[[ "$(readlink -f /srv/zongrui/previous)" == "$GOOD" ]] || fail "the release before is not kept in reach"
mkdir -p "$WORK/older/web/dist/client/_astro"
echo 'a{}' > "$WORK/older/web/dist/client/_astro/older.css"
chmod -R a+rX "$WORK/older"
ln -sfn "$WORK/older" /srv/zongrui/previous
expect 200 /_astro/older.css immutable
expect 404 /_astro/none.css

step "all good"
