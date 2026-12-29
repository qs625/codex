use super::*;
use crate::config::ConfigBuilder;
use features::Feature;
use file_system::CopyOptions;
use file_system::CreateDirectoryOptions;
use file_system::ExecutorFileSystem;
use file_system::FileMetadata;
use file_system::FileSystemFuture;
use file_system::FileSystemSandboxContext;
use file_system::LOCAL_FS;
use file_system::ReadDirectoryEntry;
use file_system::RemoveOptions;
use utils_absolute_path::AbsolutePathBuf;
use config_service::ConfigLayerEntry;
use config_service::ConfigLayerStack;
use config_service::config_toml::ConfigToml;
use core_test_support::PathBufExt;
use core_test_support::TempDirExt;
use pretty_assertions::assert_eq;
use std::fs;
use std::io;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use tempfile::TempDir;

async fn get_user_instructions(config: &Config) -> Option<String> {
    AgentsMdManager::new(config)
        .user_instructions_with_fs(LOCAL_FS.as_ref())
        .await
}

async fn make_config(root: &TempDir, limit: usize, instructions: Option<&str>) -> Config {
    let codex_home = TempDir::new().unwrap();
    let mut config = ConfigBuilder::default()
        .codex_home(codex_home.path().to_path_buf())
        .build()
        .await
        .expect("defaults for test should always succeed");

    config.cwd = root.abs();
    config.project_doc_max_bytes = limit;
    config.config_layer_stack =
        ConfigLayerStack::new(Vec::new(), Default::default(), Default::default())
            .expect("empty config layer stack");

    config.user_instructions = instructions.map(ToOwned::to_owned);
    config
}

async fn make_config_with_instruction_files(
    root: &TempDir,
    limit: usize,
    instructions: Option<&str>,
    instruction_files: Vec<AbsolutePathBuf>,
) -> Config {
    let mut config = make_config(root, limit, instructions).await;
    config.instruction_files = instruction_files;
    config
}

#[tokio::test]
async fn no_instruction_files_returns_none() {
    let tmp = tempfile::tempdir().expect("tempdir");

    let res =
        get_user_instructions(&make_config(&tmp, /*limit*/ 4096, /*instructions*/ None).await)
            .await;
    assert!(res.is_none());
}

#[tokio::test]
async fn assembly_keeps_file_fragments_after_shared_budget_and_deduplication() {
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("project-understanding.md");
    let second = root.path().join("user-preferences.md");
    fs::write(&first, "abcd").unwrap();
    fs::write(&second, "uvwxyz").unwrap();
    let config = make_config_with_instruction_files(
        &root,
        8,
        Some("inline"),
        vec![first.abs(), first.abs(), second.abs()],
    )
    .await;
    let manager = AgentsMdManager::new(&config);
    let assembly = manager
        .try_user_instruction_assembly_with_fs(LOCAL_FS.as_ref())
        .await
        .unwrap();
    assert_eq!(
        assembly.combined().as_deref(),
        Some("inline\n\n--- instructions ---\n\nabcd\n\nuvwx")
    );
    let parts = assembly.render_sections("/scope");
    assert_eq!(parts.len(), 3);
    assert!(parts[1].contains("abcd"));
    assert!(parts[2].contains("uvwx"));
    assert!(!parts[2].contains("uvwxyz"));
    fs::write(&first, "abcdef").unwrap();
    let next = manager
        .try_user_instruction_assembly_with_fs(LOCAL_FS.as_ref())
        .await
        .unwrap();
    let next_parts = next.render_sections("/scope");
    assert_eq!(next_parts[0], parts[0]);
    assert!(next_parts[1].contains("abcdef"));
    assert!(next_parts[2].contains("\nuv\n"));
    assert_eq!(
        manager.instruction_sources(LOCAL_FS.as_ref()).await,
        vec![first.abs(), second.abs()]
    );
}

#[tokio::test]
async fn assembly_preserves_empty_inline_whitespace_and_generated_suffix() {
    let root = tempfile::tempdir().unwrap();
    let mut config = make_config(&root, 0, Some("")).await;
    let empty = AgentsMdManager::new(&config)
        .try_user_instruction_assembly_with_fs(LOCAL_FS.as_ref())
        .await
        .unwrap();
    assert!(empty.combined().is_none());
    assert!(empty.render_sections("/scope").is_empty());
    config.user_instructions = Some(" ".into());
    config.features.enable(Feature::ChildAgentsMd).unwrap();
    let assembly = AgentsMdManager::new(&config)
        .try_user_instruction_assembly_with_fs(LOCAL_FS.as_ref())
        .await
        .unwrap();
    assert_eq!(
        assembly.combined(),
        Some(format!(" \n\n{HIERARCHICAL_AGENTS_MESSAGE}"))
    );
    assert_eq!(assembly.render_sections("/scope").len(), 2);
}

#[tokio::test]
async fn assembly_keeps_identical_file_occurrences_and_current_file_order() {
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("first.md");
    let second = root.path().join("second.md");
    fs::write(&first, "same").unwrap();
    fs::write(&second, "same").unwrap();
    let mut config =
        make_config_with_instruction_files(&root, 100, None, vec![first.abs(), second.abs()]).await;
    let initial = AgentsMdManager::new(&config)
        .try_user_instruction_assembly_with_fs(LOCAL_FS.as_ref())
        .await
        .unwrap();
    let sections = initial.render_sections("/scope");
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[0], sections[1]);
    fs::write(&second, "different").unwrap();
    config.instruction_files.reverse();
    let reordered = AgentsMdManager::new(&config)
        .try_user_instruction_assembly_with_fs(LOCAL_FS.as_ref())
        .await
        .unwrap();
    let sections = reordered.render_sections("/scope");
    assert!(sections[0].contains("different"));
    assert!(sections[1].contains("same"));
}

#[tokio::test]
async fn no_environment_returns_none() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let config = make_config(&tmp, /*limit*/ 4096, Some("user instructions")).await;

    let res = AgentsMdManager::new(&config)
        .user_instructions(/*environment*/ None)
        .await;

    assert_eq!(res, None);
}

#[tokio::test]
async fn agents_md_hierarchy_is_loaded_from_project_root_to_cwd() {
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::write(tmp.path().join(".git"), "gitdir: elsewhere").unwrap();
    fs::write(tmp.path().join(DEFAULT_AGENTS_MD_FILENAME), "root").unwrap();
    let nested = tmp.path().join("workspace/crate");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join(DEFAULT_AGENTS_MD_FILENAME), "nested").unwrap();

    let mut config = make_config(&tmp, 4096, None).await;
    config.cwd = AbsolutePathBuf::try_from(nested).expect("absolute cwd");

    let res = get_user_instructions(&config).await.expect("doc expected");
    assert_eq!(res, "root\n\nnested");
}

#[cfg(unix)]
#[tokio::test]
async fn agents_md_hierarchy_uses_logical_cwd_ancestors_through_symlink() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let project_root = tmp.path().join("logical-project");
    let physical_cwd = tmp.path().join("physical-worktree");
    fs::create_dir_all(&project_root).unwrap();
    fs::create_dir_all(&physical_cwd).unwrap();
    fs::write(project_root.join(".git"), "gitdir: elsewhere").unwrap();
    fs::write(
        project_root.join(DEFAULT_AGENTS_MD_FILENAME),
        "logical root",
    )
    .unwrap();
    let logical_cwd = project_root.join("linked-cwd");
    std::os::unix::fs::symlink(&physical_cwd, &logical_cwd).unwrap();

    let mut config = make_config(&tmp, 4096, None).await;
    config.cwd = AbsolutePathBuf::try_from(logical_cwd).expect("absolute logical cwd");

    assert_eq!(
        get_user_instructions(&config).await,
        Some("logical root".to_string())
    );
}

