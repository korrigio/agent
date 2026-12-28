#!/usr/bin/env bash
# Builds the pushed state of main and installs it on this computer (Linux), so that Felix can try each change at once.
# It publishes nothing. The app may stay open: the new version is there at its next start.
#
#   ~/.local/opt/korrigio-agent-test/releases/<commit>-<time>   the versions; the present one and the one before stay
#   …/current, …/previous                                       links to these two
#   …/releases/<commit>-<time>/data-before                      the app's data before the first start of this version
#   …/start.sh, …/log.txt                                       what the entry in the menu starts, and what the app says
set -euo pipefail

root="$HOME/.local/opt/korrigio-agent-test"
cd "$(dirname "${BASH_SOURCE[0]}")/.."
mkdir -p "$root/releases"
exec 9>"$root/.install.lock"
flock 9

# Several sessions work on this app. What is installed is exactly main, so none takes away what another one has pushed.
refuse_unless_at() {
  local head changes
  head="$(git rev-parse HEAD)"
  changes="$(git status --porcelain)"
  if [ "$head" != "$1" ] || [ -n "$changes" ]; then
    echo "refusing: this checkout is not exactly the pushed main ($1)" >&2
    exit 1
  fi
}
git fetch -q origin main
commit="$(git rev-parse origin/main)"
refuse_unless_at "$commit"
short="$(git rev-parse --short "$commit")"
present="$(readlink -f "$root/current")"
if [[ "$present" == "$root/releases/$short-"* && -x "$present/usr/bin/korrigio-agent" ]]; then
  echo "already installed: $short"
  exit 0
fi

pnpm install --frozen-lockfile
for part in runtime converter speech; do
  env -u NODE_OPTIONS pnpm exec deno task "$part"
done
rm -f src-tauri/target/release/bundle/deb/*.deb
pnpm tauri build --bundles deb -- --locked
# Somebody can have changed the files meanwhile.
refuse_unless_at "$commit"

staging="$(mktemp -d "$root/releases/.staging-XXXXXX")"
trap 'rm -rf "$staging"' EXIT
dpkg-deb -x src-tauri/target/release/bundle/deb/*.deb "$staging"
[ -x "$staging/usr/bin/korrigio-agent" ]
chmod 755 "$staging"
release="$root/releases/$short-$(date +%Y%m%dT%H%M%S)"
mv -T "$staging" "$release"

cat > "$root/start.sh.new" <<'START'
#!/usr/bin/env bash
# Starts the test copy of Korrigio Agent, see scripts/install-local.sh in its repository. Delete this folder to remove it.
set -euo pipefail
root="$(dirname "$(readlink -f "$0")")"
exec >>"$root/log.txt" 2>&1
release="$(readlink -e "$root/current")"
data="${XDG_DATA_HOME:-$HOME/.local/share}/de.korrigio.agent"
# A new version can change the stores so that an older one cannot read them. When the copy fails, it does not start.
exec 9>"$root/.start.lock"
flock 9
if [ -d "$data" ] && [ ! -e "$release/data-before" ] && ! pgrep -x korrigio-agent >/dev/null; then
  rm -rf "$release/data-before.new"
  cp -a "$data" "$release/data-before.new"
  mv "$release/data-before.new" "$release/data-before"
fi
exec env -u NODE_OPTIONS "$release/usr/bin/korrigio-agent" 9>&-
START
chmod 755 "$root/start.sh.new"
mv "$root/start.sh.new" "$root/start.sh"

# Renaming a link leaves no moment without one.
link() {
  ln -sfn "$1" "$root/$2.new"
  mv -T "$root/$2.new" "$root/$2"
}
if [ -d "$present" ]; then link "$present" previous; fi
link "$release" current
echo "installed $short: $(git log -1 --format=%s "$commit")"

# An app that is still open reads files of its own version. The list is never empty, because this script is in it;
# find ends with 1 at the programs of other users.
running="$(find /proc -maxdepth 2 -path '/proc/[0-9]*/exe' -printf '%l\n' 2>/dev/null)" || [ $? -eq 1 ]
if [ -z "$running" ]; then
  echo "cannot see which versions are open, so the old ones stay" >&2
  exit 0
fi
for old in "$root/releases"/*; do
  if [ "$old" = "$release" ] || [ "$old" = "$present" ] || [[ "$running" == *"$old/"* ]]; then continue; fi
  rm -rf "$old"
done
