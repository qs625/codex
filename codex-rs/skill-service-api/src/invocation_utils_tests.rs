use super::SkillLoadOutcome;
use super::SkillMetadata;
use super::build_implicit_skill_path_indexes;
use super::canonicalize_if_exists;
use super::collect_reference_files;
use super::detect_skill_doc_read;
use super::detect_skill_script_run;
use super::script_run_token;
use codex_utils_absolute_path::AbsolutePathBuf;
use codex_utils_absolute_path::test_support::PathBufExt;
use codex_utils_absolute_path::test_support::test_path_buf;
use pretty_assertions::assert_eq;
use std::collections::HashMap;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;

fn test_skill_metadata(skill_doc_path: AbsolutePathBuf) -> SkillMetadata {
    SkillMetadata {
        name: "test-skill".to_string(),
        description: "test".to_string(),
        short_description: None,
        interface: None,
        dependencies: None,
        policy: None,
        path_to_skills_md: skill_doc_path,
        scope: protocol::protocol::SkillScope::User,
        plugin_id: None,
    }
}

fn test_path_display(unix_path: &str) -> String {
    test_path_buf(unix_path).display().to_string()
}

#[test]
fn script_run_detection_matches_runner_plus_extension() {
    let tokens = vec![
        "python3".to_string(),
        "-u".to_string(),
        "scripts/fetch_comments.py".to_string(),
    ];

    assert_eq!(script_run_token(&tokens).is_some(), true);
}

#[test]
fn script_run_detection_matches_rtk_prefixed_runner() {
    let tokens = vec![
        "rtk".to_string(),
        "python3".to_string(),
        "scripts/fetch_comments.py".to_string(),
    ];

    assert_eq!(script_run_token(&tokens), Some("scripts/fetch_comments.py"));
}

#[test]
fn script_run_detection_excludes_python_c() {
    let tokens = vec![
        "python3".to_string(),
        "-c".to_string(),
        "print(1)".to_string(),
    ];

    assert_eq!(script_run_token(&tokens).is_some(), false);
}

#[test]
fn skill_doc_read_detection_matches_absolute_path() {
    let skill_doc_path = test_path_buf("/tmp/skill-test/SKILL.md").abs();
    let normalized_skill_doc_path = canonicalize_if_exists(&skill_doc_path);
    let skill = test_skill_metadata(skill_doc_path);
    let outcome = SkillLoadOutcome {
        implicit_skills_by_scripts_dir: Arc::new(HashMap::new()),
        implicit_skills_by_doc_path: Arc::new(HashMap::from([(normalized_skill_doc_path, skill)])),
        ..Default::default()
    };

    let tokens = vec![
        "cat".to_string(),
        test_path_display("/tmp/skill-test/SKILL.md"),
        "|".to_string(),
        "head".to_string(),
    ];
    let found = detect_skill_doc_read(&outcome, &tokens, &test_path_buf("/tmp").abs());

    assert_eq!(
        found.map(|value| value.name),
        Some("test-skill".to_string())
    );
}

#[test]
fn skill_doc_read_detection_matches_file_under_skill_root() {
    let skill_doc_path = test_path_buf("/tmp/skill-test/SKILL.md").abs();
    let normalized_skill_root = canonicalize_if_exists(&test_path_buf("/tmp/skill-test").abs());
    let skill = test_skill_metadata(skill_doc_path);
    let outcome = SkillLoadOutcome {
        implicit_skills_by_scripts_dir: Arc::new(HashMap::new()),
        implicit_skills_by_doc_path: Arc::new(HashMap::new()),
        implicit_skills_by_root_dir: Arc::new(HashMap::from([(normalized_skill_root, skill)])),
        ..Default::default()
    };

    let tokens = vec![
        "rtk".to_string(),
        "cat".to_string(),
        test_path_display("/tmp/skill-test/templates/prompt.md"),
    ];
    let found = detect_skill_doc_read(&outcome, &tokens, &test_path_buf("/tmp").abs());

    assert_eq!(
        found.map(|value| value.name),
        Some("test-skill".to_string())
    );
}

