#!/usr/bin/env bash
# Signs what pack.sh wrote and publishes it to Maven Central as one deployment, through the
# publisher API of central.sonatype.com (https://central.sonatype.org/publish/publish-portal-api/).
# The files are the ones smoke.sh installed; nothing is built here. A version already on Central is
# left alone, so a release job can be run again (docs/release.md, "Maven Central").
# Plan: docs/plans/pending/0006-java-archunit.md, Step 10 (6F).
#
# Usage: wrappers/maven/publish.sh [--bundle-only <zip>] <repository-dir> <version>
#   MAVEN_GPG_PRIVATE_KEY    the armoured signing key; its public half is on a key server.
#   MAVEN_GPG_PASSPHRASE     the key's passphrase, when it has one.
#   MAVEN_CENTRAL_USERNAME   the name and the password of a Central portal user token.
#   MAVEN_CENTRAL_PASSWORD
#   --bundle-only            write the signed bundle and stop: no token, no upload.
#   CENTRAL_API, CENTRAL_FILES, CENTRAL_POLL_SECONDS  stand-ins for the tests of this script.
set -euo pipefail
bundle=""
if [ "${1:-}" = "--bundle-only" ]; then
  bundle="${2:?--bundle-only needs a file}"
  shift 2
fi
if [ $# -ne 2 ]; then
  sed -n '/^# Usage:/,/^set/p' "$0" | sed '$d' >&2
  exit 2
fi
repository="$(cd "$1" && pwd -P)"
version="$2"
api="${CENTRAL_API:-https://central.sonatype.com/api/v1/publisher}"
files="${CENTRAL_FILES:-https://repo1.maven.org/maven2}"

group=io/github/benbahrenburg
packages=(rulebearing rulebearing-maven-plugin rulebearing-junit5)
classifiers=(linux-x64 linux-x64-musl linux-arm64 macos-arm64 macos-x64 windows-x64)
for package in "${packages[@]}"; do
  for suffix in .pom .jar -sources.jar -javadoc.jar; do
    file="$group/$package/$version/$package-$version$suffix"
    [ -f "$repository/$file" ] || { echo "publish.sh: $file is not packed" >&2; exit 1; }
  done
done
for classifier in "${classifiers[@]}"; do
  file="$group/rulebearing/$version/rulebearing-$version-$classifier.jar"
  [ -f "$repository/$file" ] || { echo "publish.sh: $file is not packed" >&2; exit 1; }
done

if [ -z "$bundle" ]; then
  for name in MAVEN_CENTRAL_USERNAME MAVEN_CENTRAL_PASSWORD; do
    [ -n "${!name:-}" ] || { echo "publish.sh: $name is not set (docs/release.md)" >&2; exit 1; }
  done
  # One deployment publishes all three packages or none, so one of them speaks for all.
  status="$(curl -sS -o /dev/null -w '%{http_code}' "$files/$group/rulebearing/$version/rulebearing-$version.pom")"
  case "$status" in
    200) echo "maven central already has $version; nothing to publish"; exit 0 ;;
    404) ;;
    *) echo "publish.sh: $files answered $status for rulebearing $version" >&2; exit 1 ;;
  esac
fi
[ -n "${MAVEN_GPG_PRIVATE_KEY:-}" ] || { echo "publish.sh: MAVEN_GPG_PRIVATE_KEY is not set (docs/release.md)" >&2; exit 1; }

work="$(mktemp -d)"
GNUPGHOME="$work/g"
export GNUPGHOME
# shellcheck disable=SC2329 # the trap calls it
cleanup() {
  gpgconf --kill all >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT
mkdir -m 700 "$GNUPGHOME"
printf '%s\n' "$MAVEN_GPG_PRIVATE_KEY" | gpg --batch --quiet --import

# The poms and jars with their checksums; not maven-metadata.xml, which Central writes itself.
staged="$work/bundle"
for package in "${packages[@]}"; do
  mkdir -p "$staged/$group/$package"
  cp -R "$repository/$group/$package/$version" "$staged/$group/$package/$version"
done
find "$staged" -type f \( -name '*.pom' -o -name '*.jar' \) | LC_ALL=C sort | while IFS= read -r file; do
  printf '%s' "${MAVEN_GPG_PASSPHRASE:-}" |
    gpg --batch --quiet --yes --pinentry-mode loopback --passphrase-fd 0 --armor --detach-sign "$file"
done
(cd "$staged" && find . -type f | LC_ALL=C sort | zip -q -X "$work/bundle.zip" -@)
if [ -n "$bundle" ]; then
  cp "$work/bundle.zip" "$bundle"
  echo "$bundle: rulebearing $version, signed, not uploaded"
  exit 0
fi

# central <curl arguments>: a call with the token, which never appears on a command line.
token="$(printf '%s:%s' "$MAVEN_CENTRAL_USERNAME" "$MAVEN_CENTRAL_PASSWORD" | base64 | tr -d '\n')"
central() {
  printf 'header = "Authorization: Bearer %s"\n' "$token" | curl -sS --fail-with-body --config - "$@"
}
deployment="$(central --form "bundle=@$work/bundle.zip;type=application/octet-stream" \
  "$api/upload?publishingType=AUTOMATIC&name=rulebearing-$version")"
echo "uploaded rulebearing $version as deployment $deployment"
for _ in $(seq 1 120); do
  answer="$(central --request POST "$api/status?id=$deployment")"
  state="$(jq -r .deploymentState <<<"$answer")"
  case "$state" in
    PUBLISHED) echo "maven central: rulebearing $version is published"; exit 0 ;;
    FAILED)
      echo "publish.sh: Central refused deployment $deployment:" >&2
      jq .errors <<<"$answer" >&2
      exit 1
      ;;
    PENDING | VALIDATING | VALIDATED | PUBLISHING) sleep "${CENTRAL_POLL_SECONDS:-15}" ;;
    *) echo "publish.sh: unknown state of deployment $deployment: $answer" >&2; exit 1 ;;
  esac
done
echo "publish.sh: deployment $deployment is still $state after 120 checks; see https://central.sonatype.com/publishing/deployments" >&2
exit 1
