use std::path::Path;
use std::path::PathBuf;

use config_types::frontmatter::double_quote_end;
use config_types::frontmatter::parse_single_quoted_scalar;
use config_types::frontmatter::strip_inline_comment;
use config_types::frontmatter::validate_trailing_comment;

/// File name of the per-thread agent role stored next to the rollout segments.
pub const ROLE_FILE_NAME: &str = "role.md";

/// Parsed contents of a thread's `role.md`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleFile {
    pub description: Option<String>,
    pub instructions: Option<String>,
}

impl RoleFile {
    pub fn has_content(&self) -> bool {
        self.description.as_deref().is_some_and(|value| !value.trim().is_empty())
            || self
                .instructions
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
    }
}

/// Resolve the `role.md` path for a thread from its current rollout path.
///
/// Directory-layout rollouts keep `role.md` beside `compact-000000.jsonl` and
/// `segments.json`, so archiving or moving the thread container moves the role
/// with it. Flat legacy rollouts share a date directory, so their role file is
/// keyed by the rollout stem to avoid colliding with sibling threads.
pub fn role_file_path_for_rollout(rollout_path: &Path) -> PathBuf {
    let container_path = rollout::rollout_container_path(rollout_path);
    if rollout_path.is_dir() || rollout::is_session_container_path(&container_path) {
        return container_path.join(ROLE_FILE_NAME);
    }
    let parent = rollout_path.parent().unwrap_or_else(|| Path::new(""));
    let stem = rollout::base_rollout_stem(&container_path)
        .unwrap_or_else(|| ROLE_FILE_NAME.to_string());
    parent.join(format!("{stem}.role.md"))
}

/// Parse a role file leniently.
///
/// The file may use YAML frontmatter with `description: ...` followed by the
/// instructions body. Frontmatter is optional; the whole file is then treated
/// as instructions. A missing or empty description is allowed as long as the
/// instructions body is non-empty.
pub fn parse_role_file(contents: &str) -> RoleFile {
    let normalized = contents.strip_prefix('\u{feff}').unwrap_or(contents);
    let (frontmatter, body) = split_frontmatter(normalized);
    let description = frontmatter
        .and_then(parse_frontmatter_description)
        .and_then(normalize_optional);
    let instructions = normalize_optional(body.to_string());
    RoleFile {
        description,
        instructions,
    }
}

/// Render a role file from a description and instructions body.
#[cfg(test)]
pub fn render_role_file(description: Option<&str>, instructions: &str) -> String {
    let instructions = instructions.trim();
    match normalize_optional(description.unwrap_or_default().to_string()) {
        Some(description) => format!(
            "---\ndescription: {}\n---\n\n{}\n",
            serde_json::to_string(&description).unwrap_or_else(|_| format!("\"{description}\"")),
            instructions
        ),
        None => format!("{instructions}\n"),
    }
}

/// Read and parse the thread's `role.md`, returning `None` when it is absent or
/// carries no usable description/instructions.
pub async fn read_role_file(rollout_path: &Path) -> std::io::Result<Option<RoleFile>> {
    let path = role_file_path_for_rollout(rollout_path);
    let contents = match tokio::fs::read_to_string(&path).await {
        Ok(contents) => contents,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let role = parse_role_file(&contents);
    Ok(role.has_content().then_some(role))
}

/// Read the thread's role file while preserving its exact-file write capability
/// when the file exists.
///
/// A successful read returns the path and parsed role. A `NotFound` read is a
/// confirmed miss and drops the path without another metadata probe. Any other
/// read error keeps the path when the file still exists (or when existence is
/// indeterminate), so an unreadable `role.md` retains its exact-file write
/// capability; a confirmed missing path after a non-`NotFound` error is dropped.
pub async fn probe_role_file(
    rollout_path: &Path,
) -> (Option<PathBuf>, Option<RoleFile>, Option<std::io::Error>) {
    let path = role_file_path_for_rollout(rollout_path);
    match tokio::fs::read_to_string(&path).await {
        Ok(contents) => {
            let role = parse_role_file(&contents);
            (Some(path), role.has_content().then_some(role), None)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (None, None, None),
        Err(err) => {
            let path = tokio::fs::try_exists(&path)
                .await
                .unwrap_or(true)
                .then_some(path);
            (path, None, Some(err))
        }
    }
}

/// Ensure the role file exists so sandbox policies that grant an exact-file
/// writable root can bind or allow it before the agent edits it. The placeholder
/// is empty and therefore still falls back to durable metadata when read.
pub async fn ensure_role_file_exists(rollout_path: &Path) -> std::io::Result<PathBuf> {
    let path = role_file_path_for_rollout(rollout_path);
    // Fast path: the container directory and `role.md` already exist for every
    // resumed thread, so one `create_new` open is enough. Creating the parent
    // unconditionally first would add a directory-stat walk (and possibly an
    // mkdir attempt) to every cold resume for a file that is already there.
    let first = tokio::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .await;
    match first {
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            // The thread container has not been materialized yet (or the rollout
            // path is an external directory): create the parent and retry once.
            if let Some(parent) = path.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            match tokio::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)
                .await
            {
                Ok(_) => {}
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err),
            }
        }
        Err(err) => return Err(err),
    }
    Ok(path)
}

