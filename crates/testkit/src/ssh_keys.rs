//! The `SshKeys` contract: `weft_testkit::ssh_keys_contract!(make())`.

use weft_ports::SshKeys;

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bits = 0u32;
    let mut count = 0;
    let mut out = Vec::new();
    for byte in text.bytes().filter(|b| *b != b'=') {
        let value = u32::try_from(ALPHABET.iter().position(|a| *a == byte)?).ok()?;
        bits = (bits << 6) | value;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push(u8::try_from((bits >> count) & 0xff).ok()?);
        }
    }
    Some(out)
}

/// The key's type and its raw bytes, from the base64 blob of an OpenSSH public key line.
fn blob(line: &str) -> Option<(String, Vec<u8>)> {
    let bytes = decode_base64(line.split_whitespace().nth(1)?)?;
    let length = |at: usize| -> Option<usize> {
        usize::try_from(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?)).ok()
    };
    let kind_len = length(0)?;
    let kind = String::from_utf8(bytes.get(4..4 + kind_len)?.to_vec()).ok()?;
    let key_len = length(4 + kind_len)?;
    let key = bytes.get(8 + kind_len..8 + kind_len + key_len)?.to_vec();
    Some((kind, key))
}

pub fn makes_one_line_openssh_reads(keys: &impl SshKeys) {
    let pair = keys.generate("weft@srv_1");
    assert!(pair.public.starts_with("ssh-ed25519 "), "{}", pair.public);
    assert!(pair.public.ends_with(" weft@srv_1"), "{}", pair.public);
    assert!(!pair.public.contains('\n'));
    let (kind, key) = blob(&pair.public).expect("the key's blob reads back");
    assert_eq!((kind.as_str(), key.len()), ("ssh-ed25519", 32));
}

pub fn never_makes_the_same_key_twice(keys: &impl SshKeys) {
    let (first, second) = (keys.generate("a"), keys.generate("a"));
    assert_ne!(first.public, second.public);
    assert_ne!(first.private, second.private);
}

pub fn keeps_the_private_half_out_of_the_public_line(keys: &impl SshKeys) {
    let pair = keys.generate("weft@srv_1");
    assert!(!pair.private.is_empty());
    assert!(!pair.public.contains(&pair.private));
    assert!(!format!("{pair:?}").contains(&pair.private));
}

#[macro_export]
macro_rules! ssh_keys_contract {
    ($make:expr) => {
        mod ssh_keys_contract {
            #[allow(unused_imports)]
            use super::*;

            #[test]
            fn makes_one_line_openssh_reads() {
                $crate::ssh_keys::makes_one_line_openssh_reads(&$make);
            }

            #[test]
            fn never_makes_the_same_key_twice() {
                $crate::ssh_keys::never_makes_the_same_key_twice(&$make);
            }

            #[test]
            fn keeps_the_private_half_out_of_the_public_line() {
                $crate::ssh_keys::keeps_the_private_half_out_of_the_public_line(&$make);
            }
        }
    };
}
