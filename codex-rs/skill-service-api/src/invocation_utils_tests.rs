use super::SkillLoadOutcome;
use super::SkillMetadata;
use super::build_implicit_skill_path_indexes;
use super::canonicalize_if_exists;
use super::detect_skill_doc_read;
use super::detect_skill_script_run;
use super::script_run_token;
use codex_utils_absolute_path::AbsolutePathBuf;
use codex_utils_absolute_path::test_support::PathBufExt;
use codex_utils_absolute_path::test_support::test_path_buf;
use pretty_assertions::assert_eq;
use std::collections::HashMap;
use std::fs;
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
fn implicit_skill_indexes_resolve_reference_files_through_skill_root() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let skill_root = AbsolutePathBuf::try_from(tempdir.path().to_path_buf()).expect("abs path");
    let skill_doc_path = skill_root.join("SKILL.md");
    let reference_path = skill_root
        .join("references")
        .join("a")
        .join("b")
        .join("guide.md");
    fs::create_dir_all(reference_path.parent().expect("reference parent")).expect("mkdirs");
    fs::write(reference_path.as_path(), "guide").expect("write reference");

    let skill = test_skill_metadata(skill_doc_path);
    let expected_name = skill.name.clone();
    let (_, by_doc_path, by_root_dir) = build_implicit_skill_path_indexes(vec![skill]);

    // Reference files are intentionally not pre-filled: the ancestor walk over
    // `by_root_dir` resolves them, so enumeration would only add cold-load I/O.
    // The doc-path index holds only each skill's own SKILL.md.
    assert_eq!(
        by_doc_path.keys().cloned().collect::<Vec<_>>(),
        vec![canonicalize_if_exists(&skill_root.join("SKILL.md"))],
        "only SKILL.md itself is expected in the doc-path index"
    );
    assert!(
        !by_doc_path.contains_key(&canonicalize_if_exists(&reference_path)),
        "reference files must not be pre-filled"
    );
    assert_eq!(
        by_root_dir
            .get(&canonicalize_if_exists(&skill_root))
            .map(|value| value.name.clone()),
        Some(expected_name.clone())
    );

    let outcome = SkillLoadOutcome {
        implicit_skills_by_scripts_dir: Arc::new(HashMap::new()),
        implicit_skills_by_doc_path: Arc::new(by_doc_path),
        implicit_skills_by_root_dir: Arc::new(by_root_dir),
        ..Default::default()
    };
    let found = detect_skill_doc_read(
        &outcome,
        &[
            "cat".to_string(),
            reference_path.to_string_lossy().into_owned(),
        ],
        &test_path_buf("/").abs(),
    );
    assert_eq!(found.map(|value| value.name), Some(expected_name));
}

#[cfg(unix)]
mod reference_symlink_regressions {
    use crate::invocation_utils::build_implicit_skill_path_indexes;
    use crate::invocation_utils::detect_skill_doc_read;
    use crate::invocation_utils::reference_enumeration_calls;

    use super::SkillLoadOutcome;
    use super::SkillMetadata;
    use super::test_path_buf;
    use super::test_skill_metadata;
    use codex_utils_absolute_path::AbsolutePathBuf;
    use codex_utils_absolute_path::test_support::PathBufExt;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::sync::Arc;

    fn outcome_for(skills: Vec<SkillMetadata>) -> SkillLoadOutcome {
        let (by_scripts_dir, by_doc_path, by_root_dir) = build_implicit_skill_path_indexes(skills);
        SkillLoadOutcome {
            implicit_skills_by_scripts_dir: Arc::new(by_scripts_dir),
            implicit_skills_by_doc_path: Arc::new(by_doc_path),
            implicit_skills_by_root_dir: Arc::new(by_root_dir),
            ..Default::default()
        }
    }

