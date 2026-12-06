//! Keeping secrets and page addresses out of diagnostics.
//!
//! Anything printed or shown in an error that came from a network address passes through here. A
//! query string can hold a search term, a session id or a token, and a GitHub token must never be
//! written anywhere at all. The message keeps what makes it useful, which is the address it failed
//! on, and loses the part that can carry what a person typed.

/// A URL without its query string or fragment: the address, which is what a message needs, and
/// none of the part that can hold what someone searched for.
pub fn url_without_query(u: &str) -> String {
    let cut = u.find(['?', '#']).unwrap_or(u.len());
    u[..cut].to_string()
}

/// A diagnostic line with every URL reduced to its address and every token-shaped value replaced.
/// Words are treated one at a time, so the rest of the sentence is left exactly as it was.
pub fn scrub(s: &str) -> String {
    let mut out: Vec<String> = Vec::with_capacity(8);
    for word in s.split(' ') {
        let w = if word.contains("://") || word.starts_with('/') { url_without_query(word) } else { word.to_string() };
        out.push(redact_secrets(&w));
    }
    out.join(" ")
}

/// Replaces anything shaped like a credential with `[redacted]`: a GitHub token (a known prefix and
/// a run of letters, digits and underscores), and the value after `token=` or `Bearer`, which is how
/// one arrives in a copied query string or header.
fn redact_secrets(w: &str) -> String {
    let mut s = w.to_string();
    for prefix in ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"] {
        let mut from = 0;
        while let Some(i) = s[from..].find(prefix) {
            let at = from + i;
            let body = at + prefix.len();
            let len = s[body..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').count();
            s.replace_range(at..body + len, "[redacted]");
            from = at + "[redacted]".len();
        }
    }
    for key in ["token=", "Bearer", "bearer"] {
        let mut from = 0;
        while let Some(i) = s[from..].find(key) {
            let at = from + i;
            let mut start = at + key.len();
            if s[start..].starts_with(' ') {
                start += 1;
            }
            let len = s[start..].chars().take_while(|c| !c.is_whitespace() && *c != '&').count();
            if len > 0 {
                s.replace_range(start..start + len, "[redacted]");
            }
            from = at + key.len();
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A search term, a session id or a token in a query string has no business in a log line or in
    /// an error the page shows. The address itself stays, because that is what makes the message
    /// useful when something fails.
    #[test]
    fn browser_query_strings_are_not_logged() {
        let line = "icon fetch failed for https://example.com/search?q=private+term&token=abc123: timed out";
        let out = scrub(line);
        assert!(!out.contains("private+term"), "the search term survived: {}", out);
        assert!(!out.contains("abc123"), "the query value survived: {}", out);
        assert!(out.contains("https://example.com/search"), "the address has to stay: {}", out);
        assert!(out.contains("timed out"), "the reason has to stay: {}", out);
        assert_eq!(url_without_query("https://example.com/a/b?c=d#e"), "https://example.com/a/b");
        assert_eq!(url_without_query("https://example.com/a/b"), "https://example.com/a/b");
    }

    /// A token is never part of a diagnostic line, whichever way it arrives: as a bare token, after
    /// `Bearer`, or in a query string.
    #[test]
    fn github_token_never_appears_in_logs() {
        let token = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";
        for line in [
            format!("request failed: {}", token),
            format!("Authorization: Bearer {}", token),
            format!("https://api.github.com/user?access_token={}", token),
            format!("github_pat_11ABCDEFG0abcdefghijklmnop {}", token),
        ] {
            let out = scrub(&line);
            assert!(!out.contains(token), "the token reached a diagnostic line: {}", out);
        }
        // A bare token, a header value and a token-shaped prefix all say that something was taken
        // out, so a person reading the log can see the line was redacted rather than empty.
        assert!(scrub(&format!("Authorization: Bearer {}", token)).contains("[redacted]"));
        assert!(scrub(&token).contains("[redacted]"));
        assert!(scrub("github_pat_11ABCDEFG0abcdefghijklmnop").contains("[redacted]"));
        // A line with no secret in it comes back as it was, so diagnostics stay readable.
        let plain = "GitHub returned HTTP 404 for /users/nobody. Is the username spelled right?";
        assert_eq!(scrub(plain), plain);
    }
}
