//! AWS Signature Version 4, for Route 53's API: each request signed with the operator's key, as AWS documents
//! it (https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_sigv-create-signed-request.html).

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

/// An IAM key that may change Weft's hosted zones, and the session token that goes with a temporary one.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: Option<String>,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials").field("access_key_id", &self.access_key_id).finish_non_exhaustive()
    }
}

/// What is signed: the request as it goes out. `query` is already encoded, as `encode` does it, in the order
/// the request sends it.
pub(crate) struct Request<'a> {
    pub(crate) method: &'a str,
    pub(crate) host: &'a str,
    pub(crate) path: &'a str,
    pub(crate) query: &'a [(String, String)],
    pub(crate) body: &'a [u8],
}

/// Where the signature is for: Route 53 signs as `route53` in `us-east-1`, wherever it is called from.
pub(crate) const REGION: &str = "us-east-1";
pub(crate) const SERVICE: &str = "route53";

/// The headers that sign `request` at `seconds` since 1970 (UTC), for `service` in `region`.
pub(crate) fn sign(
    credentials: &Credentials,
    request: &Request<'_>,
    seconds: u64,
    region: &str,
    service: &str,
) -> Vec<(&'static str, String)> {
    let (date, stamp) = timestamp(seconds);
    let mut headers = vec![("host", request.host.to_owned()), ("x-amz-date", stamp.clone())];
    if let Some(token) = &credentials.session_token {
        headers.push(("x-amz-security-token", token.clone()));
    }
    let signed: Vec<&str> = headers.iter().map(|(name, _)| *name).collect();
    let signed = signed.join(";");
    let mut query: Vec<&(String, String)> = request.query.iter().collect();
    query.sort();
    let query: Vec<String> = query.iter().map(|(key, value)| format!("{key}={value}")).collect();
    let canonical_headers: String =
        headers.iter().map(|(name, value)| format!("{name}:{}\n", value.trim())).collect();
    let canonical = [
        request.method,
        request.path,
        &query.join("&"),
        &canonical_headers,
        &signed,
        &hex(&Sha256::digest(request.body)),
    ]
    .join("\n");
    let scope = format!("{date}/{region}/{service}/aws4_request");
    let to_sign =
        ["AWS4-HMAC-SHA256", &stamp, &scope, &hex(&Sha256::digest(canonical.as_bytes()))].join("\n");
    let key = [date.as_str(), region, service, "aws4_request"]
        .iter()
        .fold(format!("AWS4{}", credentials.secret_access_key).into_bytes(), |key, part| {
            mac(&key, part.as_bytes())
        });
    let signature = hex(&mac(&key, to_sign.as_bytes()));
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={signature}",
        credentials.access_key_id
    );
    headers.retain(|(name, _)| *name != "host");
    headers.push(("authorization", authorization));
    headers
}