/// Ensure the thread's `role.md` exists and return its parsed contents in one
/// step.
///
/// A resumed thread's role file is already in place and unchanged, so the
/// common case is a single read: no parent-directory creation and no separate
/// `create_new` open. Only a confirmed miss creates the placeholder that
/// exact-file sandbox grants bind to, exactly like [`ensure_role_file_exists`].
pub async fn ensure_and_read_role_file(
    rollout_path: &Path,
) -> std::io::Result<(PathBuf, Option<RoleFile>)> {
    let path = role_file_path_for_rollout(rollout_path);
    match tokio::fs::read_to_string(&path).await {
        Ok(contents) => {
            let role = parse_role_file(&contents);
            Ok((path, role.has_content().then_some(role)))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            ensure_role_file_exists(rollout_path).await?;
            Ok((path, None))
        }
        Err(err) => Err(err),
    }
}

/// Copy a source thread's `role.md` into a forked thread's rollout container.
///
/// Missing or content-less source files are intentionally not copied: the fork
/// keeps the empty placeholder that bootstrap created and falls back to durable
/// role metadata just like the source does. Returns whether a file was copied.
pub async fn copy_role_file(
    source_rollout_path: &Path,
    target_rollout_path: &Path,
) -> std::io::Result<bool> {
    let source_path = role_file_path_for_rollout(source_rollout_path);
    let contents = match tokio::fs::read_to_string(&source_path).await {
        Ok(contents) => contents,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err),
    };
    if !parse_role_file(&contents).has_content() {
        return Ok(false);
    }
    let target_path = role_file_path_for_rollout(target_rollout_path);
    if let Some(parent) = target_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&target_path, contents).await?;
    Ok(true)
}

/// Write the thread's `role.md`, creating the thread directory if necessary.
#[cfg(test)]
pub async fn write_role_file(
    rollout_path: &Path,
    description: Option<&str>,
    instructions: &str,
) -> std::io::Result<PathBuf> {
    let path = role_file_path_for_rollout(rollout_path);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let rendered = render_role_file(description, instructions);
    tokio::fs::write(&path, rendered).await?;
    Ok(path)
}

fn split_frontmatter(contents: &str) -> (Option<&str>, &str) {
    let Some(first_line_end) = contents.find('\n') else {
        return (None, contents);
    };
    if contents[..first_line_end].trim_end_matches('\r') != "---" {
        return (None, contents);
    }
    let rest = &contents[first_line_end + 1..];
    let mut offset = 0;
    while let Some(relative_end) = rest[offset..].find('\n') {
        let line_end = offset + relative_end;
        let line = rest[offset..line_end].trim_end_matches('\r');
        if line == "---" {
            let frontmatter = &rest[..offset];
            let body = &rest[line_end + 1..];
            return (Some(frontmatter), body);
        }
        offset = line_end + 1;
    }
    let last_line = rest[offset..].trim_end_matches('\r');
    if last_line == "---" {
        return (Some(&rest[..offset]), "");
    }
    (None, contents)
}