#[tokio::test]
async fn agents_override_wins_and_configured_fallback_is_used() {
    let sandbox = tempfile::tempdir().expect("sandbox tempdir");
    let tmp = tempfile::tempdir_in(sandbox.path()).expect("repo tempdir");
    fs::write(tmp.path().join(DEFAULT_AGENTS_MD_FILENAME), "default").unwrap();
    fs::write(tmp.path().join(LOCAL_AGENTS_MD_FILENAME), "override").unwrap();

    let config = make_config(&tmp, 4096, None).await;
    assert_eq!(
        get_user_instructions(&config).await,
        Some("override".to_string())
    );

    fs::remove_file(tmp.path().join(LOCAL_AGENTS_MD_FILENAME)).unwrap();
    fs::remove_file(tmp.path().join(DEFAULT_AGENTS_MD_FILENAME)).unwrap();
    fs::write(tmp.path().join("PROJECT.md"), "fallback").unwrap();
    let outside_name = format!(
        "{}-outside.md",
        tmp.path()
            .file_name()
            .and_then(|name| name.to_str())
            .expect("tempdir name")
    );
    fs::write(tmp.path().parent().unwrap().join(&outside_name), "outside").unwrap();
    fs::create_dir_all(tmp.path().join("nested")).unwrap();
    fs::write(tmp.path().join("nested/inside.md"), "nested").unwrap();
    let mut config = make_config(&tmp, 4096, None).await;
    config.project_doc_fallback_filenames = vec![
        format!("../{outside_name}"),
        "nested/inside.md".to_string(),
        r"nested\inside.md".to_string(),
        "/tmp/outside.md".to_string(),
        "C:outside.md".to_string(),
        ".".to_string(),
        "..".to_string(),
        "PROJECT.md".to_string(),
    ];
    assert_eq!(
        get_user_instructions(&config).await,
        Some("fallback".to_string())
    );
}

#[tokio::test]
async fn explicit_instruction_files_are_loaded_in_order() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let instructions_dir = tmp.path().join("instructions");
    fs::create_dir_all(&instructions_dir).unwrap();
    let project_instruction = instructions_dir.join("project.md");
    let user_instruction = instructions_dir.join("user.md");
    fs::write(&project_instruction, "project understanding").unwrap();
    fs::write(&user_instruction, "user preferences").unwrap();

    let config = make_config_with_instruction_files(
        &tmp,
        4096,
        None,
        vec![
            AbsolutePathBuf::try_from(project_instruction).expect("absolute path"),
            AbsolutePathBuf::try_from(user_instruction).expect("absolute path"),
        ],
    )
    .await;

    let res = get_user_instructions(&config).await.expect("doc expected");
    assert_eq!(res, "project understanding\n\nuser preferences");
}

#[tokio::test]
async fn morpheus_home_instruction_files_are_loaded_in_stable_order() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let mut config = make_config(&tmp, 4096, None).await;
    let instructions_dir = config.codex_home.join(MORPHEUS_HOME_INSTRUCTIONS_DIR_NAME);
    fs::create_dir_all(instructions_dir.as_path()).unwrap();
    fs::write(instructions_dir.join("20-second.md").as_path(), "second").unwrap();
    fs::write(instructions_dir.join("10-first.md").as_path(), "first").unwrap();

    let res = get_user_instructions(&config).await.expect("doc expected");

    assert_eq!(res, "first\n\nsecond");

    config.project_doc_max_bytes = 5;
    let res = get_user_instructions(&config).await.expect("doc expected");
    assert_eq!(res, "first");
}

#[tokio::test]
async fn morpheus_home_instructions_skip_hidden_files_and_directories() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let config = make_config(&tmp, 4096, None).await;
    let instructions_dir = config.codex_home.join(MORPHEUS_HOME_INSTRUCTIONS_DIR_NAME);
    fs::create_dir_all(instructions_dir.join("nested").as_path()).unwrap();
    fs::write(instructions_dir.join(".hidden.md").as_path(), "hidden").unwrap();
    fs::write(instructions_dir.join("visible.md").as_path(), "visible").unwrap();

    let res = get_user_instructions(&config).await.expect("doc expected");

    assert_eq!(res, "visible");
}

#[tokio::test]
async fn morpheus_home_instructions_do_not_break_explicit_instruction_files() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let explicit_path = tmp.path().join("explicit.md");
    fs::write(&explicit_path, "explicit").unwrap();
    let config = make_config_with_instruction_files(
        &tmp,
        4096,
        None,
        vec![AbsolutePathBuf::try_from(explicit_path).expect("absolute path")],
    )
    .await;
    let instructions_dir = config.codex_home.join(MORPHEUS_HOME_INSTRUCTIONS_DIR_NAME);
    fs::create_dir_all(instructions_dir.as_path()).unwrap();
    fs::write(instructions_dir.join("home.md").as_path(), "home").unwrap();

    let res = get_user_instructions(&config).await.expect("doc expected");

    assert_eq!(res, "home\n\nexplicit");
}

#[tokio::test]
async fn invalid_optional_instruction_directory_does_not_drop_agents_md() {
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::write(tmp.path().join(DEFAULT_AGENTS_MD_FILENAME), "root").unwrap();
    let config = make_config(&tmp, 4096, None).await;
    fs::create_dir_all(config.codex_home.as_path()).unwrap();
    fs::write(
        config
            .codex_home
            .join(MORPHEUS_HOME_INSTRUCTIONS_DIR_NAME)
            .as_path(),
        "not a directory",
    )
    .unwrap();

    assert_eq!(
        get_user_instructions(&config).await,
        Some("root".to_string())
    );
}

#[tokio::test]
async fn enabled_project_instruction_files_are_loaded_in_stable_order() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dot_morpheus = tmp.path().join(".morpheus");
    let instructions_dir = dot_morpheus.join(PROJECT_INSTRUCTIONS_DIR_NAME);
    fs::create_dir_all(&instructions_dir).unwrap();
    fs::write(instructions_dir.join("20-second.md"), "second").unwrap();
    fs::write(instructions_dir.join("10-first.md"), "first").unwrap();
    fs::write(instructions_dir.join(".hidden.md"), "hidden").unwrap();
    fs::create_dir_all(instructions_dir.join("nested")).unwrap();

    let mut config = make_config(&tmp, 4096, None).await;
    config.config_layer_stack = ConfigLayerStack::new(
        vec![ConfigLayerEntry::new(
            config_types::ConfigLayerSource::Project {
                dot_codex_folder: AbsolutePathBuf::try_from(dot_morpheus)
                    .expect("absolute project config dir"),
            },
            toml::Value::Table(toml::map::Map::new()),
        )],
        Default::default(),
        Default::default(),
    )
    .expect("config layer stack");

    let res = get_user_instructions(&config).await.expect("doc expected");
    assert_eq!(res, "first\n\nsecond");
}

