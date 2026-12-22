//! Standard Webhooks signing helpers with no cryptography of their own (decision 0209): the content to sign
//! and the header shapes. HMAC lives in the crypto adapter.

/// Header names Standard Webhooks requires on every delivery.
pub const WEBHOOK_ID_HEADER: &str = "webhook-id";
pub const WEBHOOK_TIMESTAMP_HEADER: &str = "webhook-timestamp";
pub const WEBHOOK_SIGNATURE_HEADER: &str = "webhook-signature";

/// `{msg_id}.{timestamp}.{payload}` — the exact bytes HMAC-SHA256 signs.
pub fn signed_content(msg_id: &str, timestamp_secs: i64, payload: &str) -> String {
    format!("{msg_id}.{timestamp_secs}.{payload}")
}

/// `v1,<base64>` as Standard Webhooks serialises a symmetric signature.
pub fn v1_signature_header(signature_base64: &str) -> String {
    format!("v1,{signature_base64}")
}

/// Whether `msg_id` is safe to put in the signed content (no `.`, not empty).
pub fn msg_id_fits(msg_id: &str) -> bool {
    (1..=128).contains(&msg_id.len()) && msg_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_matches_the_spec_example_shape() {
        let content = signed_content("msg_2KWPBgLlAfxdpx2AI54pPJ85f4W", 1674087231, r#"{"type":"x"}"#);
        assert_eq!(content, r#"msg_2KWPBgLlAfxdpx2AI54pPJ85f4W.1674087231.{"type":"x"}"#);
        assert_eq!(v1_signature_header("abc="), "v1,abc=");
    }

    #[test]
    fn msg_ids_refuse_dots() {
        assert!(msg_id_fits("msg_p5jXN8AQM9LWM0D4loKWxJek"));
        assert!(!msg_id_fits("msg.with.dots"));
        assert!(!msg_id_fits(""));
    }
}