    fn cat(outcome: &SkillLoadOutcome, path: &std::path::Path) -> Option<String> {
        detect_skill_doc_read(
            outcome,
            &["cat".to_string(), path.to_string_lossy().into_owned()],
            &test_path_buf("/").abs(),
        )
        .map(|skill| skill.name)
    }

    fn skill(name: &str, dir: &std::path::Path) -> SkillMetadata {
        let mut metadata = test_skill_metadata(
            AbsolutePathBuf::try_from(dir.join("SKILL.md")).expect("abs skill doc"),
        );
        metadata.name = name.to_string();
        metadata
    }

    // `references/` itself is a symlink to a directory outside the skill.
    // The loader follows such links, so files in the target must resolve to
    // the linking skill.
    #[test]
    fn symlinked_references_root_outside_skill_keeps_attribution() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let skill_dir = tmp.path().join("skill-a");
        let shared = tmp.path().join("shared");
        fs::create_dir_all(&skill_dir).expect("mkdirs");
        fs::create_dir_all(&shared).expect("mkdirs");
        fs::write(skill_dir.join("SKILL.md"), "---\nname: skill-a\n---\n").expect("write");
        fs::write(shared.join("guide.md"), "guide").expect("write");
        symlink(&shared, skill_dir.join("references")).expect("symlink");

        let outcome = outcome_for(vec![skill("skill-a", &skill_dir)]);

