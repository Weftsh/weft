//! Base64 with the URL-safe alphabet and no padding (RFC 4648, section 5), as JWTs and JWKs write bytes
//! (decision 0059).

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// `bytes` in base64url, unpadded.
#[must_use]
pub fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let [a, b, c] = [0, 1, 2].map(|i| chunk.get(i).copied().unwrap_or(0));
        let group = (u32::from(a) << 16) | (u32::from(b) << 8) | u32::from(c);
        // A chunk of n bytes makes n + 1 characters: the rest would be padding, which is left out.
        for i in 0..=chunk.len() {
            let index = usize::try_from((group >> (18 - 6 * i)) & 0x3f).unwrap_or(0);
            text.push(char::from(ALPHABET.get(index).copied().unwrap_or(b'A')));
        }
    }
    text
}

fn value(character: u8) -> Option<u32> {
    ALPHABET.iter().position(|&c| c == character).and_then(|at| u32::try_from(at).ok())
}

/// The bytes `text` writes in base64url, unpadded; `None` for any other character, for padding, or for a length
/// no encoding makes.
#[must_use]
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3 + 2);
    for chunk in text.as_bytes().chunks(4) {
        if chunk.len() == 1 {
            return None;
        }
        let mut group = 0u32;
        for (i, &character) in chunk.iter().enumerate() {
            group |= value(character)? << (18 - 6 * i);
        }
        let made = chunk.len() - 1;
        let [_, a, b, c] = group.to_be_bytes();
        bytes.extend([a, b, c].into_iter().take(made));
        // Bits the last character carries past the bytes must be zero, so each text has one decoding.
        let unused = match made {
            1 => group & 0xffff,
            2 => group & 0xff,
            _ => 0,
        };
        if unused != 0 {
            return None;
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_rfc_4648s_examples_without_padding() {
        let examples = [
            ("", ""),
            ("f", "Zg"),
            ("fo", "Zm8"),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg"),
            ("fooba", "Zm9vYmE"),
            ("foobar", "Zm9vYmFy"),
        ];
        for (plain, encoded) in examples {
            assert_eq!(encode(plain.as_bytes()), encoded);
            assert_eq!(decode(encoded), Some(plain.as_bytes().to_vec()));
        }
    }

    #[test]
    fn uses_the_url_safe_alphabet() {
        assert_eq!(encode(&[0xfb, 0xff]), "-_8");
        assert_eq!(decode("-_8"), Some(vec![0xfb, 0xff]));
    }

    #[test]
    fn refuses_padding_other_alphabets_and_lengths_no_encoding_makes() {
        for text in ["Zg==", "+/8", "Z", "Zm9vY", "Zh", "Zm9", "a b"] {
            assert_eq!(decode(text), None, "{text}");
        }
    }

    #[test]
    fn reads_back_whatever_it_writes() {
        let bytes: Vec<u8> = (0..=255).collect();
        for length in 0..bytes.len() {
            let slice = bytes.get(..length).unwrap();
            assert_eq!(decode(&encode(slice)).as_deref(), Some(slice));
        }
    }
}
