use regex::Regex;
use std::sync::LazyLock;

// OpenAI legacy keys look like `sk-<base62>`, while modern keys include extra
// hyphenated prefixes (`sk-proj-`, `sk-svcacct-`, `sk-ant-api03-`, ...). Keep the
// character class permissive enough for those prefixes while still requiring a
// long tail so short identifiers are not over-redacted.
static OPENAI_KEY_REGEX: LazyLock<Regex> =
    LazyLock::new(|| compile_regex(r"sk-[A-Za-z0-9_-]{20,}"));
static AWS_ACCESS_KEY_ID_REGEX: LazyLock<Regex> =
    LazyLock::new(|| compile_regex(r"\bAKIA[0-9A-Z]{16}\b"));
static BEARER_TOKEN_REGEX: LazyLock<Regex> =
    LazyLock::new(|| compile_regex(r"(?i)\bBearer\s+[A-Za-z0-9._\-]{16,}\b"));
static SECRET_ASSIGNMENT_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    compile_regex(r#"(?i)\b(api[_-]?key|token|secret|password)\b(\s*[:=]\s*)(["']?)[^\s"']{8,}"#)
});

/// Remove secret and keys from a String. This is done on best effort basis following some
/// well-known REGEX.
pub fn redact_secrets(input: String) -> String {
    let redacted = OPENAI_KEY_REGEX.replace_all(&input, "[REDACTED_SECRET]");
    let redacted = AWS_ACCESS_KEY_ID_REGEX.replace_all(&redacted, "[REDACTED_SECRET]");
    let redacted = BEARER_TOKEN_REGEX.replace_all(&redacted, "Bearer [REDACTED_SECRET]");
    let redacted = SECRET_ASSIGNMENT_REGEX.replace_all(&redacted, "$1$2$3[REDACTED_SECRET]");

    redacted.to_string()
}

fn compile_regex(pattern: &str) -> Regex {
    match Regex::new(pattern) {
        Ok(regex) => regex,
        // Panic is ok thanks to `load_regex` test.
        Err(err) => panic!("invalid regex pattern `{pattern}`: {err}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_regex() {
        // The goal of this test is just to compile all the regex to prevent the panic
        let _ = redact_secrets("secret".to_string());
    }

    #[test]
    fn redacts_modern_openai_and_anthropic_keys() {
        let legacy = format!("sk-{}", "A".repeat(24));
        let project = format!("sk-proj-{}", "aB3_".repeat(10));
        let svcacct = format!("sk-svcacct-{}", "x".repeat(30));
        let anthropic = format!("sk-ant-api03-{}", "y".repeat(30));

        for key in [legacy, project, svcacct, anthropic] {
            assert_eq!(
                redact_secrets(format!("key is {key} done")),
                "key is [REDACTED_SECRET] done"
            );
        }
    }

    #[test]
    fn does_not_redact_plain_base64_or_short_sk_tokens() {
        let base64 = "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVowMTIzNDU2Nzg5";
        assert_eq!(redact_secrets(base64.to_string()), base64);
        assert_eq!(redact_secrets("sk-short".to_string()), "sk-short");
    }
}