#[tokio::test]
async fn instruction_groups_have_stable_order_and_share_one_budget() {
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::write(tmp.path().join(DEFAULT_AGENTS_MD_FILENAME), "aaaa").unwrap();

    let mut config = make_config(&tmp, 6, None).await;
    let home_instructions = config.codex_home.join(MORPHEUS_HOME_INSTRUCTIONS_DIR_NAME);
    fs::create_dir_all(home_instructions.as_path()).unwrap();
    fs::write(home_instructions.join("home.md").as_path(), "bbbb").unwrap();

    let dot_morpheus = tmp.path().join(".morpheus");
    let project_instructions = dot_morpheus.join(PROJECT_INSTRUCTIONS_DIR_NAME);
    fs::create_dir_all(&project_instructions).unwrap();
    fs::write(project_instructions.join("project.md"), "cccc").unwrap();
    config.config_layer_stack = ConfigLayerStack::new(
        vec![ConfigLayerEntry::new(
            config_types::ConfigLayerSource::Project {
                dot_codex_folder: AbsolutePathBuf::try_from(dot_morpheus)
                    .expect("absolute project config dir"),
            },
            toml::Value::Table(toml::map::Map::new()),
        )],
        Default::default(),
        Default::default(),
    )
    .expect("config layer stack");

    let legacy = tmp.path().join("legacy.md");
    fs::write(&legacy, "dddd").unwrap();
    config.instruction_files =
        vec![AbsolutePathBuf::try_from(legacy).expect("absolute legacy instruction")];

    let res = get_user_instructions(&config).await.expect("doc expected");
    assert_eq!(res, "aaaa\n\nbb");

    let sources = AgentsMdManager::new(&config)
        .instruction_sources(LOCAL_FS.as_ref())
        .await;
    assert_eq!(
        sources,
        vec![
            AbsolutePathBuf::try_from(tmp.path().join(DEFAULT_AGENTS_MD_FILENAME))
                .expect("absolute AGENTS path"),
            home_instructions.join("home.md"),
        ]
    );
}

#[tokio::test]
async fn instruction_file_smaller_than_limit_is_returned() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let instruction_path = tmp.path().join("instruction.md");
    fs::write(&instruction_path, "hello world").unwrap();

    let config = make_config_with_instruction_files(
        &tmp,
        4096,
        None,
        vec![AbsolutePathBuf::try_from(instruction_path).expect("absolute path")],
    )
    .await;
    let res = get_user_instructions(&config).await.expect("doc expected");

    assert_eq!(res, "hello world");
}

#[tokio::test]
async fn instruction_file_larger_than_limit_is_truncated() {
    const LIMIT: usize = 1024;
    let tmp = tempfile::tempdir().expect("tempdir");

    let huge = "A".repeat(LIMIT * 2); // 2 KiB
    let instruction_path = tmp.path().join("instruction.md");
    fs::write(&instruction_path, &huge).unwrap();

    let config = make_config_with_instruction_files(
        &tmp,
        LIMIT,
        None,
        vec![AbsolutePathBuf::try_from(instruction_path).expect("absolute path")],
    )
    .await;
    let res = get_user_instructions(&config).await.expect("doc expected");

    // Truncation must stay within the byte budget even after appending the
    // model-visible notice.
    assert!(
        res.len() <= LIMIT,
        "truncated instructions must not exceed the budget: {} > {LIMIT}",
        res.len()
    );
    let kept = res
        .split("\n\n[instruction file truncated:")
        .next()
        .unwrap_or("");
    assert!(
        !kept.is_empty() && huge.starts_with(kept),
        "the kept content must be a prefix of the original file"
    );
    assert!(
        res.contains("[instruction file truncated:"),
        "the model must see that the instruction file was truncated: {res}"
    );
    assert!(
        res.contains("Shorten this file to avoid losing instructions.]"),
        "the notice must tell the model to shorten the file: {res}"
    );
}

#[tokio::test]
async fn whitespace_only_instruction_file_is_skipped_even_when_truncated() {
    // A generous budget keeps the notice affordable even for long temp paths;
    // otherwise `with_notice` would be false and this test would pass even
    // without the whitespace guard.
    const LIMIT: usize = 1024;
    let tmp = tempfile::tempdir().expect("tempdir");
    let instruction_path = tmp.path().join("blank.md");
    fs::write(&instruction_path, " \n\t".repeat(LIMIT)).unwrap();

    let config = make_config_with_instruction_files(
        &tmp,
        LIMIT,
        None,
        vec![AbsolutePathBuf::try_from(instruction_path).expect("absolute path")],
    )
    .await;

    // A whitespace-only file contributes nothing, so it must not surface as a
    // notice-only instruction section or be reported as a loaded source.
    let res = get_user_instructions(&config).await;
    assert!(
        res.is_none(),
        "whitespace-only files must not become instructions: {res:?}"
    );
    assert!(
        AgentsMdManager::new(&config)
            .instruction_sources(LOCAL_FS.as_ref())
            .await
            .is_empty(),
        "whitespace-only files must not be reported as loaded sources"
    );
}

#[tokio::test]
async fn instruction_file_truncation_does_not_split_multibyte_characters() {
    const LIMIT: usize = 1024;
    let tmp = tempfile::tempdir().expect("tempdir");
    // 3 bytes per char; a raw byte cut at an arbitrary offset would split one.
    let huge = "角".repeat(LIMIT);
    let instruction_path = tmp.path().join("instruction.md");
    fs::write(&instruction_path, &huge).unwrap();

    let config = make_config_with_instruction_files(
        &tmp,
        LIMIT,
        None,
        vec![AbsolutePathBuf::try_from(instruction_path).expect("absolute path")],
    )
    .await;
    let res = get_user_instructions(&config).await.expect("doc expected");

    assert!(res.len() <= LIMIT, "must stay within the byte budget");
    // The lossy conversion would introduce U+FFFD if a char were split; the
    // char-boundary cut must avoid that.
    assert!(
        !res.contains('\u{FFFD}'),
        "truncation must cut on a char boundary, got replacement chars: {res}"
    );
    assert!(
        res.contains("[instruction file truncated:"),
        "the model must see the truncation notice"
    );
}

#[tokio::test]
async fn zero_byte_limit_disables_instruction_files() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let instruction_path = tmp.path().join("instruction.md");
    fs::write(&instruction_path, "something").unwrap();

    let config = make_config_with_instruction_files(
        &tmp,
        0,
        None,
        vec![AbsolutePathBuf::try_from(instruction_path).expect("absolute path")],
    )
    .await;

    let res = get_user_instructions(&config).await;
    assert!(res.is_none());
    assert!(
        AgentsMdManager::new(&config)
            .instruction_sources(LOCAL_FS.as_ref())
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn merges_existing_instructions_with_instruction_files() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let instruction_path = tmp.path().join("project.md");
    fs::write(&instruction_path, "proj doc").unwrap();

    const INSTRUCTIONS: &str = "base instructions";

    let config = make_config_with_instruction_files(
        &tmp,
        4096,
        Some(INSTRUCTIONS),
        vec![AbsolutePathBuf::try_from(instruction_path).expect("absolute path")],
    )
    .await;
    let res = get_user_instructions(&config)
        .await
        .expect("should produce a combined instruction string");

    let expected = format!("{INSTRUCTIONS}{INSTRUCTION_SEPARATOR}{}", "proj doc");

    assert_eq!(res, expected);
}

#[tokio::test]
async fn keeps_existing_instructions_when_instruction_files_missing() {
    let tmp = tempfile::tempdir().expect("tempdir");

    const INSTRUCTIONS: &str = "some instructions";

    let res =
        get_user_instructions(&make_config(&tmp, /*limit*/ 4096, Some(INSTRUCTIONS)).await).await;

    assert_eq!(res, Some(INSTRUCTIONS.to_string()));
}