#[test]
fn skill_doc_read_detection_matches_rtk_prefixed_reader() {
    let skill_doc_path = test_path_buf("/tmp/skill-test/SKILL.md").abs();
    let normalized_skill_doc_path = canonicalize_if_exists(&skill_doc_path);
    let skill = test_skill_metadata(skill_doc_path);
    let outcome = SkillLoadOutcome {
        implicit_skills_by_scripts_dir: Arc::new(HashMap::new()),
        implicit_skills_by_doc_path: Arc::new(HashMap::from([(normalized_skill_doc_path, skill)])),
        ..Default::default()
    };

    let tokens = vec![
        "rtk".to_string(),
        "sed".to_string(),
        "-n".to_string(),
        "1,20p".to_string(),
        test_path_display("/tmp/skill-test/SKILL.md"),
    ];
    let found = detect_skill_doc_read(&outcome, &tokens, &test_path_buf("/tmp").abs());

    assert_eq!(
        found.map(|value| value.name),
        Some("test-skill".to_string())
    );
}

#[test]
fn skill_doc_read_detection_matches_rtk_proxy_prefixed_reader() {
    let skill_doc_path = test_path_buf("/tmp/skill-test/SKILL.md").abs();
    let normalized_skill_doc_path = canonicalize_if_exists(&skill_doc_path);
    let skill = test_skill_metadata(skill_doc_path);
    let outcome = SkillLoadOutcome {
        implicit_skills_by_scripts_dir: Arc::new(HashMap::new()),
        implicit_skills_by_doc_path: Arc::new(HashMap::from([(normalized_skill_doc_path, skill)])),
        ..Default::default()
    };

    let tokens = vec![
        "rtk".to_string(),
        "proxy".to_string(),
        "cat".to_string(),
        test_path_display("/tmp/skill-test/SKILL.md"),
    ];
    let found = detect_skill_doc_read(&outcome, &tokens, &test_path_buf("/tmp").abs());

    assert_eq!(
        found.map(|value| value.name),
        Some("test-skill".to_string())
    );
}

#[test]
fn skill_script_run_detection_matches_relative_path_from_skill_root() {
    let skill_doc_path = test_path_buf("/tmp/skill-test/SKILL.md").abs();
    let scripts_dir = canonicalize_if_exists(&test_path_buf("/tmp/skill-test/scripts").abs());
    let skill = test_skill_metadata(skill_doc_path);
    let outcome = SkillLoadOutcome {
        implicit_skills_by_scripts_dir: Arc::new(HashMap::from([(scripts_dir, skill)])),
        implicit_skills_by_doc_path: Arc::new(HashMap::new()),
        ..Default::default()
    };
    let tokens = vec![
        "python3".to_string(),
        "scripts/fetch_comments.py".to_string(),
    ];

    let found = detect_skill_script_run(&outcome, &tokens, &test_path_buf("/tmp/skill-test").abs());

    assert_eq!(
        found.map(|value| value.name),
        Some("test-skill".to_string())
    );
}

#[test]
fn skill_script_run_detection_matches_absolute_path_from_any_workdir() {
    let skill_doc_path = test_path_buf("/tmp/skill-test/SKILL.md").abs();
    let scripts_dir = canonicalize_if_exists(&test_path_buf("/tmp/skill-test/scripts").abs());
    let skill = test_skill_metadata(skill_doc_path);
    let outcome = SkillLoadOutcome {
        implicit_skills_by_scripts_dir: Arc::new(HashMap::from([(scripts_dir, skill)])),
        implicit_skills_by_doc_path: Arc::new(HashMap::new()),
        ..Default::default()
    };
    let tokens = vec![
        "python3".to_string(),
        test_path_display("/tmp/skill-test/scripts/fetch_comments.py"),
    ];

    let found = detect_skill_script_run(&outcome, &tokens, &test_path_buf("/tmp/other").abs());

    assert_eq!(
        found.map(|value| value.name),
        Some("test-skill".to_string())
    );
}