fn parse_frontmatter_description(frontmatter: &str) -> Option<String> {
    let lines = frontmatter.lines().collect::<Vec<_>>();
    let mut description = None;
    let mut index = 0;
    while index < lines.len() {
        let line_number = index + 1;
        let line = lines[index];
        let Some((key, raw_value)) = line.split_once(':') else {
            index += 1;
            continue;
        };
        if key.trim() != "description" || line.starts_with(' ') || line.starts_with('\t') {
            index += 1;
            continue;
        }
        let value = raw_value.trim();
        index += 1;
        let mut continuation = Vec::new();
        while index < lines.len() {
            let next = lines[index];
            if next.trim().is_empty() || next.trim_start().starts_with('#') {
                if !continuation.is_empty() {
                    continuation.push(String::new());
                }
                index += 1;
                continue;
            }
            if next.starts_with(' ') || next.starts_with('\t') {
                continuation.push(next.trim().to_string());
                index += 1;
                continue;
            }
            break;
        }
        let parsed = if matches!(value, "" | "|" | "|-" | "|+" | ">" | ">-" | ">+") {
            let block = continuation.join("\n");
            let trimmed = block.trim_end_matches('\n');
            let folded = if value.starts_with('>') {
                trimmed
                    .split('\n')
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                trimmed.to_string()
            };
            normalize_optional(folded)
        } else {
            let mut scalar = parse_scalar(value, line_number)
                .unwrap_or_else(|| strip_inline_comment(value).trim().to_string());
            let continuation = continuation
                .into_iter()
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            if !continuation.is_empty() {
                if !scalar.is_empty() {
                    scalar.push(' ');
                }
                scalar.push_str(continuation.trim());
            }
            normalize_optional(scalar)
        };
        description = parsed;
    }
    description
}

fn parse_scalar(value: &str, line_number: usize) -> Option<String> {
    if value.starts_with('"') {
        let end = double_quote_end(value, line_number).ok()?;
        validate_trailing_comment(&value[end + 1..], line_number, "unexpected trailing text")
            .ok()?;
        return serde_json::from_str::<String>(&value[..=end]).ok();
    }
    if value.starts_with('\'') {
        let (parsed, trailing) = parse_single_quoted_scalar(value, line_number).ok()?;
        validate_trailing_comment(trailing, line_number, "unexpected trailing text").ok()?;
        return Some(parsed);
    }
    Some(strip_inline_comment(value).trim().to_string())
}