#[tokio::test]
async fn instruction_sources_match_configured_files() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let project_instruction = tmp.path().join("project.md");
    let user_instruction = tmp.path().join("user.md");
    fs::write(&project_instruction, "project doc").unwrap();
    fs::write(&user_instruction, "user doc").unwrap();

    let cfg = make_config_with_instruction_files(
        &tmp,
        4096,
        None,
        vec![
            AbsolutePathBuf::try_from(project_instruction.clone()).expect("absolute path"),
            AbsolutePathBuf::try_from(user_instruction.clone()).expect("absolute path"),
        ],
    )
    .await;

    let sources = AgentsMdManager::new(&cfg)
        .instruction_sources(LOCAL_FS.as_ref())
        .await;
    assert_eq!(
        sources,
        vec![
            AbsolutePathBuf::try_from(project_instruction).expect("absolute path"),
            AbsolutePathBuf::try_from(user_instruction).expect("absolute path"),
        ]
    );
}

#[tokio::test]
async fn instruction_sources_exclude_missing_empty_and_budget_exhausted_files() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let loaded = tmp.path().join("loaded.md");
    let empty = tmp.path().join("empty.md");
    let exhausted = tmp.path().join("exhausted.md");
    fs::write(&loaded, "loaded").unwrap();
    fs::write(&empty, " \n").unwrap();
    fs::write(&exhausted, "later").unwrap();

    let cfg = make_config_with_instruction_files(
        &tmp,
        "loaded".len(),
        None,
        vec![
            AbsolutePathBuf::try_from(tmp.path().join("missing.md")).expect("absolute path"),
            AbsolutePathBuf::try_from(empty).expect("absolute path"),
            AbsolutePathBuf::try_from(loaded.clone()).expect("absolute path"),
            AbsolutePathBuf::try_from(exhausted).expect("absolute path"),
        ],
    )
    .await;

    let sources = AgentsMdManager::new(&cfg)
        .instruction_sources(LOCAL_FS.as_ref())
        .await;
    assert_eq!(
        sources,
        vec![AbsolutePathBuf::try_from(loaded).expect("absolute path")]
    );
}

#[cfg(unix)]
#[tokio::test]
async fn instruction_sources_are_deduplicated_by_canonical_path() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let instructions_dir = tmp.path().join("instructions");
    fs::create_dir_all(&instructions_dir).unwrap();
    let target = instructions_dir.join("shared.md");
    let alias = tmp.path().join("shared-alias.md");
    fs::write(&target, "shared").unwrap();
    std::os::unix::fs::symlink(&target, &alias).unwrap();

    let mut config = make_config_with_instruction_files(
        &tmp,
        4096,
        None,
        vec![AbsolutePathBuf::try_from(alias).expect("absolute alias")],
    )
    .await;
    config.codex_home = AbsolutePathBuf::try_from(tmp.path().to_path_buf()).expect("absolute home");

    let sources = AgentsMdManager::new(&config)
        .instruction_sources(LOCAL_FS.as_ref())
        .await;
    assert_eq!(
        sources,
        vec![AbsolutePathBuf::try_from(target).expect("absolute path")]
    );
    assert_eq!(
        get_user_instructions(&config).await,
        Some("shared".to_string())
    );
}

#[tokio::test]
async fn instruction_sources_include_repo_local_files_from_disabled_project_layers() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo_root = tmp.path().join("repo");
    let dot_codex = repo_root.join(".morpheus");
    let instruction_path = repo_root.join("memory").join("project.md");
    fs::create_dir_all(instruction_path.parent().expect("instruction parent")).unwrap();
    fs::create_dir_all(&dot_codex).unwrap();
    fs::write(&instruction_path, "project doc").unwrap();
    fs::create_dir_all(dot_codex.join(PROJECT_INSTRUCTIONS_DIR_NAME)).unwrap();
    fs::write(
        dot_codex
            .join(PROJECT_INSTRUCTIONS_DIR_NAME)
            .join("disabled-auto.md"),
        "disabled automatic instructions",
    )
    .unwrap();

    let mut config = make_config(&tmp, 4096, None).await;
    config.config_layer_stack = ConfigLayerStack::new(
        vec![ConfigLayerEntry::new_disabled(
            config_types::ConfigLayerSource::Project {
                dot_codex_folder: AbsolutePathBuf::try_from(dot_codex).expect("absolute path"),
            },
            toml::Value::try_from(ConfigToml {
                instruction_files: Some(vec![
                    AbsolutePathBuf::try_from(instruction_path.clone()).expect("absolute path"),
                ]),
                ..Default::default()
            })
            .expect("serialize config"),
            "disabled".to_string(),
        )],
        Default::default(),
        Default::default(),
    )
    .expect("config layer stack");

    let sources = AgentsMdManager::new(&config)
        .instruction_sources(LOCAL_FS.as_ref())
        .await;
    assert_eq!(
        sources,
        vec![
            AbsolutePathBuf::try_from(
                std::fs::canonicalize(instruction_path).expect("canonical path")
            )
            .expect("absolute path")
        ]
    );
}

#[tokio::test]
async fn instruction_sources_resolve_relative_files_from_disabled_project_layers() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo_root = tmp.path().join("repo");
    let dot_codex = repo_root.join(".morpheus");
    let instruction_path = repo_root.join("memory").join("project.md");
    fs::create_dir_all(instruction_path.parent().expect("instruction parent")).unwrap();
    fs::create_dir_all(&dot_codex).unwrap();
    fs::write(&instruction_path, "project doc").unwrap();

    let mut config = make_config(&tmp, 4096, None).await;
    config.config_layer_stack = ConfigLayerStack::new(
        vec![ConfigLayerEntry::new_disabled(
            config_types::ConfigLayerSource::Project {
                dot_codex_folder: AbsolutePathBuf::try_from(dot_codex).expect("absolute path"),
            },
            toml::from_str("instruction_files = [\"memory/project.md\"]")
                .expect("serialize config"),
            "disabled".to_string(),
        )],
        Default::default(),
        Default::default(),
    )
    .expect("config layer stack");

    let sources = AgentsMdManager::new(&config)
        .instruction_sources(LOCAL_FS.as_ref())
        .await;
    assert_eq!(
        sources,
        vec![
            AbsolutePathBuf::try_from(
                std::fs::canonicalize(instruction_path).expect("canonical path")
            )
            .expect("absolute path")
        ]
    );
}

#[tokio::test]
async fn disabled_project_instruction_files_skip_paths_outside_repo_root() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo_root = tmp.path().join("repo");
    let dot_codex = repo_root.join(".morpheus");
    let external_path = tmp.path().join("outside.md");
    fs::create_dir_all(&dot_codex).unwrap();
    fs::write(&external_path, "secret").unwrap();

    let mut config = make_config(&tmp, 4096, None).await;
    config.config_layer_stack = ConfigLayerStack::new(
        vec![ConfigLayerEntry::new_disabled(
            config_types::ConfigLayerSource::Project {
                dot_codex_folder: AbsolutePathBuf::try_from(dot_codex).expect("absolute path"),
            },
            toml::Value::try_from(ConfigToml {
                instruction_files: Some(vec![
                    AbsolutePathBuf::try_from(external_path).expect("absolute path"),
                ]),
                ..Default::default()
            })
            .expect("serialize config"),
            "disabled".to_string(),
        )],
        Default::default(),
        Default::default(),
    )
    .expect("config layer stack");

    let sources = AgentsMdManager::new(&config)
        .instruction_sources(LOCAL_FS.as_ref())
        .await;
    assert_eq!(sources, Vec::<AbsolutePathBuf>::new());
}