#[test]
fn implicit_skill_indexes_include_reference_files() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let skill_root = AbsolutePathBuf::try_from(tempdir.path().to_path_buf()).expect("abs path");
    let skill_doc_path = skill_root.join("SKILL.md");
    let reference_path = skill_root.join("references").join("guide.md");
    fs::create_dir_all(reference_path.parent().expect("reference parent")).expect("mkdirs");
    fs::write(reference_path.as_path(), "guide").expect("write reference");

    let skill = test_skill_metadata(skill_doc_path);
    let expected_name = skill.name.clone();
    let (_, by_doc_path, by_root_dir) = build_implicit_skill_path_indexes(vec![skill.clone()]);

    assert_eq!(
        by_doc_path
            .get(&canonicalize_if_exists(&reference_path))
            .map(|value| value.name.clone()),
        Some(skill.name)
    );
    assert_eq!(
        by_root_dir
            .get(&canonicalize_if_exists(&skill_root))
            .map(|value| value.name.clone()),
        Some(expected_name)
    );
}

fn legacy_collect_reference_files(path: &Path) -> Vec<AbsolutePathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir(path) else {
        return files;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(legacy_collect_reference_files(path.as_path()));
        } else if path.is_file()
            && let Ok(path) = AbsolutePathBuf::try_from(path)
        {
            files.push(canonicalize_if_exists(&path));
        }
    }

    files
}

fn collect_reference_file_set(path: &Path) -> HashSet<AbsolutePathBuf> {
    collect_reference_files(path).into_iter().collect()
}

#[cfg(unix)]
#[test]
fn collect_reference_files_matches_legacy_semantics_with_symlinks() {
    use std::os::unix::fs::symlink;

    let tempdir = tempfile::tempdir().expect("tempdir");
    let references = tempdir.path().join("references");
    let nested = references.join("nested");
    let external = tempdir.path().join("external");
    fs::create_dir_all(&nested).expect("mkdirs");
    fs::create_dir_all(&external).expect("mkdirs");
    fs::write(references.join("top.md"), "top").expect("write");
    fs::write(nested.join("deep.md"), "deep").expect("write");
    fs::write(external.join("target.md"), "target").expect("write");
    fs::write(external.join("linked-dir.md"), "linked dir").expect("write");
    symlink(external.join("target.md"), references.join("file-link.md")).expect("symlink file");
    symlink(&external, references.join("dir-link")).expect("symlink dir");

    let expected = legacy_collect_reference_files(&references);
    let actual = collect_reference_files(&references);
    assert_eq!(
        actual.iter().cloned().collect::<HashSet<_>>(),
        expected.iter().cloned().collect::<HashSet<_>>()
    );

    let canonical_references = canonicalize_if_exists(
        &AbsolutePathBuf::try_from(references.clone()).expect("abs references"),
    );
    let canonical_external =
        canonicalize_if_exists(&AbsolutePathBuf::try_from(external.clone()).expect("abs external"));
    let actual = collect_reference_file_set(&references);
    assert!(actual.contains(&canonical_references.join("top.md")));
    assert!(actual.contains(&canonical_references.join("nested").join("deep.md")));
    assert!(
        actual.contains(&canonical_external.join("target.md")),
        "symlinked file must be indexed by its real path"
    );
    assert!(
        !actual.contains(&canonical_references.join("file-link.md")),
        "symlink path itself must not be indexed"
    );
    assert!(
        actual.contains(&canonical_external.join("linked-dir.md")),
        "symlinked directory contents must be indexed by real path"
    );
}

