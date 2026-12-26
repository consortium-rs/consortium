#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail

switch=${HERD_SWITCH:-consortium-herd}
package=herdtools7.7.59
digest=b66037448dbab4e63499e63ca73db0e7697b6aebd9bd1077174d887daa148626

if [[ ${1:-} == --setup ]]; then
    if [[ ! -f ${OPAMROOT:-$HOME/.opam}/config ]]; then
        opam init --bare --no-setup -y
    fi
    if ! opam switch list --short | grep -Fxq "$switch"; then
        opam switch create "$switch" ocaml-base-compiler.4.14.2 --no-switch -y
    fi
    # Check the repository pin before opam verifies the downloaded archive.
    checksum=$(opam show --switch="$switch" --field=url.checksum: "$package")
    if [[ $checksum != "\"sha256=$digest\"" ]]; then
        echo "Unexpected $package source checksum: $checksum" >&2
        exit 1
    fi
    opam install --switch="$switch" --require-checksums -y "$package"
fi

herd=$(opam var --switch="$switch" bin)/herd7
version=$("$herd" -version)
echo "herd7 $version"
if [[ ${version%%,*} != "${package#herdtools7.}" ]]; then
    echo "Expected $package. Run just setup-herd." >&2
    exit 1
fi
if [[ ${1:-} == --setup ]]; then exit 0; fi

# herd7 can skip a malformed input and still exit successfully. Require
# one observation per file and compare every classification with its oracle.
cd "$(dirname "$0")/litmus"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for file in *.litmus; do
    name=${file%.litmus}
    "$herd" -model aarch64.cat "$file" > "$tmp/output"
    if ! awk -v name="$name" '
        $1 == "Observation" { count++; print $2, $3; if ($2 != name) bad=1 }
        END { exit (count != 1 || bad) }
    ' "$tmp/output" >> "$tmp/actual"; then
        cat "$tmp/output" >&2
        echo "Missing, duplicate or misnamed observation for $file" >&2
        exit 1
    fi
done
LC_ALL=C sort "$tmp/actual" > "$tmp/sorted"
cat "$tmp/sorted"
diff -u expected.txt "$tmp/sorted"
