#!/usr/bin/env bash
# One-time (and safe to re-run) setup of zongruichd.cn on a Debian host that
# already runs BaoTa's nginx and cloudflared. Run as root from this directory:
#
#   bash bootstrap.sh /path/to/deploy-key.pub [more.pub ...]
#
# It only adds things: a `zongrui` user (git-shell), /srv/zongrui with a bare
# repo, /var/lib/zongrui, /etc/zongrui env files, systemd units, a sudo rule
# for the deploy script, and one nginx vhost on 127.0.0.1:18080. Existing
# sites and services are left alone; nginx is only reloaded if `nginx -t`
# passes. Run it again before the first deploy of a release that needs new
# tools, such as Rust.
set -euo pipefail
cd "$(dirname "$0")"

[[ $EUID -eq 0 ]] || { echo "run as root" >&2; exit 1; }
[[ $# -ge 1 ]] || { echo "usage: bash bootstrap.sh KEY.pub [KEY.pub ...]" >&2; exit 1; }

APP_USER=zongrui
BASE=/srv/zongrui
DATA=/var/lib/zongrui
NGINX_VHOST_DIR=/www/server/panel/vhost/nginx
NGINX_BIN=/www/server/nginx/sbin/nginx

step() { printf '\n\033[1m== %s\033[0m\n' "$*"; }

step "packages"
missing=()
for pkg in git sqlite3 restic curl xz-utils openssl build-essential; do
  dpkg -s "$pkg" >/dev/null 2>&1 || missing+=("$pkg")
done
if ((${#missing[@]})); then
  apt-get update -qq
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq "${missing[@]}"
fi
step "user"
grep -qx /usr/bin/git-shell /etc/shells || echo /usr/bin/git-shell >> /etc/shells
if ! id "$APP_USER" >/dev/null 2>&1; then
  useradd --system --create-home --home-dir "$BASE" --shell /usr/bin/git-shell "$APP_USER"
fi
# "*" = no password at all (not "locked"), so sshd accepts the key login;
# git-shell still limits the account to git push/fetch.
usermod -p '*' "$APP_USER"
# nginx serves /media straight from disk, so its user joins the app group.
NGINX_USER="$(awk '/^user/{gsub(";","",$2); print $2; exit}' /www/server/nginx/conf/nginx.conf 2>/dev/null || echo www)"
id "$NGINX_USER" >/dev/null 2>&1 && usermod -aG "$APP_USER" "$NGINX_USER"

install -d -o "$APP_USER" -g "$APP_USER" -m 0700 "$BASE/.ssh"
for key in "$@"; do
  grep -qxF "$(cat "$key")" "$BASE/.ssh/authorized_keys" 2>/dev/null || cat "$key" >> "$BASE/.ssh/authorized_keys"
done
chown "$APP_USER:$APP_USER" "$BASE/.ssh/authorized_keys"
chmod 0600 "$BASE/.ssh/authorized_keys"

step "node (private copy)"
# Node from nodejs.org, checksum-verified. It builds the frontend and runs it.
# The host's own node (if any) is not touched or relied on.
NODE_MAJOR=24
if [[ ! -x "$BASE/node/bin/node" ]]; then
  arch="$(dpkg --print-architecture)"; [[ "$arch" == amd64 ]] && arch=x64
  latest="https://nodejs.org/dist/latest-v$NODE_MAJOR.x"
  tarball="$(curl -fsSL "$latest/SHASUMS256.txt" | awk -v end="-linux-$arch.tar.xz" 'index($2, end) {print $2; exit}')"
  [[ -n "$tarball" ]] || { echo "could not find Node $NODE_MAJOR" >&2; exit 1; }
  work="$(mktemp -d)"
  curl -fsSL -o "$work/$tarball" "$latest/$tarball"
  curl -fsSL -o "$work/SHASUMS256.txt" "$latest/SHASUMS256.txt"
  (cd "$work" && grep " $tarball\$" SHASUMS256.txt | sha256sum -c -)
  install -d -o "$APP_USER" -g "$APP_USER" "$BASE/node"
  tar -xJf "$work/$tarball" -C "$BASE/node" --strip-components=1
  chown -R "$APP_USER:$APP_USER" "$BASE/node"
  rm -rf "$work"
fi
"$BASE/node/bin/node" --version

step "rust (private copy for builds)"
if [[ ! -x "$BASE/rust/cargo/bin/cargo" ]]; then
  target="$(uname -m)-unknown-linux-gnu"
  work="$(mktemp -d)"
  curl -fsSL -o "$work/rustup-init" "https://static.rust-lang.org/rustup/dist/$target/rustup-init"
  curl -fsSL "https://static.rust-lang.org/rustup/dist/$target/rustup-init.sha256" \
    | awk -v file="$work/rustup-init" '{print $1 "  " file}' | sha256sum -c -
  chmod 0755 "$work" "$work/rustup-init"
  install -d -o "$APP_USER" -g "$APP_USER" "$BASE/rust"
  runuser -u "$APP_USER" -- env HOME="$BASE" RUSTUP_HOME="$BASE/rust/rustup" CARGO_HOME="$BASE/rust/cargo" \
    "$work/rustup-init" -y --quiet --no-modify-path --profile minimal --default-toolchain stable
  rm -rf "$work"
fi
runuser -u "$APP_USER" -- env RUSTUP_HOME="$BASE/rust/rustup" "$BASE/rust/cargo/bin/cargo" --version

step "directories"
install -d -o "$APP_USER" -g "$APP_USER" -m 0755 "$BASE" "$BASE/releases"
install -d -o "$APP_USER" -g "$APP_USER" -m 0750 "$DATA" "$DATA/media"
install -d -o "$APP_USER" -g "$APP_USER" -m 0700 "$DATA/db" "$DATA/deploy-backups"
install -d -o root -g "$APP_USER" -m 0750 /etc/zongrui

step "repository"
if [[ ! -d "$BASE/repo.git" ]]; then
  runuser -u "$APP_USER" -- git init --quiet --bare --initial-branch=main "$BASE/repo.git"
fi
install -o "$APP_USER" -g "$APP_USER" -m 0755 bin/post-receive "$BASE/repo.git/hooks/post-receive"

step "environment files"
if [[ ! -f /etc/zongrui/site.env ]]; then
  rand() { openssl rand -hex 32; }
  sed -e "s/^ZR_RATE_LIMIT_SECRET=.*/ZR_RATE_LIMIT_SECRET=$(rand)/" \
      -e "s/^ZR_STATISTICS_SECRET=.*/ZR_STATISTICS_SECRET=$(rand)/" \
      site.env.example > /etc/zongrui/site.env
  echo "created /etc/zongrui/site.env — fill in Turnstile keys (and the old statistics secret)"
fi
chown root:"$APP_USER" /etc/zongrui/site.env
chmod 0640 /etc/zongrui/site.env
if [[ ! -f /etc/zongrui/restic.env ]]; then
  install -o root -g root -m 0600 restic.env.example /etc/zongrui/restic.env
  echo "created /etc/zongrui/restic.env from the example — fill in the R2 credentials"
fi

step "scripts"
install -m 0755 bin/zongrui-deploy /usr/local/sbin/zongrui-deploy
cat > /etc/sudoers.d/zongrui-deploy <<EOF
$APP_USER ALL=(root) NOPASSWD: /usr/local/sbin/zongrui-deploy
EOF
chmod 0440 /etc/sudoers.d/zongrui-deploy
visudo -cf /etc/sudoers.d/zongrui-deploy >/dev/null

# From the first release on, zongrui-deploy keeps all of these in step with the
# release that is running. Changing them here could break the live site.
if [[ ! -e "$BASE/current" ]]; then

install -m 0755 bin/zongrui-{admin,backup,restore-check} /usr/local/bin/

step "systemd"
install -m 0644 systemd/*.service systemd/*.timer /etc/systemd/system/
systemctl daemon-reload
systemctl enable zongrui.service zongrui-web.service >/dev/null
if grep -q '^RESTIC_REPOSITORY=s3:https://ACCOUNT_ID' /etc/zongrui/restic.env; then
  echo "backup timers not enabled yet: /etc/zongrui/restic.env still has placeholders"
else
  systemctl enable --now zongrui-backup.timer zongrui-restore-check.timer >/dev/null
fi

step "nginx"
install -m 0644 nginx/zongrui.org.conf "$NGINX_VHOST_DIR/zongrui.org.conf"
if "$NGINX_BIN" -t 2>&1; then
  "$NGINX_BIN" -s reload
  echo "nginx reloaded"
else
  rm -f "$NGINX_VHOST_DIR/zongrui.org.conf"
  echo "nginx config test failed; the zongrui vhost was removed again" >&2
  exit 1
fi

fi

step "done"
cat <<EOF
Next:
  1. Edit /etc/zongrui/site.env and /etc/zongrui/restic.env.
  2. Put the data in place (or start empty):
       $DATA/db/site.db   $DATA/media/
  3. From your machine:  git remote add deploy $APP_USER@<host>:$BASE/repo.git
                         git push deploy main
  4. sudo zongrui-admin create-admin <name>   (prints the one-time setup link)
EOF