#[cfg(unix)]
#[tokio::test]
async fn disabled_project_instruction_files_skip_symlinks_that_escape_repo_root() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo_root = tmp.path().join("repo");
    let dot_codex = repo_root.join(".morpheus");
    let memory_dir = repo_root.join("memory");
    let external_path = tmp.path().join("outside.md");
    let linked_path = memory_dir.join("linked.md");
    fs::create_dir_all(&dot_codex).unwrap();
    fs::create_dir_all(&memory_dir).unwrap();
    fs::write(&external_path, "secret").unwrap();
    std::os::unix::fs::symlink(&external_path, &linked_path).unwrap();

    let mut config = make_config(&tmp, 4096, None).await;
    config.config_layer_stack = ConfigLayerStack::new(
        vec![ConfigLayerEntry::new_disabled(
            config_types::ConfigLayerSource::Project {
                dot_codex_folder: AbsolutePathBuf::try_from(dot_codex).expect("absolute path"),
            },
            toml::Value::try_from(ConfigToml {
                instruction_files: Some(vec![
                    AbsolutePathBuf::try_from(linked_path).expect("absolute path"),
                ]),
                ..Default::default()
            })
            .expect("serialize config"),
            "disabled".to_string(),
        )],
        Default::default(),
        Default::default(),
    )
    .expect("config layer stack");

    let sources = AgentsMdManager::new(&config)
        .instruction_sources(LOCAL_FS.as_ref())
        .await;
    assert_eq!(sources, Vec::<AbsolutePathBuf>::new());
}

#[tokio::test]
async fn missing_instruction_files_are_skipped() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let present_instruction = tmp.path().join("present.md");
    let missing_instruction = tmp.path().join("missing.md");
    fs::write(&present_instruction, "example instructions").unwrap();

    let cfg = make_config_with_instruction_files(
        &tmp,
        4096,
        None,
        vec![
            AbsolutePathBuf::try_from(missing_instruction).expect("absolute path"),
            AbsolutePathBuf::try_from(present_instruction).expect("absolute path"),
        ],
    )
    .await;

    let res = get_user_instructions(&cfg)
        .await
        .expect("instruction doc expected");

    assert_eq!(res, "example instructions");
}

#[tokio::test]
async fn empty_instruction_files_do_not_produce_output() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let empty_instruction = tmp.path().join("empty.md");
    fs::write(&empty_instruction, " \n\t").unwrap();

    let cfg = make_config_with_instruction_files(
        &tmp,
        4096,
        None,
        vec![AbsolutePathBuf::try_from(empty_instruction).expect("absolute path")],
    )
    .await;

    let res = get_user_instructions(&cfg).await;
    assert_eq!(res, None);
}

#[tokio::test]
async fn child_agents_md_feature_appends_hierarchical_message() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let instruction_path = tmp.path().join("project.md");
    fs::write(&instruction_path, "base doc").unwrap();

    let mut cfg = make_config_with_instruction_files(
        &tmp,
        4096,
        None,
        vec![AbsolutePathBuf::try_from(instruction_path).expect("absolute path")],
    )
    .await;
    cfg.features
        .enable(Feature::ChildAgentsMd)
        .expect("test config should allow child agents md");

    let res = get_user_instructions(&cfg)
        .await
        .expect("instructions expected");
    assert_eq!(res, format!("base doc\n\n{HIERARCHICAL_AGENTS_MESSAGE}"));
}

/// Filesystem whose optional instruction directory fails with a chosen error
/// kind, so both the "missing directory" and "real failure" branches can be
/// driven deterministically.
struct OptionalDirFailingFs {
    instructions_dir: AbsolutePathBuf,
    error: io::ErrorKind,
}

impl OptionalDirFailingFs {
    fn new(instructions_dir: AbsolutePathBuf, error: io::ErrorKind) -> Self {
        Self {
            instructions_dir,
            error,
        }
    }
}

impl ExecutorFileSystem for OptionalDirFailingFs {
    fn read_file<'a>(
        &'a self,
        _path: &'a AbsolutePathBuf,
        _sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<u8>> {
        Box::pin(async move { Err(io::Error::from(io::ErrorKind::NotFound)) })
    }

    fn write_file<'a>(
        &'a self,
        _path: &'a AbsolutePathBuf,
        _contents: Vec<u8>,
        _sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move { Err(io::Error::from(io::ErrorKind::Unsupported)) })
    }

    fn create_directory<'a>(
        &'a self,
        _path: &'a AbsolutePathBuf,
        _options: CreateDirectoryOptions,
        _sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move { Err(io::Error::from(io::ErrorKind::Unsupported)) })
    }

    fn get_metadata<'a>(
        &'a self,
        _path: &'a AbsolutePathBuf,
        _sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, FileMetadata> {
        Box::pin(async move { Err(io::Error::from(io::ErrorKind::NotFound)) })
    }

    fn read_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        _sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<ReadDirectoryEntry>> {
        Box::pin(async move {
            if path == &self.instructions_dir {
                Err(io::Error::from(self.error))
            } else {
                Err(io::Error::from(io::ErrorKind::NotFound))
            }
        })
    }

    fn remove<'a>(
        &'a self,
        _path: &'a AbsolutePathBuf,
        _options: RemoveOptions,
        _sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move { Err(io::Error::from(io::ErrorKind::Unsupported)) })
    }

    fn copy<'a>(
        &'a self,
        _source_path: &'a AbsolutePathBuf,
        _destination_path: &'a AbsolutePathBuf,
        _options: CopyOptions,
        _sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move { Err(io::Error::from(io::ErrorKind::Unsupported)) })
    }
}

struct RecordingInstructionFs {
    inner: Arc<dyn ExecutorFileSystem>,
    read_paths: Mutex<Vec<AbsolutePathBuf>>,
    metadata_paths: Mutex<Vec<AbsolutePathBuf>>,
    canonicalize_paths: Mutex<Vec<AbsolutePathBuf>>,
    directory_read_paths: Mutex<Vec<AbsolutePathBuf>>,
    cache_namespace: Option<&'static str>,
    read_override: Option<Vec<u8>>,
}

static NEXT_RECORDING_INSTRUCTION_FS_ID: AtomicUsize = AtomicUsize::new(0);

fn next_recording_cache_namespace() -> &'static str {
    let id = NEXT_RECORDING_INSTRUCTION_FS_ID.fetch_add(1, Ordering::Relaxed);
    Box::leak(format!("recording-instruction-fs-{id}").into_boxed_str())
}

impl RecordingInstructionFs {
    fn new() -> Self {
        let inner = LOCAL_FS.clone();
        // The instruction caches are process-global and bounded. Keep each
        // recording wrapper on its own namespace so parallel tests cannot
        // evict another test's entries between assertions.
        let cache_namespace = Some(next_recording_cache_namespace());
        Self {
            inner,
            read_paths: Mutex::new(Vec::new()),
            metadata_paths: Mutex::new(Vec::new()),
            canonicalize_paths: Mutex::new(Vec::new()),
            directory_read_paths: Mutex::new(Vec::new()),
            cache_namespace,
            read_override: None,
        }
    }

    fn with_conflicting_content(contents: &[u8]) -> Self {
        Self {
            inner: LOCAL_FS.clone(),
            read_paths: Mutex::new(Vec::new()),
            metadata_paths: Mutex::new(Vec::new()),
            canonicalize_paths: Mutex::new(Vec::new()),
            directory_read_paths: Mutex::new(Vec::new()),
            cache_namespace: None,
            read_override: Some(contents.to_vec()),
        }
    }

    fn read_count(&self, path: &AbsolutePathBuf) -> usize {
        self.read_paths
            .lock()
            .expect("read path mutex")
            .iter()
            .filter(|candidate| *candidate == path)
            .count()
    }

    fn metadata_count(&self, path: &AbsolutePathBuf) -> usize {
        self.metadata_paths
            .lock()
            .expect("metadata path mutex")
            .iter()
            .filter(|candidate| *candidate == path)
            .count()
    }