/// A query key or value as SigV4 wants it: everything but letters, digits and `-._~` percent-encoded.
pub(crate) fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn mac(key: &[u8], data: &[u8]) -> Vec<u8> {
    // HMAC takes a key of any length, so making one cannot fail.
    let Ok(mut mac) = <Hmac<Sha256> as KeyInit>::new_from_slice(key) else { return Vec::new() };
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `seconds` since 1970 as SigV4's date (`20261203`) and timestamp (`20261203T101500Z`), in UTC.
fn timestamp(seconds: u64) -> (String, String) {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Howard Hinnant's days-to-civil, for days since 1970-01-01.
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    let date = format!("{year:04}{month:02}{day:02}");
    let stamp = format!("{date}T{:02}{:02}{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60);
    (date, stamp)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Signatures made by botocore with the same keys, requests and times: AWS's own SDK, which signs AWS's
    // `get-vanilla` example exactly as AWS documents it.
    const WHEN: u64 = 1_796_292_900; // 2026-12-03T10:15:00Z

    fn weft_key(token: Option<&str>) -> Credentials {
        Credentials {
            access_key_id: "AKIDWEFTEXAMPLE".into(),
            secret_access_key: "weft/route53/secret+EXAMPLEKEY".into(),
            session_token: token.map(str::to_owned),
        }
    }

    fn authorization(headers: &[(&str, String)]) -> String {
        headers.iter().find(|(name, _)| *name == "authorization").map(|(_, v)| v.clone()).unwrap()
    }

    fn query(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (encode(k), encode(v))).collect()
    }

    #[test]
    fn signs_aws_own_example_as_aws_does() {
        let key = Credentials {
            access_key_id: "AKIDEXAMPLE".into(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY".into(),
            session_token: None,
        };
        let request =
            Request { method: "GET", host: "example.amazonaws.com", path: "/", query: &[], body: b"" };
        let headers = sign(&key, &request, 1_440_938_160, "us-east-1", "service");
        assert_eq!(
            authorization(&headers),
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/service/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31"
        );
        assert!(headers.contains(&("x-amz-date", "20150830T123600Z".into())));
    }

    #[test]
    fn signs_route_53_requests_as_botocore_does() {
        let path = "/2013-04-01/hostedzone/Z0123456789/rrset";
        let listing =
            query(&[("name", "main--shop.preview.weft.example."), ("type", "A"), ("maxitems", "300")]);
        let list = Request { method: "GET", host: "route53.amazonaws.com", path, query: &listing, body: b"" };
        assert!(authorization(&sign(&weft_key(None), &list, WHEN, REGION, SERVICE)).ends_with(
            "SignedHeaders=host;x-amz-date, Signature=a2c439001efa3a740d246d0cf57b218fa5275ecd1bc3b40bbe2eaeca55649496"
        ));

        let zones = query(&[("dnsname", "weft.example"), ("maxitems", "10")]);
        let find = Request {
            method: "GET",
            host: "route53.amazonaws.com",
            path: "/2013-04-01/hostedzonesbyname",
            query: &zones,
            body: b"",
        };
        let headers = sign(&weft_key(Some("session-token-EXAMPLE")), &find, WHEN, REGION, SERVICE);
        assert!(authorization(&headers).ends_with(
            "SignedHeaders=host;x-amz-date;x-amz-security-token, \
             Signature=76bfb5cb4a8622eeb4cce8e5d1ed3fbbb816400886791cedf2a9b4ba17b2774a"
        ));
        assert!(headers.contains(&("x-amz-security-token", "session-token-EXAMPLE".into())));

        let body = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ChangeResourceRecordSetsRequest \
                    xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\"><ChangeBatch><Changes></Changes>\
                    </ChangeBatch></ChangeResourceRecordSetsRequest>";
        let change = Request {
            method: "POST",
            host: "route53.amazonaws.com",
            path: "/2013-04-01/hostedzone/Z0123456789/rrset/",
            query: &[],
            body: body.as_bytes(),
        };
        assert!(
            authorization(&sign(&weft_key(Some("session-token-EXAMPLE")), &change, WHEN, REGION, SERVICE))
                .ends_with("Signature=96c7a1070aff67f9930a9a950da2710f6c2d95faa2c9df555d172c65a62fe194")
        );
    }

    #[test]
    fn writes_dates_in_utc_across_leap_days_and_years() {
        assert_eq!(timestamp(0), ("19700101".into(), "19700101T000000Z".into()));
        assert_eq!(timestamp(951_782_400).0, "20000229");
        assert_eq!(timestamp(1_798_761_599).1, "20261231T235959Z");
        assert_eq!(timestamp(WHEN).1, "20261203T101500Z");
    }

    #[test]
    fn never_shows_the_secret() {
        let shown = format!("{:?}", weft_key(Some("session-token-EXAMPLE")));
        assert!(!shown.contains("secret+EXAMPLEKEY") && !shown.contains("session-token"), "{shown}");
    }
}
