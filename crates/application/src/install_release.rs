//! How a server's install takes its release (decision 0189): the archive for its processor, `SHA256SUMS` checked
//! against Weft's signature (`SHA256SUMS.sig`, Ed25519) with the key the control plane was built with, as an agent
//! checks every release it takes later (decision 0069), then the archive against those sums. Only then is anything
//! unpacked. The key is in the script the control plane wrote, never fetched with the release. `install/self-host.sh`
//! takes the control plane itself by the same function, word for word, which a test of the CLI's holds.

/// `fetch_release <release> <archive> <folder> <key>`: the archive and its sums into the folder, checked; `key` is
/// Weft's public key, raw Ed25519 in hexadecimal, or empty for a control plane built without it.
pub(crate) const FETCH_RELEASE: &str = r#"# release: begin
# The release for this server's processor, fetched into $3 and checked before any of it is unpacked (decisions 0069
# and 0189): SHA256SUMS against Weft's signature with the key this script was written with ($4, raw Ed25519 in
# hexadecimal), then the archive against SHA256SUMS. Called on its own, never in a condition, so set -e holds in it.
fetch_release() {
  local release="$1" archive="$2" dir="$3" key="$4" expected actual
  curl -fsSL "$release/$archive" -o "$dir/$archive" || { echo "no $archive in $release" >&2; return 1; }
  curl -fsSL "$release/SHA256SUMS" -o "$dir/SHA256SUMS" || { echo "no SHA256SUMS in $release" >&2; return 1; }
  if [ -n "$key" ]; then
    if ! curl -fsSL "$release/SHA256SUMS.sig" -o "$dir/SHA256SUMS.sig"; then
      echo "$release has no SHA256SUMS.sig to check against Weft's signature: nothing was installed" >&2
      return 1
    fi
    # The key as openssl reads it: DER, Ed25519's fixed prefix and then its 32 bytes.
    printf "$(printf '302a300506032b6570032100%s' "$key" | sed 's/../\\x&/g')" > "$dir/weft-release.der"
    if ! openssl pkeyutl -verify -pubin -keyform DER -inkey "$dir/weft-release.der" -rawin -in "$dir/SHA256SUMS" \
      -sigfile "$dir/SHA256SUMS.sig" >/dev/null 2>&1; then
      echo "$release/SHA256SUMS is not signed with Weft's release key: nothing was installed" >&2
      return 1
    fi
  else
    echo "this script was made without Weft's release key: SHA256SUMS alone checks the release" >&2
  fi
  expected="$(awk -v name="$archive" '$2 == name || $2 == "*" name { print $1 }' "$dir/SHA256SUMS")"
  actual="$(sha256sum "$dir/$archive" | cut -d ' ' -f 1)"
  if [ -z "$expected" ] || [ "$actual" != "$expected" ]; then
    echo "$archive does not match $release/SHA256SUMS: nothing was installed" >&2
    return 1
  fi
}
# release: end
"#;

#[cfg(test)]
#[path = "install_release_tests.rs"]
mod tests;