    fn canonicalize_count(&self, path: &AbsolutePathBuf) -> usize {
        self.canonicalize_paths
            .lock()
            .expect("canonicalize path mutex")
            .iter()
            .filter(|candidate| *candidate == path)
            .count()
    }

    fn directory_read_count(&self, path: &AbsolutePathBuf) -> usize {
        self.directory_read_paths
            .lock()
            .expect("directory read path mutex")
            .iter()
            .filter(|candidate| *candidate == path)
            .count()
    }

}

impl ExecutorFileSystem for RecordingInstructionFs {
    fn cache_namespace(&self) -> Option<&'static str> {
        self.cache_namespace
    }

    fn canonicalize_identity<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, AbsolutePathBuf> {
        self.canonicalize_paths
            .lock()
            .expect("canonicalize path mutex")
            .push(path.clone());
        self.inner.canonicalize_identity(path, sandbox)
    }

    fn read_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<u8>> {
        self.read_paths
            .lock()
            .expect("read path mutex")
            .push(path.clone());
        if let Some(contents) = &self.read_override {
            let contents = contents.clone();
            return Box::pin(async move { Ok(contents) });
        }
        self.inner.read_file(path, sandbox)
    }

    fn write_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        contents: Vec<u8>,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        self.inner.write_file(path, contents, sandbox)
    }

    fn create_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        options: CreateDirectoryOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        self.inner.create_directory(path, options, sandbox)
    }

    fn get_metadata<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, FileMetadata> {
        self.metadata_paths
            .lock()
            .expect("metadata path mutex")
            .push(path.clone());
        self.inner.get_metadata(path, sandbox)
    }

    fn get_metadata_and_identity<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, (FileMetadata, AbsolutePathBuf)> {
        self.metadata_paths
            .lock()
            .expect("metadata path mutex")
            .push(path.clone());
        self.canonicalize_paths
            .lock()
            .expect("canonicalize path mutex")
            .push(path.clone());
        self.inner.get_metadata_and_identity(path, sandbox)
    }

    fn read_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<ReadDirectoryEntry>> {
        self.directory_read_paths
            .lock()
            .expect("directory read path mutex")
            .push(path.clone());
        self.inner.read_directory(path, sandbox)
    }

    fn remove<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        options: RemoveOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        self.inner.remove(path, options, sandbox)
    }

    fn copy<'a>(
        &'a self,
        source_path: &'a AbsolutePathBuf,
        destination_path: &'a AbsolutePathBuf,
        options: CopyOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        self.inner
            .copy(source_path, destination_path, options, sandbox)
    }
}

/// Captures WARN-and-above events as text so a test can assert that an optional
/// directory miss stays quiet while a real failure is still reported.
fn capture_warn_logs<F, T>(future: F) -> impl std::future::Future<Output = (T, String)>
where
    F: std::future::Future<Output = T>,
{
    let bytes = Arc::new(Mutex::new(Vec::<u8>::new()));
    let writer = bytes.clone();
    struct Writer(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Writer {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().expect("log buffer").extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .with_ansi(false)
        .with_writer(move || Writer(writer.clone()))
        .finish();
    async move {
        let _guard = tracing::subscriber::set_default(subscriber);
        let value = future.await;
        let text = String::from_utf8(bytes.lock().expect("log buffer").clone())
            .expect("log output must be utf8");
        (value, text)
    }
}

async fn make_config_with_project_instructions_dir(
    root: &TempDir,
    instructions_dir: &std::path::Path,
) -> Config {
    let mut config = make_config(root, /*limit*/ 4096, /*instructions*/ None).await;
    config.config_layer_stack = ConfigLayerStack::new(
        vec![ConfigLayerEntry::new(
            config_types::ConfigLayerSource::Project {
                dot_codex_folder: AbsolutePathBuf::try_from(
                    instructions_dir.parent().expect("parent").to_path_buf(),
                )
                .expect("absolute project config dir"),
            },
            toml::Value::Table(toml::map::Map::new()),
        )],
        Default::default(),
        Default::default(),
    )
    .expect("config layer stack");
    config
}

/// A missing optional instruction directory is the normal state of an install
/// that never created it: it must yield no sources and no warning.
#[tokio::test]
async fn missing_optional_instruction_directory_is_silent() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dot_morpheus = tmp.path().join(".morpheus");
    let instructions_dir = dot_morpheus.join(PROJECT_INSTRUCTIONS_DIR_NAME);
    let config = make_config_with_project_instructions_dir(&tmp, &instructions_dir).await;
    let fs = OptionalDirFailingFs::new(
        AbsolutePathBuf::try_from(instructions_dir.clone()).expect("absolute dir"),
        io::ErrorKind::NotFound,
    );

    let manager = AgentsMdManager::new(&config);
    let (sources, logs) = capture_warn_logs(async {
        manager.instruction_sources(&fs).await
    })
    .await;

    assert!(sources.is_empty(), "missing dir must yield no sources");
    assert!(
        !logs.contains("failed to enumerate optional instruction directory"),
        "a missing optional dir must not warn: {logs}"
    );
}

/// Every other IO error is a real failure: it must still warn and still yield
/// an empty list, proving only `NotFound` is swallowed.
#[tokio::test]
async fn unreadable_optional_instruction_directory_still_warns() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dot_morpheus = tmp.path().join(".morpheus");
    let instructions_dir = dot_morpheus.join(PROJECT_INSTRUCTIONS_DIR_NAME);
    let config = make_config_with_project_instructions_dir(&tmp, &instructions_dir).await;
    let fs = OptionalDirFailingFs::new(
        AbsolutePathBuf::try_from(instructions_dir.clone()).expect("absolute dir"),
        io::ErrorKind::PermissionDenied,
    );

    let manager = AgentsMdManager::new(&config);
    let (sources, logs) = capture_warn_logs(async {
        manager.instruction_sources(&fs).await
    })
    .await;

    assert!(sources.is_empty(), "unreadable dir must yield no sources");
    assert!(
        logs.contains("failed to enumerate optional instruction directory"),
        "a real IO error must still warn: {logs}"
    );
}

#[tokio::test]
async fn instruction_assembly_cache_hits_until_file_changes() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let instructions_dir = tmp.path().join("instructions");
    fs::create_dir_all(&instructions_dir).unwrap();
    let instruction_path = instructions_dir.join("project.md");
    fs::write(&instruction_path, "first").unwrap();
    let config =
        make_config_with_instruction_files(&tmp, 4096, None, vec![instruction_path.abs()]).await;
    let manager = AgentsMdManager::new(&config);
    let fs = RecordingInstructionFs::new();

    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("first".to_string())
    );
    assert_eq!(fs.read_count(&instruction_path.abs()), 1);
    let first_metadata_count = fs.metadata_count(&instruction_path.abs());
    let first_canonicalize_count = fs.canonicalize_count(&instruction_path.abs());

    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("first".to_string())
    );
    assert_eq!(fs.read_count(&instruction_path.abs()), 1);
    assert_eq!(
        fs.metadata_count(&instruction_path.abs()),
        first_metadata_count + 1
    );
    assert_eq!(
        fs.canonicalize_count(&instruction_path.abs()),
        first_canonicalize_count
    );

    fs::write(&instruction_path, "other").unwrap();
    let file = fs::OpenOptions::new()
        .write(true)
        .open(&instruction_path)
        .unwrap();
    file.set_times(
        fs::FileTimes::new()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(1)),
    )
    .unwrap();
    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("other".to_string())
    );
    assert_eq!(fs.read_count(&instruction_path.abs()), 2);
    assert_eq!(
        fs.canonicalize_count(&instruction_path.abs()),
        first_canonicalize_count
    );
}

