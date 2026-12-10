//! The part of the install script that puts CRIU on the server (decisions 0132 and 0168): the runtime service
//! snapshots a frozen app with it, so it wakes as the process it was. From the system's own archive where that has it
//! (Ubuntu from 26.04, Debian 13); on Ubuntu 24.04, whose archive has none, from CRIU's own PPA, with its key written
//! here, fingerprint and all, and apt held to taking CRIU and the library it ships with from it and nothing else.

/// Functions the install calls before its one `apt-get install`, after the archive's indexes are in: `criu_package`
/// says which CRIU it installs.
pub(crate) const CRIU: &str = r#"# criu: begin
# Whether apt has CRIU to install.
criu_in_archive() {
  case "$(apt-cache policy criu 2>/dev/null)" in *"Candidate: "[0-9]*) return 0 ;; esac
  return 1
}
# CRIU's own PPA, for Ubuntu 24.04 (decision 0168), in the apt folder $1: its key, by fingerprint
# 4E2A 4871 5C45 AEEC 077B 4816 9B29 EEC9 246B 6CE2, and a pin that lets apt take only criu and libcompel1 from it.
# apt checks the PPA's indexes against that key alone; unattended upgrades never take from it.
criu_from_its_ppa() {
  install -d -m 0755 "$1/keyrings" "$1/sources.list.d" "$1/preferences.d"
  cat > "$1/keyrings/weft-criu.asc" <<'WEFT_KEY'
-----BEGIN PGP PUBLIC KEY BLOCK-----

mQINBFW6oyABEACbmbaEtkOGD7ksicxp1ZKaFjshGduWT9lUtzKmdgmKftrqI1MF
U2Q4V2vV7DPM/R8it9ZXxeH92mA+c17dOkw5TxJTcWBxBZZNoUOpGC1RCst9sLip
NDb4yx7rUbn3aVYRjHIC98DStSSESH/WYtfN/HKiMMcs5BZZNw9AFMKsrPyoJjJl
xNcdX3ljSaXdMjj1vJGkrY4kJMExxil6v3DP1G5x12Sp+GVWM42OX0XJgYiheDeq
A4WJRgkcd9P7Xx9knUWgtPvithz6jfnz+ySXNorwwZnVi1xHj2TYMbxG3H5Y5uHR
/4KfScVq1adk1JZqhXswXkPcPTYB4C+qBeeGjcOsqS5lFfNqioGIWN7DFS8w5mQo
kPxqJIppwp4coCmYur4oydwfYQGHW8tApG282HQ3gkwxSRlHrU0jAeLaZbbYm9yC
pJKv3LPcVA2WYxNqLX1SZlKouXREMa9iKg41zzKkHBm866RoJX1eX0EHkDVKHVGI
CK2whreNW0nVDHSzHTf25RTQqBJACr82eIfxr63mPXb9lARBarrGshNiXINOrd1U
FYJYrhx1ilXrSb5ttHYCGR2Qp2qYTjU/xQfEngqPyAsrti1NcnG/fPb/qnysGHRA
DOUclHv+g1X2ysGfZmDyHrHdEZZ94nKC/mMMbl3Kv45asppsTi5jvpeZrwARAQAB
tBZMYXVuY2hwYWQgUFBBIGZvciBjcml1iQJPBBMBCgA5AhsDBgsJCAcDAgYVCAIJ
CgsEFgIDAQIeAQIXgBYhBE4qSHFcRa7sB3tIFpsp7skka2ziBQJqx5tSAAoJEJsp
7skka2ziu5cP/R44+HOETv3oq1APEuegUYiHtVl0LditXf6JSSuwlB3qXXkjhtOF
+jpSQMhEPoTWrbT276SL+g4Q0NsScqP4nC42eV7TUyou27bR/s1Bu2j5hxF68yeI
hSFMmldgRFQXwLyIoqaFgRosLFkujKUHk+/7ZxJZxPE9WuWYPVLzo20KZzEGfdEg
7NrWHLHOQZ1F9daQIFhNZ/O1llbY5mzcnQPIZbhNr3bEJlCdQwweLjIpuogl2hEJ
BUWgcJyQqArgPDOku73omaIQVwSuV8fbE+pAsd35cbH26PYlq1jOyyMOJoFWCQYG
8uFWHxqhPX9N2WPEUiJiEgULVsZPHFpl4Ns5OSmd0RWwYK4Lj7W6TrU/O4FoLlDr
+iE1cPSslyohsiMBHg7+exhoVlHSM1wslVrAgujCL88sL0bSU/+gX/NR5mqo8x+z
RqdiPAeRwMuS+90Nqa6unrCOLvM/QH9MUIbtjHwgwgE0XIUjJOrfQNtVT6A+TIAf
3y0o3rsDlbc/g2k1kVH+GY40QDJfDb6ltRifssZIMkjnNzxSUFBHcI9RIUMoViP1
iKo3pyN6endcXilasI+xBkkIBh/3ptMTINCH+Qj9YdRTLk8z1A/jhJgWfIdicwkd
Te+kJdd1hgkaLO5Jdud4ay1e2Usefnw+ihisLrk+wc7wbSMklzd20cUG
=RTee
-----END PGP PUBLIC KEY BLOCK-----
WEFT_KEY
  cat > "$1/sources.list.d/weft-criu.sources" <<WEFT_SOURCES
# Weft's (decision 0168): CRIU, which Ubuntu 24.04's archive does not carry, from CRIU's own PPA.
Types: deb
URIs: http://ppa.launchpadcontent.net/criu/ppa/ubuntu
Suites: noble
Components: main
Signed-By: $1/keyrings/weft-criu.asc
WEFT_SOURCES
  cat > "$1/preferences.d/weft-criu" <<'WEFT_PIN'
# Weft's (decision 0168): nothing from CRIU's PPA but CRIU itself.
Package: *
Pin: release o=LP-PPA-criu
Pin-Priority: -1

Package: criu libcompel1
Pin: release o=LP-PPA-criu
Pin-Priority: 500
WEFT_PIN
}
# The PPA's indexes alone, once, keeping the archive's: a server that cannot reach it gives up on CRIU, not the install.
criu_ppa_indexes() {
  apt-get update -qq -o Dir::Etc::SourceList="$1/sources.list.d/weft-criu.sources" \
    -o Dir::Etc::SourceParts=/dev/null -o APT::Get::List-Cleanup=0
}
# Takes CRIU's PPA away again from the apt folder $1, as a PPA that did not answer does.
criu_ppa_away() {
  rm -f "$1/keyrings/weft-criu.asc" "$1/sources.list.d/weft-criu.sources" "$1/preferences.d/weft-criu"
}
# The CRIU to install with apt folder $1 on system $2 (its os-release ID:VERSION_CODENAME): "criu", or nothing,
# saying why.
criu_package() {
  if criu_in_archive; then echo criu; return; fi
  if [ "$2" = ubuntu:noble ]; then
    criu_from_its_ppa "$1"
    if criu_ppa_indexes "$1" >&2 && criu_in_archive; then echo criu; return; fi
    criu_ppa_away "$1"
    echo "CRIU's PPA did not answer: frozen apps will be started afresh when woken" >&2
    return
  fi
  echo "CRIU is not in this system's archive: frozen apps will be started afresh when woken" >&2
}
# criu: end
"#;

#[cfg(test)]
#[path = "install_criu_tests.rs"]
mod tests;
