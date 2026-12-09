//! HMAC-SHA256 request signing.
//!
//! ```text
//! signature = HMAC_SHA256(apiSecret, `${timestamp}.${nonce}.${METHOD}.${path}.${body}`)
//! ```
//!
//! `METHOD` is uppercase, `path` includes the query string exactly as sent
//! (`/v1/statement?limit=50`), and `body` is the exact bytes sent — empty for
//! a GET. [`crate::Client`] does all of this for you; these functions exist
//! for debugging a signature or signing requests sent some other way.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

/// Header carrying the API key.
pub const HEADER_API_KEY: &str = "x-api-key";
/// Header carrying the Unix-seconds timestamp.
pub const HEADER_TIMESTAMP: &str = "x-timestamp";
/// Header carrying the per-request nonce.
pub const HEADER_NONCE: &str = "x-nonce";
/// Header carrying the hex signature.
pub const HEADER_SIGNATURE: &str = "x-signature";

/// The exact string that is signed: `{timestamp}.{nonce}.{METHOD}.{path}.{body}`.
///
/// Returned as bytes because `body` is raw bytes, not necessarily UTF-8.
pub fn canonical_string(
    timestamp: &str,
    nonce: &str,
    method: &str,
    path: &str,
    body: &[u8],
) -> Vec<u8> {
    let method = method.to_ascii_uppercase();
    let mut out = Vec::with_capacity(
        timestamp.len() + nonce.len() + method.len() + path.len() + body.len() + 4,
    );
    out.extend_from_slice(timestamp.as_bytes());
    out.push(b'.');
    out.extend_from_slice(nonce.as_bytes());
    out.push(b'.');
    out.extend_from_slice(method.as_bytes());
    out.push(b'.');
    out.extend_from_slice(path.as_bytes());
    out.push(b'.');
    out.extend_from_slice(body);
    out
}

/// Hex HMAC-SHA256 signature for a request.
///
/// ```
/// let sig = p2pay::signing::sign_request(
///     "secret", "1785211324", "nonce-1", "GET", "/v1/balances", b"",
/// );
/// assert_eq!(sig.len(), 64);
/// ```
pub fn sign_request(
    secret: &str,
    timestamp: &str,
    nonce: &str,
    method: &str,
    path: &str,
    body: &[u8],
) -> String {
    hmac_hex(
        secret.as_bytes(),
        &canonical_string(timestamp, nonce, method, path, body),
    )
}

/// Hex HMAC-SHA256 of `message` under `key`.
pub fn hmac_hex(key: &[u8], message: &[u8]) -> String {
    let mut mac =
        <HmacSha256 as KeyInit>::new_from_slice(key).expect("HMAC accepts keys of any length");
    mac.update(message);
    hex::encode(mac.finalize().into_bytes())
}

/// Constant-time check of a hex HMAC-SHA256 signature.
pub(crate) fn verify_hmac_hex(key: &[u8], message: &[u8], signature_hex: &str) -> bool {
    let Ok(expected) = hex::decode(signature_hex.trim()) else {
        return false;
    };
    let mut mac =
        <HmacSha256 as KeyInit>::new_from_slice(key).expect("HMAC accepts keys of any length");
    mac.update(message);
    mac.verify_slice(&expected).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_layout() {
        let s = canonical_string("1700000000", "n1", "post", "/v1/deposits", br#"{"a":1}"#);
        assert_eq!(s, br#"1700000000.n1.POST./v1/deposits.{"a":1}"#);
        let s = canonical_string("1700000000", "n1", "GET", "/v1/statement?limit=50", b"");
        assert_eq!(s, b"1700000000.n1.GET./v1/statement?limit=50.");
    }

    #[test]
    fn known_vectors() {
        // printf '%s' '1700000000.n1.GET./v1/balances.' | openssl dgst -sha256 -hmac secret
        assert_eq!(
            sign_request("secret", "1700000000", "n1", "GET", "/v1/balances", b""),
            "cc59dbaf04d676c43bee49e875d22ef5b0869023314df67cb146a83d16c4012c"
        );
        assert_eq!(
            sign_request(
                "sk_test",
                "1785211324",
                "3f0c",
                "POST",
                "/v1/deposits",
                br#"{"merchantRef":"dep-2002","amount":100}"#
            ),
            "1392f541c9c7777aacfc38551029a623910afac9538a8b39ece3adbac7905549"
        );
    }

    #[test]
    fn verify_roundtrip() {
        let sig = hmac_hex(b"k", b"msg");
        assert!(verify_hmac_hex(b"k", b"msg", &sig));
        assert!(verify_hmac_hex(b"k", b"msg", &sig.to_uppercase()));
        assert!(!verify_hmac_hex(b"k", b"msg2", &sig));
        assert!(!verify_hmac_hex(b"k", b"msg", "zz"));
    }
}