        assert_eq!(
            cat(&outcome, &shared.join("guide.md")),
            Some("skill-a".to_string())
        );
    }

    // A symlink inside `references/` pointing at another skill's file keeps
    // the old attribution: the resolved target belongs to the linking skill.
    #[test]
    fn symlink_inside_references_to_other_skill_keeps_attribution() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let skill_a = tmp.path().join("skill-a");
        let skill_b = tmp.path().join("skill-b");
        fs::create_dir_all(skill_a.join("references")).expect("mkdirs");
        fs::create_dir_all(&skill_b).expect("mkdirs");
        fs::write(skill_a.join("SKILL.md"), "---\nname: skill-a\n---\n").expect("write");
        fs::write(skill_b.join("SKILL.md"), "---\nname: skill-b\n---\n").expect("write");
        fs::write(skill_b.join("guide.md"), "guide").expect("write");
        symlink(
            skill_b.join("guide.md"),
            skill_a.join("references").join("linked.md"),
        )
        .expect("symlink");

        let outcome = outcome_for(vec![skill("skill-a", &skill_a), skill("skill-b", &skill_b)]);

        // Old implementation keyed the resolved target under skill-a, and
        // skill-b's own reference tree does not contain it.
        assert_eq!(
            cat(&outcome, &skill_b.join("guide.md")),
            Some("skill-a".to_string())
        );
    }

    // The normal case must not enumerate the reference tree at all.
    #[test]
    fn regular_references_tree_is_not_enumerated() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let skill_dir = tmp.path().join("skill-a");
        let references = skill_dir.join("references");
        fs::create_dir_all(references.join("deep")).expect("mkdirs");
        fs::write(skill_dir.join("SKILL.md"), "---\nname: skill-a\n---\n").expect("write");
        fs::write(references.join("guide.md"), "guide").expect("write");
        fs::write(references.join("deep").join("more.md"), "more").expect("write");

        let before = reference_enumeration_calls();
        let outcome = outcome_for(vec![skill("skill-a", &skill_dir)]);
        let after = reference_enumeration_calls();

        assert_eq!(
            after, before,
            "a regular references tree must not be enumerated"
        );
        assert_eq!(
            cat(&outcome, &references.join("deep").join("more.md")),
            Some("skill-a".to_string())
        );
    }

    // Documented boundary: a symlink nested below the top level of a regular
    // `references/` tree is not detected, so its outside target is not
    // indexed. Detecting it would require recursing every reference tree on
    // every cold load. This test pins the boundary so a future change is a
    // deliberate decision, not an accident.
    #[test]
    fn nested_symlink_below_top_level_is_documented_boundary() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let skill_dir = tmp.path().join("skill-a");
        let outside = tmp.path().join("outside");
        let nested = skill_dir.join("references").join("sub");
        fs::create_dir_all(&nested).expect("mkdirs");
        fs::create_dir_all(&outside).expect("mkdirs");
        fs::write(skill_dir.join("SKILL.md"), "---\nname: skill-a\n---\n").expect("write");
        fs::write(outside.join("guide.md"), "guide").expect("write");
        symlink(&outside.join("guide.md"), nested.join("link.md")).expect("symlink");

        let outcome = outcome_for(vec![skill("skill-a", &skill_dir)]);

        assert_eq!(
            cat(&outcome, &outside.join("guide.md")),
            None,
            "nested escaping symlinks are a documented, accepted boundary"
        );
    }

    // A symlink cycle under `references/` must terminate instead of
    // overflowing the stack while loading.
    #[test]
    fn reference_symlink_cycle_terminates() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let skill_dir = tmp.path().join("skill-a");
        let references = skill_dir.join("references");
        fs::create_dir_all(&references).expect("mkdirs");
        fs::write(skill_dir.join("SKILL.md"), "---\nname: skill-a\n---\n").expect("write");
        symlink(&references, references.join("loop")).expect("symlink");

        let outcome = outcome_for(vec![skill("skill-a", &skill_dir)]);

        // The only assertion that matters: building the index returned.
        assert_eq!(
            cat(&outcome, &references.join("loop").join("loop")),
            Some("skill-a".to_string())
        );
    }

    // Old enumeration ran in skill order and let later skills overwrite
    // earlier keys. A target reached from an earlier skill's escaping symlink
    // but living inside a later skill's reference tree belongs to the later
    // skill.
    #[test]
    fn escaping_target_inside_later_skill_references_is_overwritten() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let skill_a = tmp.path().join("skill-a");
        let skill_b = tmp.path().join("skill-b");
        let b_refs = skill_b.join("references");
        fs::create_dir_all(skill_a.join("references")).expect("mkdirs");
        fs::create_dir_all(&b_refs).expect("mkdirs");
        fs::write(skill_a.join("SKILL.md"), "---\nname: skill-a\n---\n").expect("write");
        fs::write(skill_b.join("SKILL.md"), "---\nname: skill-b\n---\n").expect("write");
        fs::write(b_refs.join("guide.md"), "guide").expect("write");
        symlink(&b_refs, skill_a.join("references").join("to-b")).expect("symlink");

        let outcome = outcome_for(vec![skill("skill-a", &skill_a), skill("skill-b", &skill_b)]);

        assert_eq!(
            cat(&outcome, &b_refs.join("guide.md")),
            Some("skill-b".to_string()),
            "the later skill's own reference tree wins, matching the old overwrite order"
        );
    }

    // `references` is a symlink to a file: it is not a directory, so it must
    // not capture an unrelated target.
    #[test]
    fn references_symlink_to_file_does_not_capture_target() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let skill_a = tmp.path().join("skill-a");
        let skill_b = tmp.path().join("skill-b");
        fs::create_dir_all(&skill_a).expect("mkdirs");
        fs::create_dir_all(&skill_b).expect("mkdirs");
        fs::write(skill_a.join("SKILL.md"), "---\nname: skill-a\n---\n").expect("write");
        fs::write(skill_b.join("SKILL.md"), "---\nname: skill-b\n---\n").expect("write");
        fs::write(skill_b.join("guide.md"), "guide").expect("write");
        symlink(skill_b.join("guide.md"), skill_a.join("references")).expect("symlink");

        let outcome = outcome_for(vec![skill("skill-a", &skill_a), skill("skill-b", &skill_b)]);

        assert_eq!(
            cat(&outcome, &skill_b.join("guide.md")),
            Some("skill-b".to_string())
        );
    }
}
