use crate::events::AcceptedLineFingerprintsEventParams;
use crate::events::AcceptedLineFingerprintsEventRequest;
use crate::events::TrackEventRequest;
use git_info::canonicalize_git_remote_url;
use git_info::get_git_remote_urls_assume_git_repo;
use sha1::Digest;
use std::path::Path;

pub(crate) struct AcceptedLineFingerprintEventInput {
    pub(crate) event_type: &'static str,
    pub(crate) turn_id: String,
    pub(crate) thread_id: String,
    pub(crate) product_surface: Option<String>,
    pub(crate) model_slug: Option<String>,
    pub(crate) completed_at: u64,
    pub(crate) repo_hash: Option<String>,
    pub(crate) accepted_added_lines: u64,
    pub(crate) accepted_deleted_lines: u64,
}

pub(crate) fn accepted_line_counts_from_unified_diff(unified_diff: &str) -> (u64, u64) {
    parse_accepted_lines(unified_diff)
}

fn parse_accepted_lines(unified_diff: &str) -> (u64, u64) {
    let mut in_hunk = false;
    let mut accepted_added_lines = 0;
    let mut accepted_deleted_lines = 0;

    for line in unified_diff.lines() {
        if line.starts_with("diff --git ") {
            in_hunk = false;
            continue;
        }

        if line.starts_with("@@ ") {
            in_hunk = true;
            continue;
        }

        if !in_hunk && line.starts_with("+++ ") {
            continue;
        }

        if !in_hunk && line.starts_with("--- ") {
            continue;
        }

        if line.starts_with('+') {
            accepted_added_lines += 1;
            continue;
        }

        if line.starts_with('-') {
            accepted_deleted_lines += 1;
        }
    }

    (accepted_added_lines, accepted_deleted_lines)
}

fn fingerprint_hash(domain: &str, value: &str) -> String {
    let mut hasher = sha1::Sha1::new();
    hasher.update(b"file-line-v1\0");
    hasher.update(domain.as_bytes());
    hasher.update(b"\0");
    hasher.update(value.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub(crate) fn accepted_line_fingerprint_event_requests(
    input: AcceptedLineFingerprintEventInput,
) -> Vec<TrackEventRequest> {
    let AcceptedLineFingerprintEventInput {
        event_type,
        turn_id,
        thread_id,
        product_surface,
        model_slug,
        completed_at,
        repo_hash,
        accepted_added_lines,
        accepted_deleted_lines,
    } = input;

    vec![TrackEventRequest::AcceptedLineFingerprints(Box::new(
        AcceptedLineFingerprintsEventRequest {
            event_type: "codex_accepted_line_fingerprints",
            event_params: AcceptedLineFingerprintsEventParams {
                event_type,
                turn_id,
                thread_id,
                product_surface,
                model_slug,
                completed_at,
                repo_hash,
                accepted_added_lines,
                accepted_deleted_lines,
                // This event uploads aggregate counts, not local path/line fingerprints.
                line_fingerprints: Vec::new(),
            },
        },
    ))]
}

pub async fn accepted_line_repo_hash_for_cwd(cwd: &Path) -> Option<String> {
    let remotes = get_git_remote_urls_assume_git_repo(cwd).await?;
    remotes
        .get("origin")
        .or_else(|| remotes.values().next())
        .map(|remote_url| {
            let canonical_remote_url =
                canonicalize_git_remote_url(remote_url).unwrap_or_else(|| remote_url.to_string());
            fingerprint_hash("repo", &canonical_remote_url)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_only_preserves_existing_diff_boundaries() {
        for (diff, expected) in [
            ("", (0, 0)),
            ("--- a/x\n+++ b/x\n@@ -1 +0 @@\n-old\n", (0, 1)),
            ("+without path\n-\n", (1, 1)),
            ("+++ /dev/null\n+still counted\n", (1, 0)),
            ("+++ b/x\n@@ -0 +3 @@\n+}\n+ \t \n+x\n", (3, 0)),
            (
                "+pre\n--- ignored\n+++ b/first\n@@ odd\n--- deleted\n+++ added\n+λ  value\r\n\\ No newline",
                (3, 1),
            ),
            (
                "diff --git a/x b/x\n+++ b/x\n@@ -0 +1 @@\n+first line\ndiff --git a/y b/y\n+++ /dev/null\n+still counted\n-z\n",
                (2, 1),
            ),
            // Preserve prefix handling even without a well-formed hunk.
            (
                "+++ b/x\n+before hunk\n@@not a hunk\n+++ b/y\n+after header",
                (2, 0),
            ),
        ] {
            assert_eq!(
                accepted_line_counts_from_unified_diff(diff),
                expected,
                "{diff:?}"
            );
        }
    }

    #[test]
    fn skips_added_file_metadata_headers() {
        let diff = "\
diff --git a/new.py b/new.py
new file mode 100644
index 0000000..1111111
--- /dev/null
+++ b/new.py
@@ -0,0 +1 @@
+print('hello')
";

        assert_eq!(accepted_line_counts_from_unified_diff(diff), (1, 0));
    }
}