#[cfg(unix)]
#[test]
fn collect_reference_files_skips_broken_symlinks() {
    use std::os::unix::fs::symlink;

    let tempdir = tempfile::tempdir().expect("tempdir");
    let references = tempdir.path().join("references");
    fs::create_dir_all(&references).expect("mkdirs");
    fs::write(references.join("kept.md"), "kept").expect("write");
    symlink(
        tempdir.path().join("missing.md"),
        references.join("broken.md"),
    )
    .expect("symlink");

    let canonical_references = canonicalize_if_exists(
        &AbsolutePathBuf::try_from(references.clone()).expect("abs references"),
    );
    let actual = collect_reference_file_set(&references);
    assert!(
        actual.contains(&canonical_references.join("kept.md")),
        "broken symlinks must not drop regular siblings"
    );
    assert!(
        !actual.contains(&canonical_references.join("broken.md")),
        "broken symlinks must not be indexed"
    );
    assert_eq!(
        actual,
        legacy_collect_reference_files(&references)
            .into_iter()
            .collect::<HashSet<_>>()
    );
}

#[test]
fn collect_reference_files_keeps_literal_tilde_file_name() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let references = tempdir.path().join("references");
    fs::create_dir_all(&references).expect("mkdirs");
    fs::write(references.join("~"), "literal tilde").expect("write");

    let canonical_references = canonicalize_if_exists(
        &AbsolutePathBuf::try_from(references.clone()).expect("abs references"),
    );
    let literal_tilde =
        AbsolutePathBuf::try_from(canonical_references.as_path().join("~")).expect("tilde path");
    let actual = collect_reference_file_set(&references);
    assert!(
        actual.contains(&literal_tilde),
        "a literal ~ file name must stay under the reference directory"
    );
    assert_eq!(
        actual,
        legacy_collect_reference_files(&references)
            .into_iter()
            .collect::<HashSet<_>>()
    );
}

#[cfg(unix)]
#[test]
fn collect_reference_files_matches_legacy_for_relative_targets() {
    use std::os::unix::fs::symlink;

    let tempdir = tempfile::tempdir().expect("tempdir");
    let references = tempdir.path().join("references");
    fs::create_dir_all(references.join("nested")).expect("mkdirs");
    fs::write(references.join("nested").join("target.md"), "target").expect("write");
    symlink("nested/target.md", references.join("relative-link.md")).expect("symlink file");

    let canonical_references = canonicalize_if_exists(
        &AbsolutePathBuf::try_from(references.clone()).expect("abs references"),
    );
    let actual = collect_reference_file_set(&references);
    assert!(
        actual.contains(&canonical_references.join("nested").join("target.md")),
        "a relative symlink target must be indexed by its real path"
    );
    assert!(
        !actual.contains(&canonical_references.join("relative-link.md")),
        "the symlink path itself must not be indexed"
    );
    assert_eq!(
        actual,
        legacy_collect_reference_files(&references)
            .into_iter()
            .collect::<HashSet<_>>()
    );
}

/// The parallel reference scan must emit files in exactly the same order as the
/// original serial depth-first recursion, not merely the same set.
#[test]
fn collect_reference_files_preserves_depth_first_order() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let references = tempdir.path().join("references");
    fs::create_dir_all(references.join("a/deep")).expect("mkdirs");
    fs::create_dir_all(references.join("b")).expect("mkdirs");
    fs::write(references.join("first.md"), "1").expect("write");
    fs::write(references.join("a/one.md"), "2").expect("write");
    fs::write(references.join("a/deep/two.md"), "3").expect("write");
    fs::write(references.join("a/three.md"), "4").expect("write");
    fs::write(references.join("b/four.md"), "5").expect("write");
    fs::write(references.join("last.md"), "6").expect("write");

    let expected = legacy_collect_reference_files(&references);
    let actual = collect_reference_files(&references);

    assert_eq!(actual, expected, "depth-first order must be preserved");
}