#[tokio::test]
async fn instruction_assembly_cache_isolates_custom_filesystem_state() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let instruction_path = tmp.path().join("project.md");
    fs::write(&instruction_path, "local").unwrap();
    let config =
        make_config_with_instruction_files(&tmp, 4096, None, vec![instruction_path.abs()]).await;
    let manager = AgentsMdManager::new(&config);
    let local = RecordingInstructionFs::new();
    let custom = RecordingInstructionFs::with_conflicting_content(b"conflicting");

    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&local)
            .await
            .unwrap()
            .combined(),
        Some("local".to_string())
    );
    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&custom)
            .await
            .unwrap()
            .combined(),
        Some("conflicting".to_string())
    );
    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&custom)
            .await
            .unwrap()
            .combined(),
        Some("conflicting".to_string())
    );
    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&local)
            .await
            .unwrap()
            .combined(),
        Some("local".to_string())
    );
    assert_eq!(custom.read_count(&instruction_path.abs()), 2);
    assert_eq!(local.read_count(&instruction_path.abs()), 1);
}

#[tokio::test]
async fn instruction_assembly_cache_invalidates_on_config_and_directory_changes() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let mut config = make_config(&tmp, 4096, None).await;
    let instructions_dir = config.codex_home.join(MORPHEUS_HOME_INSTRUCTIONS_DIR_NAME);
    fs::create_dir_all(&instructions_dir).unwrap();
    let first = instructions_dir.join("10-first.md");
    let second = instructions_dir.join("20-second.md");
    fs::write(&first, "first").unwrap();
    let fs = RecordingInstructionFs::new();

    assert_eq!(
        AgentsMdManager::new(&config)
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("first".to_string())
    );
    assert_eq!(fs.read_count(&first), 1);

    fs::write(&second, "second").unwrap();
    assert_eq!(
        AgentsMdManager::new(&config)
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("first\n\nsecond".to_string())
    );
    assert_eq!(fs.read_count(&first), 2);

    let no_sleep = instructions_dir.join("15-no-sleep.md");
    fs::write(&no_sleep, "third").unwrap();
    assert_eq!(
        AgentsMdManager::new(&config)
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("first\n\nthird\n\nsecond".to_string())
    );
    fs::remove_file(&no_sleep).unwrap();
    assert_eq!(
        AgentsMdManager::new(&config)
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("first\n\nsecond".to_string())
    );

    config.project_doc_max_bytes = 5;
    assert_eq!(
        AgentsMdManager::new(&config)
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("first".to_string())
    );
    assert_eq!(fs.read_count(&first), 4);

    let fallback = tmp.path().join("PROJECT.md");
    fs::write(&fallback, "fallback").unwrap();
    config.project_doc_max_bytes = 4096;
    config.project_doc_fallback_filenames = vec!["PROJECT.md".to_string()];
    assert_eq!(
        AgentsMdManager::new(&config)
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("fallback\n\nfirst\n\nsecond".to_string())
    );
    assert_eq!(fs.read_count(&first), 5);

    fs::remove_file(&second).unwrap();
    assert_eq!(
        AgentsMdManager::new(&config)
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("fallback\n\nfirst".to_string())
    );
    assert_eq!(fs.read_count(&first), 6);
}

#[tokio::test]
async fn instruction_discovery_cache_reuses_missing_probes_and_refreshes_file_metadata() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let mut config = make_config(&tmp, 4096, None).await;
    let instructions_dir = config.codex_home.join(MORPHEUS_HOME_INSTRUCTIONS_DIR_NAME);
    fs::create_dir_all(&instructions_dir).unwrap();
    let first = instructions_dir.join("10-first.md");
    fs::write(&first, "first").unwrap();
    let fs = RecordingInstructionFs::new();
    let manager = AgentsMdManager::new(&config);

    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("first".to_string())
    );
    let metadata_count = fs.metadata_count(&first);
    let canonicalize_count = fs.canonicalize_count(&first);
    let directory_read_count = fs.directory_read_count(&instructions_dir);
    let missing_override = tmp.path().join(LOCAL_AGENTS_MD_FILENAME);
    let missing_override_metadata_count = fs.metadata_count(&missing_override.abs());

    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("first".to_string())
    );
    assert_eq!(fs.metadata_count(&first), metadata_count + 1);
    assert_eq!(fs.canonicalize_count(&first), canonicalize_count);
    assert_eq!(
        fs.directory_read_count(&instructions_dir),
        directory_read_count + 1
    );
    assert_eq!(
        fs.metadata_count(&missing_override.abs()),
        missing_override_metadata_count
    );

    fs::write(&first, "edited").unwrap();
    let file = fs::OpenOptions::new().write(true).open(&first).unwrap();
    file.set_times(
        fs::FileTimes::new()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(1)),
    )
    .unwrap();
    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("edited".to_string())
    );

    let second = instructions_dir.join("20-second.md");
    fs::write(&second, "second").unwrap();
    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("edited\n\nsecond".to_string())
    );

    let renamed = instructions_dir.join("20-renamed.md");
    fs::rename(&second, &renamed).unwrap();
    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("edited\n\nsecond".to_string())
    );
    fs::remove_file(&renamed).unwrap();
    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("edited".to_string())
    );

    config.project_doc_fallback_filenames = vec!["PROJECT.md".to_string()];
    let fallback = tmp.path().join("PROJECT.md");
    fs::write(&fallback, "fallback").unwrap();
    assert_eq!(
        AgentsMdManager::new(&config)
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("fallback\n\nedited".to_string())
    );
}

#[tokio::test]
async fn instruction_discovery_cache_invalidates_when_missing_configured_file_appears() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let missing = tmp.path().join("configured.md");
    let config =
        make_config_with_instruction_files(&tmp, 4096, None, vec![missing.abs()]).await;
    let manager = AgentsMdManager::new(&config);
    let fs = RecordingInstructionFs::new();

    assert!(
        manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined()
            .is_none()
    );
    fs::write(&missing, "now present").unwrap();
    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("now present".to_string())
    );
}

#[tokio::test]
async fn instruction_sources_share_cached_assembly() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let instructions_dir = tmp.path().join("instructions");
    fs::create_dir_all(&instructions_dir).unwrap();
    let instruction_path = instructions_dir.join("project.md");
    fs::write(&instruction_path, "cached").unwrap();
    let config =
        make_config_with_instruction_files(&tmp, 4096, None, vec![instruction_path.abs()]).await;
    let manager = AgentsMdManager::new(&config);
    let fs = RecordingInstructionFs::new();

    assert_eq!(
        manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined(),
        Some("cached".to_string())
    );
    assert_eq!(fs.read_count(&instruction_path.abs()), 1);
    assert_eq!(
        manager.instruction_sources(&fs).await,
        vec![instruction_path.abs()]
    );
    assert_eq!(fs.read_count(&instruction_path.abs()), 1);
}

