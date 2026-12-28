//! Transport for a product's existing short-lived browser session in its
//! isolated WebKitGTK profile. No account, token issuance or session store.
//! Only call on a direct, numerical 127.0.0.1 HTTP listener, with its actual
//! bound port. The desktop marker selects a transport, never a permission.
use sha2::{Digest, Sha256};
use std::time::Duration;
use subtle::ConstantTimeEq;

/// Contains borrowed private cookie data. Do not log it or return it to JS.
pub struct DesktopRequest<'a> {
    product: &'static str,
    name: String,
    path: &'static str,
    session: Option<&'a str>,
}

/// Require an explicit, non-simple same-origin UI request. SameSite cookies
/// alone do not distinguish different services on the same loopback host.
/// No preflight exemptions or CORS permissions should be added by consumers.
pub fn for_request<'a>(
    product: &'static str,
    port: u16,
    method: &str,
    headers: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Option<DesktopRequest<'a>> {
    let path = match product {
        "manager" | "forge" => "/api",
        "gateway" => "/v1",
        _ => return None,
    };
    if port < 1024 || !matches!(method, "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE") {
        return None;
    }
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let name = format!("soulsteads-{product}-desktop-{port}");
    let mut seen_host = false;
    let mut seen_origin = false;
    let mut seen_agent = false;
    let mut seen_marker = false;
    let mut seen_site = false;
    let mut seen_auth = false;
    let mut session = None;
    for (key, value) in headers {
        match key.to_ascii_lowercase().as_str() {
            "host" if !seen_host && value == host.as_bytes() => seen_host = true,
            "origin" if !seen_origin && value == origin.as_bytes() => seen_origin = true,
            "sec-fetch-site" if !seen_site && value == b"same-origin" => seen_site = true,
            "x-soulsteads-desktop" if !seen_marker && value == b"1" => seen_marker = true,
            "authorization" if !seen_auth => seen_auth = true,
            "user-agent" if !seen_agent && value.len() <= 1024 => {
                let ua = std::str::from_utf8(value).ok()?;
                if !ua.contains("AppleWebKit/")
                    || !ua.ends_with(&format!(" SoulsteadsDesktop/{product}"))
                {
                    return None;
                }
                seen_agent = true;
            }
            "host"
            | "origin"
            | "sec-fetch-site"
            | "x-soulsteads-desktop"
            | "user-agent"
            | "authorization"
            | "forwarded"
            | "via"
            | "x-real-ip"
            | "x-original-url"
            | "x-rewrite-url"
            | "x-original-host" => return None,
            field if field.starts_with("x-forwarded-") => return None,
            "cookie" => {
                for item in std::str::from_utf8(value).ok()?.split(';') {
                    let Some((key, value)) = item.trim().split_once('=') else {
                        continue;
                    };
                    if key == name && session.replace(value).is_some() {
                        return None;
                    }
                }
            }
            _ => {}
        }
    }
    if !seen_host
        || !seen_agent
        || !seen_marker
        || (!seen_origin && !matches!(method, "GET" | "HEAD"))
    {
        return None;
    }
    Some(DesktopRequest {
        product,
        name,
        path,
        session: session.filter(|value| valid_token(product, value)),
    })
}