fn normalize_optional(value: String) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_file_path_lives_in_directory_container() {
        let rollout = Path::new("/tmp/sessions/rollout-abc/compact-000000.jsonl");
        assert_eq!(
            role_file_path_for_rollout(rollout),
            PathBuf::from("/tmp/sessions/rollout-abc/role.md")
        );
    }

    #[tokio::test]
    async fn copy_role_file_preserves_pending_edits_in_new_container() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source_rollout = temp
            .path()
            .join("rollout-source")
            .join("compact-000000.jsonl");
        let target_rollout = temp
            .path()
            .join("rollout-target")
            .join("compact-000000.jsonl");
        write_role_file(
            &source_rollout,
            Some("Pending fork role."),
            "Pending role instructions that were never compacted.",
        )
        .await
        .expect("write source role");
        ensure_role_file_exists(&target_rollout)
            .await
            .expect("create target placeholder");

        let copied = copy_role_file(&source_rollout, &target_rollout)
            .await
            .expect("copy role file");

        assert!(copied);
        let source_contents =
            std::fs::read_to_string(role_file_path_for_rollout(&source_rollout))
                .expect("read source role");
        let target_contents =
            std::fs::read_to_string(role_file_path_for_rollout(&target_rollout))
                .expect("read target role");
        assert_eq!(target_contents, source_contents);
        let parsed = parse_role_file(&target_contents);
        assert_eq!(parsed.description.as_deref(), Some("Pending fork role."));
        assert_eq!(
            parsed.instructions.as_deref(),
            Some("Pending role instructions that were never compacted.")
        );
    }

    #[tokio::test]
    async fn copy_role_file_skips_missing_or_empty_source() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source_rollout = temp
            .path()
            .join("rollout-source")
            .join("compact-000000.jsonl");
        let target_rollout = temp
            .path()
            .join("rollout-target")
            .join("compact-000000.jsonl");
        ensure_role_file_exists(&target_rollout)
            .await
            .expect("create target placeholder");

        assert!(
            !copy_role_file(&source_rollout, &target_rollout)
                .await
                .expect("missing source is skipped"),
            "a source without role.md must not copy anything"
        );

        ensure_role_file_exists(&source_rollout)
            .await
            .expect("create empty source placeholder");
        assert!(
            !copy_role_file(&source_rollout, &target_rollout)
                .await
                .expect("empty source is skipped"),
            "an empty source role.md must not overwrite the fork placeholder"
        );
        let target_contents =
            std::fs::read_to_string(role_file_path_for_rollout(&target_rollout))
                .expect("read target role");
        assert!(target_contents.is_empty());
    }

    #[tokio::test]
    async fn probe_role_file_drops_confirmed_missing_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        let rollout = temp
            .path()
            .join("rollout-missing")
            .join("compact-000000.jsonl");

        let (path, role, read_err) = probe_role_file(&rollout).await;
        assert_eq!(path, None);
        assert_eq!(role, None);
        assert!(read_err.is_none());
    }

    #[tokio::test]
    async fn probe_role_file_reads_existing_role_and_keeps_path() {
        let temp = tempfile::tempdir().expect("tempdir");
        let rollout = temp
            .path()
            .join("rollout-existing")
            .join("compact-000000.jsonl");
        write_role_file(&rollout, Some("Existing role."), "Existing instructions.")
            .await
            .expect("write role");

        let (path, role, read_err) = probe_role_file(&rollout).await;

        assert_eq!(path, Some(role_file_path_for_rollout(&rollout)));
        let role = role.expect("existing role must be parsed");
        assert_eq!(role.description.as_deref(), Some("Existing role."));
        assert_eq!(role.instructions.as_deref(), Some("Existing instructions."));
        assert!(read_err.is_none());
    }

    #[tokio::test]
    async fn probe_role_file_keeps_empty_existing_placeholder_path() {
        let temp = tempfile::tempdir().expect("tempdir");
        let rollout = temp
            .path()
            .join("rollout-empty")
            .join("compact-000000.jsonl");
        write_role_file(&rollout, None, "")
            .await
            .expect("write empty placeholder");

        let (path, role, read_err) = probe_role_file(&rollout).await;

        assert_eq!(path, Some(role_file_path_for_rollout(&rollout)));
        assert_eq!(role, None);
        assert!(read_err.is_none());
    }

    #[tokio::test]
    async fn ensure_role_file_exists_preserves_an_existing_role_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        let rollout = temp
            .path()
            .join("rollout-existing")
            .join("compact-000000.jsonl");
        write_role_file(&rollout, Some("Existing role."), "Keep these instructions.")
            .await
            .expect("write role");
        let before = std::fs::read_to_string(role_file_path_for_rollout(&rollout))
            .expect("read existing role");

        let path = ensure_role_file_exists(&rollout)
            .await
            .expect("ensure an existing role file");

        assert_eq!(path, role_file_path_for_rollout(&rollout));
        assert_eq!(
            std::fs::read_to_string(&path).expect("read role after ensure"),
            before,
            "the fast path must not truncate or rewrite an existing role file"
        );
    }

    #[tokio::test]
    async fn ensure_and_read_role_file_reads_an_existing_role_without_rewriting_it() {
        let temp = tempfile::tempdir().expect("tempdir");
        let rollout = temp
            .path()
            .join("rollout-role")
            .join("compact-000000.jsonl");
        write_role_file(&rollout, Some("Existing role."), "Existing instructions.")
            .await
            .expect("write role");
        let before = std::fs::read_to_string(role_file_path_for_rollout(&rollout))
            .expect("read existing role");

        let (path, role) = ensure_and_read_role_file(&rollout)
            .await
            .expect("ensure and read existing role");

        assert_eq!(path, role_file_path_for_rollout(&rollout));
        let role = role.expect("existing role must be parsed");
        assert_eq!(role.description.as_deref(), Some("Existing role."));
        assert_eq!(
            role.instructions.as_deref(),
            Some("Existing instructions.")
        );
        assert_eq!(
            std::fs::read_to_string(&path).expect("read role after ensure"),
            before,
            "the read-first path must leave the existing role file byte-identical"
        );
    }

    #[tokio::test]
    async fn ensure_and_read_role_file_creates_an_empty_placeholder_when_missing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let rollout = temp
            .path()
            .join("rollout-new")
            .join("compact-000000.jsonl");

        let (path, role) = ensure_and_read_role_file(&rollout)
            .await
            .expect("ensure and read missing role");

        assert_eq!(path, role_file_path_for_rollout(&rollout));
        assert_eq!(role, None, "a fresh placeholder has no usable role");
        assert!(
            std::fs::read_to_string(&path)
                .expect("read placeholder")
                .is_empty(),
            "the placeholder must stay empty so durable metadata is used"
        );
    }

    #[tokio::test]
    async fn probe_role_file_keeps_unreadable_existing_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        let rollout = temp
            .path()
            .join("rollout-unreadable")
            .join("compact-000000.jsonl");
        let role_path = role_file_path_for_rollout(&rollout);
        std::fs::create_dir_all(&role_path).expect("create unreadable role directory");

        let (path, role, read_err) = probe_role_file(&rollout).await;
        assert_eq!(path, Some(role_path));
        assert_eq!(role, None);
        assert!(read_err.is_some());
    }

    #[test]
    fn role_file_path_supports_flat_rollouts() {
        let rollout = Path::new("/tmp/sessions/2025/01/rollout-2025-01-01-abc.jsonl");
        assert_eq!(
            role_file_path_for_rollout(rollout),
            PathBuf::from("/tmp/sessions/2025/01/rollout-2025-01-01-abc.role.md")
        );
    }

    #[test]
    fn role_file_path_uses_base_stem_for_flat_compact_segments() {
        let rollout = Path::new(
            "/tmp/sessions/2025/01/rollout-2025-01-01-abc.compact-000001.jsonl",
        );
        assert_eq!(
            role_file_path_for_rollout(rollout),
            PathBuf::from("/tmp/sessions/2025/01/rollout-2025-01-01-abc.role.md")
        );
    }

    #[test]
    fn parses_description_and_body() {
        let parsed = parse_role_file(
            "---\ndescription: \"Owns the feature end to end.\"\n---\n\nYou are the owner.\n",
        );
        assert_eq!(parsed.description.as_deref(), Some("Owns the feature end to end."));
        assert_eq!(parsed.instructions.as_deref(), Some("You are the owner."));
    }

    #[test]
    fn accepts_body_only_and_missing_frontmatter() {
        let parsed = parse_role_file("Always verify the result.");
        assert_eq!(parsed.description, None);
        assert_eq!(parsed.instructions.as_deref(), Some("Always verify the result."));
        assert!(parsed.has_content());
    }

    #[test]
    fn accepts_description_only() {
        let parsed = parse_role_file("---\ndescription: Reviewer\n---\n");
        assert_eq!(parsed.description.as_deref(), Some("Reviewer"));
        assert_eq!(parsed.instructions, None);
        assert!(parsed.has_content());
    }

    #[test]
    fn rejects_empty_files() {
        assert!(!parse_role_file("").has_content());
        assert!(!parse_role_file("---\ndescription:   \n---\n").has_content());
    }

    #[test]
    fn handles_quoted_and_commented_description() {
        let parsed = parse_role_file(
            "---\ndescription: 'Owns it: end to end' # note\n---\nBody.\n",
        );
        assert_eq!(parsed.description.as_deref(), Some("Owns it: end to end"));
        assert_eq!(parsed.instructions.as_deref(), Some("Body."));
    }

    #[test]
    fn renders_round_trip() {
        let rendered = render_role_file(Some("Owns it"), "Do the work.");
        let parsed = parse_role_file(&rendered);
        assert_eq!(parsed.description.as_deref(), Some("Owns it"));
        assert_eq!(parsed.instructions.as_deref(), Some("Do the work."));
    }

    #[test]
    fn renders_special_descriptions_safely() {
        let description = "Owns: #1 'quoted' - and true";
        let rendered = render_role_file(Some(description), "Body");
        let parsed = parse_role_file(&rendered);
        assert_eq!(parsed.description.as_deref(), Some(description));
    }

    #[test]
    fn parses_crlf_and_indented_continuations() {
        let parsed = parse_role_file(
            "---\r\ndescription: Owns the feature\r\n  end to end.\r\n---\r\n\r\nBody.\r\n",
        );
        assert_eq!(
            parsed.description.as_deref(),
            Some("Owns the feature end to end.")
        );
        assert_eq!(parsed.instructions.as_deref(), Some("Body."));
    }

    #[test]
    fn parses_multiline_frontmatter_description() {
        let parsed = parse_role_file(
            "---\ndescription: >-\n  Owns the feature\n  end to end.\n---\nBody.\n",
        );
        assert_eq!(
            parsed.description.as_deref(),
            Some("Owns the feature end to end.")
        );
        assert_eq!(parsed.instructions.as_deref(), Some("Body."));
    }

    #[test]
    fn treats_unclosed_frontmatter_as_body() {
        let contents = "---\ndescription: not frontmatter\n";
        let parsed = parse_role_file(contents);
        assert_eq!(parsed.description, None);
        assert_eq!(parsed.instructions.as_deref(), Some(contents.trim()));
    }
}
