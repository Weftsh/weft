//! Standard Webhooks signing (decision 0209): `whsec_` plus standard base64 of 32 random bytes, and
//! HMAC-SHA256 over `{msg_id}.{timestamp}.{payload}` as standard base64, without the `v1,` prefix.

use base64::Engine;
use chacha20poly1305::aead::OsRng;
use chacha20poly1305::aead::rand_core::RngCore;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use weft_domain::signed_content;
use weft_ports::WebhookSigner;

const PREFIX: &str = "whsec_";
/// Raw key length Standard Webhooks allows, and the length `generate_secret` draws.
const KEY_BYTES: std::ops::RangeInclusive<usize> = 24..=64;

/// Signs outbound webhook deliveries. It holds no secret: each call is given the one it should use.
#[derive(Clone, Copy, Default)]
pub struct StandardWebhooks;

impl std::fmt::Debug for StandardWebhooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StandardWebhooks")
    }
}

impl WebhookSigner for StandardWebhooks {
    fn generate_secret(&self) -> String {
        let mut bytes = [0u8; 32];
        OsRng.fill_bytes(&mut bytes);
        format!("{PREFIX}{}", base64::engine::general_purpose::STANDARD.encode(bytes))
    }

    fn sign(&self, secret: &str, msg_id: &str, timestamp_secs: i64, payload: &str) -> Result<String, String> {
        let encoded = secret
            .trim()
            .strip_prefix(PREFIX)
            .ok_or_else(|| "webhook secret must start with whsec_".to_owned())?;
        let key = base64::engine::general_purpose::STANDARD
            .decode(encoded.as_bytes())
            .map_err(|_| "webhook secret is not standard base64".to_owned())?;
        if !KEY_BYTES.contains(&key.len()) {
            return Err("webhook secret must be 24 to 64 bytes".to_owned());
        }
        let mut mac = Hmac::<Sha256>::new_from_slice(&key)
            .map_err(|_| "webhook secret is not a usable HMAC key".to_owned())?;
        mac.update(signed_content(msg_id, timestamp_secs, payload).as_bytes());
        Ok(base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The secret the Standard Webhooks spec publishes with its vector, in two, as the check for committed keys asks.
    const PUBLISHED: &str = concat!("whsec_", "MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw");

    /// The vector the Standard Webhooks spec publishes.
    #[test]
    fn signs_the_standard_webhooks_vector() {
        let signature = StandardWebhooks
            .sign(PUBLISHED, "msg_p5jXN8AQM9LWM0D4loKWxJek", 1_614_265_330, r#"{"test": 2432232314}"#)
            .unwrap();
        assert_eq!(signature, "g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=");
        assert!(!signature.starts_with("v1,"));
    }

    #[test]
    fn a_different_payload_signs_differently() {
        let left =
            StandardWebhooks.sign(PUBLISHED, "msg_p5jXN8AQM9LWM0D4loKWxJek", 1_614_265_330, "{}").unwrap();
        let right = StandardWebhooks
            .sign(PUBLISHED, "msg_p5jXN8AQM9LWM0D4loKWxJek", 1_614_265_330, r#"{"test": 2432232314}"#)
            .unwrap();
        assert_ne!(left, right);
    }

    #[test]
    fn generate_secret_is_whsec_and_32_bytes() {
        let secret = StandardWebhooks.generate_secret();
        let encoded = secret.strip_prefix("whsec_").unwrap();
        let key = base64::engine::general_purpose::STANDARD.decode(encoded).unwrap();
        assert_eq!(key.len(), 32);
        assert_ne!(secret, StandardWebhooks.generate_secret());
        assert!(StandardWebhooks.sign(&secret, "msg_1", 1, "{}").is_ok());
    }

    #[test]
    fn refuses_a_secret_without_echoing_it() {
        let secret = "not-a-secret-SHOULD_NOT_APPEAR";
        let error = StandardWebhooks.sign(secret, "msg_a", 1, "{}").unwrap_err();
        assert!(!error.contains("SHOULD_NOT_APPEAR"));
        assert!(!error.contains(secret));
        let short = format!("whsec_{}", base64::engine::general_purpose::STANDARD.encode([1u8, 2, 3]));
        let error = StandardWebhooks.sign(&short, "msg_a", 1, "{}").unwrap_err();
        assert!(!error.contains(&short));
    }

    #[test]
    fn debug_hides_any_secret() {
        let secret = StandardWebhooks.generate_secret();
        let shown = format!("{:?}", StandardWebhooks);
        assert_eq!(shown, "StandardWebhooks");
        assert!(!shown.contains(&secret));
        assert!(!shown.contains("whsec_"));
    }
}