fn valid_token(product: &str, value: &str) -> bool {
    let token = if product == "manager" {
        let Some(rest) = value.strip_prefix("owner.") else {
            return false;
        };
        rest
    } else {
        value
    };
    token.len() == 64
        && token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl<'a> DesktopRequest<'a> {
    fn binding(&self, session: &str) -> String {
        let mut digest = Sha256::new();
        digest.update(b"soulsteads.desktop.binding.v1\0");
        digest.update(self.name.as_bytes());
        digest.update(b"\0");
        digest.update(session.as_bytes());
        format!("desktop.{:x}", digest.finalize())
    }

    fn cookie(&self, value: &str, seconds: u64) -> String {
        // Direct numerical HTTP loopback only. WebKitGTK rejects Secure on
        // this transport. Never use this envelope for proxies or TLS.
        format!(
            "{}={value}; Path={}; Max-Age={seconds}; HttpOnly; SameSite=Strict",
            self.name, self.path
        )
    }

    /// Pass only a newly issued, revocable product UI session. Never supply
    /// an operator API key, password, SSO assertion, or a Vault unlock.
    /// Returns (public window binding, sensitive Set-Cookie value).
    pub fn issue(&self, session: &str, remaining: Duration) -> Option<(String, String)> {
        if !valid_token(self.product, session)
            || remaining.as_secs() == 0
            || remaining > Duration::from_secs(86400)
        {
            return None;
        }
        Some((
            self.binding(session),
            self.cookie(session, remaining.as_secs()),
        ))
    }

    /// Only for a read-only initial status check. Verify the first element
    /// against the product's session store before returning the second to the
    /// window. A resume must never refresh the session deadline.
    pub fn resume(&self) -> Option<(&'a str, String)> {
        self.session.map(|session| (session, self.binding(session)))
    }

    /// Match the in-memory window binding on every ordinary operation,
    /// including sign-out. The product must still verify current authority.
    pub fn bound(&self, binding: &str) -> Option<&'a str> {
        let (token, expected) = self.resume()?;
        bool::from(expected.as_bytes().ct_eq(binding.as_bytes())).then_some(token)
    }

    /// Expire only after revoking the matching product session.
    pub fn clear(&self) -> String {
        self.cookie("", 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FORGE: [(&str, &[u8]); 4] = [
        ("Host", b"127.0.0.1:8110"),
        (
            "User-Agent",
            b"WebKit AppleWebKit/600 Safari/600 SoulsteadsDesktop/forge",
        ),
        ("X-Soulsteads-Desktop", b"1"),
        ("Origin", b"http://127.0.0.1:8110"),
    ];

    #[test]
    fn read_only_requests_can_omit_origin_but_may_not_disagree() {
        let get = |headers: &[(&str, &[u8])]| {
            for_request("forge", 8110, "GET", headers.iter().copied()).is_some()
        };
        assert!(get(&FORGE[..3]));
        assert!(get(&FORGE));
        assert!(!get(&FORGE[..2]));
        assert!(for_request("forge", 8110, "POST", FORGE[..3].iter().copied()).is_none());
        assert!(for_request("forge", 8110, "OPTIONS", FORGE).is_none());
        assert!(for_request("forge", 8111, "GET", FORGE).is_none());
        assert!(for_request("gateway", 8110, "GET", FORGE).is_none());
        let mut headers = FORGE;
        headers[3].1 = b"http://127.0.0.1:8111";
        assert!(!get(&headers));
        headers[3].1 = b"null";
        assert!(!get(&headers));
        for duplicate in FORGE {
            let mut headers = FORGE.to_vec();
            headers.push(duplicate);
            assert!(!get(&headers));
        }
        for (key, value) in [
            ("X-forwarded-proto", "http"),
            ("via", ""),
            ("Forwarded", ""),
            ("X-Original-URL", "/"),
            ("Sec-Fetch-Site", "cross-site"),
            ("Sec-Fetch-Site", "same-site"),
        ] {
            let mut headers = FORGE.to_vec();
            headers.push((key, value.as_bytes()));
            assert!(!get(&headers));
        }
    }

    #[test]
    fn require_the_same_window_binding_and_cookie_without_sliding_expiry() {
        for (product, path, prefix) in [
            ("manager", "/api", "owner."),
            ("forge", "/api", ""),
            ("gateway", "/v1", ""),
        ] {
            let session = format!("{prefix}{}", "a".repeat(64));
            let mut headers = FORGE.to_vec();
            let agent = format!("AppleWebKit/600 Safari/600 SoulsteadsDesktop/{product}");
            headers[1].1 = agent.as_bytes();
            let signed_out = for_request(product, 8110, "POST", headers.iter().copied()).unwrap();
            assert!(signed_out.resume().is_none());
            let ttl = Duration::from_secs(3600);
            let (binding, cookie) = signed_out.issue(&session, ttl).unwrap();
            assert!(binding.starts_with("desktop.") && binding.len() == 72);
            assert!(!binding.contains(&session));
            assert!(signed_out.bound(&binding).is_none());
            let name = format!("soulsteads-{product}-desktop-8110");
            assert_eq!(
                cookie,
                format!("{name}={session}; Path={path}; Max-Age=3600; HttpOnly; SameSite=Strict")
            );
            assert_eq!(
                signed_out.clear(),
                format!("{name}=; Path={path}; Max-Age=0; HttpOnly; SameSite=Strict")
            );
            for duration in [
                Duration::ZERO,
                Duration::from_millis(999),
                Duration::from_secs(86401),
            ] {
                assert!(signed_out.issue(&session, duration).is_none());
            }
            for bad in [
                "",
                "secret",
                "owner.",
                &format!("{session}; Domain=invalid"),
            ] {
                assert!(signed_out.issue(bad, ttl).is_none());
            }
            let pairs = format!("unrelated=1; {name}={session}");
            headers.push(("Cookie", pairs.as_bytes()));
            let request = for_request(product, 8110, "GET", headers.iter().copied()).unwrap();
            assert_eq!(request.resume(), Some((session.as_str(), binding.clone())));
            assert_eq!(request.bound(&binding), Some(session.as_str()));
            let (other, _) = signed_out
                .issue(&format!("{prefix}{}", "b".repeat(64)), ttl)
                .unwrap();
            assert!(request.bound(&other).is_none());
            assert!(request.bound(&session).is_none());
            headers.push(("cookie", pairs.as_bytes()));
            assert!(for_request(product, 8110, "GET", headers).is_none());
        }
    }
}