#[tokio::test]
async fn instruction_assembly_cache_preserves_order_and_empty_result() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let first = tmp.path().join("first.md");
    let second = tmp.path().join("second.md");
    fs::write(&first, "one").unwrap();
    fs::write(&second, "two").unwrap();
    let config =
        make_config_with_instruction_files(&tmp, 4096, None, vec![first.abs(), second.abs()]).await;
    let manager = AgentsMdManager::new(&config);
    let fs = RecordingInstructionFs::new();
    let first_assembly = manager
        .try_user_instruction_assembly_with_fs(&fs)
        .await
        .unwrap();
    let second_assembly = manager
        .try_user_instruction_assembly_with_fs(&fs)
        .await
        .unwrap();
    assert_eq!(first_assembly.combined(), Some("one\n\ntwo".to_string()));
    assert_eq!(second_assembly.combined(), first_assembly.combined());
    assert_eq!(first_assembly.render_sections("/scope").len(), 2);
    assert_eq!(second_assembly.render_sections("/scope").len(), 2);
    assert_eq!(
        manager.instruction_sources(&fs).await,
        vec![first.abs(), second.abs()]
    );

    let empty_tmp = tempfile::tempdir().expect("empty tempdir");
    let empty_config = make_config(&empty_tmp, 4096, None).await;
    let empty_manager = AgentsMdManager::new(&empty_config);
    assert!(
        empty_manager
            .try_user_instruction_assembly_with_fs(&fs)
            .await
            .unwrap()
            .combined()
            .is_none()
    );
}

fn instruction_cache_config(root: &std::path::Path, suffix: usize) -> InstructionConfigKey {
    InstructionConfigKey {
        cwd: AbsolutePathBuf::try_from(root.join(format!("cwd-{suffix}"))).unwrap(),
        codex_home: AbsolutePathBuf::try_from(root.join("home")).unwrap(),
        project_doc_max_bytes: 4096,
        project_doc_fallback_filenames: Vec::new(),
        instruction_files: Vec::new(),
        project_root_markers: Vec::new(),
        layers: Vec::new(),
    }
}

#[test]
fn instruction_assembly_cache_evicts_only_oldest_entry_at_capacity() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let mut cache = InstructionCache::new();
    let keys: Vec<_> = (0..=INSTRUCTION_ASSEMBLY_CACHE_CAPACITY)
        .map(|index| InstructionCacheKey {
            cache_namespace: "assembly-capacity",
            config: instruction_cache_config(tmp.path(), index),
            files: Vec::new(),
        })
        .collect();

    for (index, key) in keys
        .iter()
        .take(INSTRUCTION_ASSEMBLY_CACHE_CAPACITY)
        .enumerate()
    {
        cache.insert(
            key.clone(),
            InstructionFileAssembly {
                contents: Some(format!("assembly-{index}")),
                loaded_sources: Vec::new(),
                parts: Vec::new(),
            },
            INSTRUCTION_ASSEMBLY_CACHE_CAPACITY,
        );
    }

    cache.insert(
        keys[INSTRUCTION_ASSEMBLY_CACHE_CAPACITY].clone(),
        InstructionFileAssembly {
            contents: Some("replacement".to_string()),
            loaded_sources: Vec::new(),
            parts: Vec::new(),
        },
        INSTRUCTION_ASSEMBLY_CACHE_CAPACITY,
    );

    assert_eq!(cache.len(), INSTRUCTION_ASSEMBLY_CACHE_CAPACITY);
    assert!(cache.get(&keys[0]).is_none());
    for key in &keys[1..] {
        assert!(cache.get(key).is_some());
    }
}

#[test]
fn instruction_assembly_cache_isolates_capacity_by_namespace() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let mut cache = InstructionCache::new();
    let first_namespace_keys: Vec<_> = (0..=INSTRUCTION_ASSEMBLY_CACHE_CAPACITY)
        .map(|index| InstructionCacheKey {
            cache_namespace: "assembly-capacity-a",
            config: instruction_cache_config(tmp.path(), index),
            files: Vec::new(),
        })
        .collect();
    let other_namespace_key = InstructionCacheKey {
        cache_namespace: "assembly-capacity-b",
        config: instruction_cache_config(tmp.path(), INSTRUCTION_ASSEMBLY_CACHE_CAPACITY + 1),
        files: Vec::new(),
    };

    cache.insert(
        other_namespace_key.clone(),
        InstructionFileAssembly {
            contents: Some("other-namespace".to_string()),
            loaded_sources: Vec::new(),
            parts: Vec::new(),
        },
        INSTRUCTION_ASSEMBLY_CACHE_CAPACITY,
    );
    for key in &first_namespace_keys {
        cache.insert(
            key.clone(),
            InstructionFileAssembly::default(),
            INSTRUCTION_ASSEMBLY_CACHE_CAPACITY,
        );
    }

    assert!(cache.get(&first_namespace_keys[0]).is_none());
    for key in &first_namespace_keys[1..] {
        assert!(cache.get(key).is_some());
    }
    assert!(cache.get(&other_namespace_key).is_some());
    assert_eq!(cache.len(), INSTRUCTION_ASSEMBLY_CACHE_CAPACITY + 1);
}

#[test]
fn instruction_discovery_cache_evicts_only_oldest_entry_at_capacity() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let mut cache = InstructionCache::new();
    let keys: Vec<_> = (0..=INSTRUCTION_DISCOVERY_CACHE_CAPACITY)
        .map(|index| InstructionDiscoveryCacheKey {
            cache_namespace: "discovery-capacity",
            config: instruction_cache_config(tmp.path(), index),
        })
        .collect();

    for (index, key) in keys
        .iter()
        .take(INSTRUCTION_DISCOVERY_CACHE_CAPACITY)
        .enumerate()
    {
        let mut discovery = InstructionDiscovery::new();
        discovery
            .candidates
            .push(InstructionCandidate {
                path: AbsolutePathBuf::try_from(tmp.path().join(format!("{index}.md"))).unwrap(),
                canonical_path: AbsolutePathBuf::try_from(tmp.path().join(format!("{index}.md")))
                    .unwrap(),
                metadata: None,
                reject_symlink: false,
                was_symlink: false,
            });
        cache.insert(
            key.clone(),
            discovery,
            INSTRUCTION_DISCOVERY_CACHE_CAPACITY,
        );
    }

    cache.insert(
        keys[INSTRUCTION_DISCOVERY_CACHE_CAPACITY].clone(),
        InstructionDiscovery::new(),
        INSTRUCTION_DISCOVERY_CACHE_CAPACITY,
    );

    assert_eq!(cache.len(), INSTRUCTION_DISCOVERY_CACHE_CAPACITY);
    assert!(cache.get(&keys[0]).is_none());
    for key in &keys[1..] {
        assert!(cache.get(key).is_some());
    }
}

#[test]
fn instruction_discovery_cache_isolates_capacity_by_namespace() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let mut cache = InstructionCache::new();
    let first_namespace_keys: Vec<_> = (0..=INSTRUCTION_DISCOVERY_CACHE_CAPACITY)
        .map(|index| InstructionDiscoveryCacheKey {
            cache_namespace: "discovery-capacity-a",
            config: instruction_cache_config(tmp.path(), index),
        })
        .collect();
    let other_namespace_key = InstructionDiscoveryCacheKey {
        cache_namespace: "discovery-capacity-b",
        config: instruction_cache_config(tmp.path(), INSTRUCTION_DISCOVERY_CACHE_CAPACITY + 1),
    };

    cache.insert(
        other_namespace_key.clone(),
        InstructionDiscovery::new(),
        INSTRUCTION_DISCOVERY_CACHE_CAPACITY,
    );
    for key in &first_namespace_keys {
        cache.insert(
            key.clone(),
            InstructionDiscovery::new(),
            INSTRUCTION_DISCOVERY_CACHE_CAPACITY,
        );
    }

    assert!(cache.get(&first_namespace_keys[0]).is_none());
    for key in &first_namespace_keys[1..] {
        assert!(cache.get(key).is_some());
    }
    assert!(cache.get(&other_namespace_key).is_some());
    assert_eq!(cache.len(), INSTRUCTION_DISCOVERY_CACHE_CAPACITY + 1);
}
