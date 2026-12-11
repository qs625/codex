use super::*;

#[path = "manager_tests/single_flight.rs"]
mod single_flight;

#[path = "manager_tests/cold_load_bench.rs"]
mod cold_load_bench;

use crate::SkillMetadata;
use crate::config_rules::resolve_disabled_skill_paths;
use crate::config_rules::skill_config_rules_from_stack;
use config_service::CONFIG_TOML_FILE;
use config_service::ConfigLayerEntry;
use config_service::ConfigLayerStack;
use config_service::ConfigRequirementsToml;
use config_service::skill_config_layer_stack_from_config_layer_stack;
use config_types::ConfigLayerSource;
use file_system::LOCAL_FS;
use utils_absolute_path::AbsolutePathBuf;
use utils_absolute_path::test_support::PathBufExt;
use utils_absolute_path::test_support::PathExt;
use plugin_service_api::PluginSkillRoot;
use pretty_assertions::assert_eq;
use skill_service_api::SkillConfigLayerStack;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::TempDir;

fn skill_stack(config_layer_stack: &ConfigLayerStack) -> SkillConfigLayerStack {
    skill_config_layer_stack_from_config_layer_stack(config_layer_stack)
}

fn bundled_skills_enabled_from_config_stack(config_layer_stack: &ConfigLayerStack) -> bool {
    bundled_skills_enabled_from_stack(&skill_stack(config_layer_stack))
}

fn write_user_skill(codex_home: &TempDir, dir: &str, name: &str, description: &str) {
    let skill_dir = codex_home.path().join("skills").join(dir);
    fs::create_dir_all(&skill_dir).unwrap();
    let content = format!("---\nname: {name}\ndescription: {description}\n---\n\n# Body\n");
    fs::write(skill_dir.join("SKILL.md"), content).unwrap();
}

/// Writes a repo-scoped skill under `cwd/.agents/skills/<name>` and returns
/// that skill's root directory. Two projects with different `cwd`s therefore
/// produce different cache keys, matching how real projects differ.
fn write_repo_skill(cwd: &TempDir, name: &str) -> PathBuf {
    let root = cwd.path().join(".agents").join("skills");
    let skill_dir = root.join(name);
    fs::create_dir_all(&skill_dir).unwrap();
    let content = format!("---\nname: {name}\ndescription: from repo\n---\n\n# Body\n");
    fs::write(skill_dir.join("SKILL.md"), content).unwrap();
    root
}

fn write_plugin_skill(
    codex_home: &TempDir,
    marketplace: &str,
    plugin_name: &str,
    dir: &str,
    name: &str,
    description: &str,
) -> PathBuf {
    let plugin_root = codex_home
        .path()
        .join("plugins/cache")
        .join(marketplace)
        .join(plugin_name)
        .join("local");
    let skill_dir = plugin_root.join("skills").join(dir);
    fs::create_dir_all(plugin_root.join(".codex-plugin")).unwrap();
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        plugin_root.join(".codex-plugin/plugin.json"),
        format!(r#"{{"name":"{plugin_name}"}}"#),
    )
    .unwrap();
    let content = format!("---\nname: {name}\ndescription: {description}\n---\n\n# Body\n");
    let skill_path = skill_dir.join("SKILL.md");
    fs::write(&skill_path, content).unwrap();
    skill_path
}

fn test_skill(name: &str, path: PathBuf) -> SkillMetadata {
    SkillMetadata {
        name: name.to_string(),
        description: "test".to_string(),
        short_description: None,
        interface: None,
        dependencies: None,
        policy: None,
        path_to_skills_md: path
            .abs()
            .canonicalize()
            .expect("skill path should canonicalize"),
        scope: SkillScope::User,
        plugin_id: None,
    }
}

fn write_demo_skill(tempdir: &TempDir) -> PathBuf {
    let skill_path = tempdir.path().join("skills").join("demo").join("SKILL.md");
    fs::create_dir_all(skill_path.parent().expect("skill path should have parent"))
        .expect("create skill dir");
    fs::write(
        &skill_path,
        "---\nname: demo-skill\ndescription: demo description\n---\n\n# Body\n",
    )
    .expect("write skill");
    skill_path
}

fn user_config_layer(codex_home: &TempDir, config_toml: &str) -> ConfigLayerEntry {
    let config_path = AbsolutePathBuf::try_from(codex_home.path().join(CONFIG_TOML_FILE))
        .expect("user config path should be absolute");
    ConfigLayerEntry::new(
        ConfigLayerSource::User {
            file: config_path,
            profile: None,
        },
        toml::from_str(config_toml).expect("user layer toml"),
    )
}

fn config_stack(codex_home: &TempDir, user_config_toml: &str) -> ConfigLayerStack {
    ConfigLayerStack::new(
        vec![user_config_layer(codex_home, user_config_toml)],
        Default::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("valid config layer stack")
}

fn config_stack_with_session_flags(
    codex_home: &TempDir,
    user_config_toml: &str,
    session_flags_toml: &str,
) -> ConfigLayerStack {
    ConfigLayerStack::new(
        vec![
            user_config_layer(codex_home, user_config_toml),
            ConfigLayerEntry::new(
                ConfigLayerSource::SessionFlags,
                toml::from_str(session_flags_toml).expect("session layer toml"),
            ),
        ],
        Default::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("valid config layer stack")
}

fn path_toggle_config(path: &std::path::Path, enabled: bool) -> String {
    format!(
        r#"[[skills.config]]
path = "{}"
enabled = {enabled}
"#,
        path.display()
    )
}

fn name_toggle_config(name: &str, enabled: bool) -> String {
    format!(
        r#"[[skills.config]]
name = "{name}"
enabled = {enabled}
"#
    )
}

async fn skills_for_config_with_stack(
    skill_service: &SkillService,
    cwd: &TempDir,
    config_layer_stack: &ConfigLayerStack,
    effective_skill_roots: &[AbsolutePathBuf],
) -> SkillLoadOutcome {
    skills_for_config_with_allowlist(
        skill_service,
        cwd,
        config_layer_stack,
        effective_skill_roots,
        None,
    )
    .await
}

async fn skills_for_config_with_allowlist(
    skill_service: &SkillService,
    cwd: &TempDir,
    config_layer_stack: &ConfigLayerStack,
    effective_skill_roots: &[AbsolutePathBuf],
    allowlist_patterns: Option<Vec<String>>,
) -> SkillLoadOutcome {
    let skills_input = SkillsLoadInput::new(
        cwd.path().abs(),
        effective_skill_roots
            .iter()
            .cloned()
            .map(|path| PluginSkillRoot {
                path,
                plugin_id: "test-plugin@test".to_string(),
            })
            .collect(),
        skill_stack(config_layer_stack),
        bundled_skills_enabled_from_config_stack(config_layer_stack),
    )
    .with_allowlist_patterns(allowlist_patterns);
    skill_service
        .skills_for_config(&skills_input, Some(Arc::clone(&LOCAL_FS)))
        .await
}

#[test]
fn new_with_disabled_bundled_skills_removes_stale_cached_system_skills() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let stale_system_skill_dir = codex_home.path().join("skills/.system/stale-skill");
    fs::create_dir_all(&stale_system_skill_dir).expect("create stale system skill dir");
    fs::write(stale_system_skill_dir.join("SKILL.md"), "# stale\n")
        .expect("write stale system skill");

    let _skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ false,
    );

    assert!(
        !codex_home.path().join("skills/.system").exists(),
        "expected disabling system skills to remove stale cached bundled skills"
    );
}

#[tokio::test]
async fn skills_for_config_reuses_cache_for_same_effective_config() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );

    write_user_skill(&codex_home, "a", "skill-a", "from a");
    let outcome1 =
        skills_for_config_with_stack(&skill_service, &cwd, &config_layer_stack, &[]).await;
    assert!(
        outcome1.skills.iter().any(|s| s.name == "skill-a"),
        "expected skill-a to be discovered"
    );

    // Write a new skill after the first call; the second call should reuse the config-aware cache
    // entry because the effective skill config is unchanged.
    write_user_skill(&codex_home, "b", "skill-b", "from b");
    let outcome2 =
        skills_for_config_with_stack(&skill_service, &cwd, &config_layer_stack, &[]).await;
    assert_eq!(outcome2.errors, outcome1.errors);
    assert_eq!(outcome2.skills, outcome1.skills);
}

/// The config-aware skills cache is keyed on config content only, so edited
/// `SKILL.md` bodies are only observable after the caller clears the cache.
///
/// Turn admission keeps the cache while the skill config version is unchanged
/// on local app-server threads and relies on `SkillsWatcher` (or an explicit
/// clear; remote environments clear per turn) to pick up disk edits; this test
/// pins that an explicit clear still surfaces the edited body.
#[tokio::test]
async fn skills_for_config_reflects_edited_skill_body_after_cache_clear() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );

    write_user_skill(&codex_home, "a", "skill-a", "first description");
    let before =
        skills_for_config_with_stack(&skill_service, &cwd, &config_layer_stack, &[]).await;
    let before_description = before
        .skills
        .iter()
        .find(|skill| skill.name == "skill-a")
        .map(|skill| skill.description.clone())
        .expect("skill-a must be discovered");
    assert_eq!(before_description, "first description");

    // Edit the skill body without changing any config.
    write_user_skill(&codex_home, "a", "skill-a", "second description");
    skill_service.clear_cache();

    let after =
        skills_for_config_with_stack(&skill_service, &cwd, &config_layer_stack, &[]).await;
    let after_description = after
        .skills
        .iter()
        .find(|skill| skill.name == "skill-a")
        .map(|skill| skill.description.clone())
        .expect("skill-a must still be discovered");
    assert_eq!(
        after_description, "second description",
        "edited SKILL.md content must be visible after a cache clear"
    );
}

#[tokio::test]
async fn skills_for_config_disables_plugin_skills_by_name() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let skill_path = write_plugin_skill(
        &codex_home,
        "test",
        "sample",
        "sample-search",
        "sample-search",
        "search sample data",
    );
    let config_layer_stack = config_stack(
        &codex_home,
        &name_toggle_config("sample:sample-search", /*enabled*/ false),
    );
    let plugin_skill_root = skill_path
        .parent()
        .and_then(std::path::Path::parent)
        .expect("plugin skill should live under a skills root")
        .abs();
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );

    let outcome = skills_for_config_with_stack(
        &skill_service,
        &cwd,
        &config_layer_stack,
        &[plugin_skill_root],
    )
    .await;
    let skill = outcome
        .skills
        .iter()
        .find(|skill| skill.name == "sample:sample-search")
        .expect("plugin skill should load");
    let skill_path = dunce::canonicalize(skill_path)
        .expect("skill path should canonicalize")
        .abs();

    assert_eq!(skill.path_to_skills_md, skill_path);
    assert!(outcome.disabled_paths.contains(&skill.path_to_skills_md));
    assert!(
        !outcome
            .allowed_skills_for_implicit_invocation()
            .iter()
            .any(|allowed_skill| allowed_skill.path_to_skills_md == skill.path_to_skills_md)
    );
}

#[tokio::test]
async fn skills_for_config_applies_allowlist_patterns() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );

    write_user_skill(
        &codex_home,
        "agent-test-base",
        "agent-test-base",
        "test base",
    );
    write_user_skill(&codex_home, "code-review", "code-review", "review code");
    let skills_input = SkillsLoadInput::new(
        cwd.path().abs(),
        Vec::new(),
        skill_stack(&config_layer_stack),
        bundled_skills_enabled_from_config_stack(&config_layer_stack),
    )
    .with_allowlist_patterns(Some(vec!["agent-test*".to_string()]));

    let outcome = skill_service
        .skills_for_config(&skills_input, Some(Arc::clone(&LOCAL_FS)))
        .await;
    let allowed_skills = outcome.allowed_skills_for_implicit_invocation();
    let allowed_skill_names = allowed_skills
        .iter()
        .map(|skill| skill.name.as_str())
        .collect::<Vec<_>>();

    assert_eq!(vec!["agent-test-base"], allowed_skill_names);
    assert!(
        outcome
            .skills
            .iter()
            .any(|skill| skill.name == "code-review")
    );
    assert!(
        outcome
            .disabled_paths
            .iter()
            .any(|path| path.ends_with("code-review/SKILL.md"))
    );
}

/// The allowlist must not force a rescan: two callers that differ only by
/// allowlist share one filesystem walk but each still gets its own filtered
/// view.
///
/// This is the regression guard for the cold-open cost: role/session layers
/// recompute `agent_skill_patterns`, so keying the scan cache on the allowlist
/// made one process re-walk every skill root per role even though the tree was
/// identical.
#[tokio::test]
async fn different_allowlists_share_one_scan_but_keep_their_own_filter() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    write_user_skill(&codex_home, "alpha", "alpha-skill", "alpha");
    write_user_skill(&codex_home, "beta", "beta-skill", "beta");

    let only_alpha = skills_for_config_with_allowlist(
        &skill_service,
        &cwd,
        &config_layer_stack,
        &[],
        Some(vec!["alpha-*".to_string()]),
    )
    .await;
    assert_eq!(
        skill_service.config_load_count(),
        1,
        "the first load is a real scan"
    );

    let only_beta = skills_for_config_with_allowlist(
        &skill_service,
        &cwd,
        &config_layer_stack,
        &[],
        Some(vec!["beta-*".to_string()]),
    )
    .await;
    assert_eq!(
        skill_service.config_load_count(),
        1,
        "a different allowlist must reuse the scan instead of re-walking the roots"
    );

    // Both callers still see the scan, but each is filtered by its own
    // allowlist: no leakage, no missing skills.
    let alpha_skills = only_alpha.allowed_skills_for_implicit_invocation();
    let alpha_allowed: Vec<&str> = alpha_skills
        .iter()
        .map(|skill| skill.name.as_str())
        .collect();
    let beta_skills = only_beta.allowed_skills_for_implicit_invocation();
    let beta_allowed: Vec<&str> = beta_skills
        .iter()
        .map(|skill| skill.name.as_str())
        .collect();
    assert_eq!(alpha_allowed, vec!["alpha-skill"]);
    assert_eq!(beta_allowed, vec!["beta-skill"]);
    // Both callers still see the full discovered catalog; the allowlist only
    // moves the non-matching skills into `disabled_paths`.
    assert!(only_alpha.skills.iter().any(|s| s.name == "beta-skill"));
    assert!(only_beta.skills.iter().any(|s| s.name == "alpha-skill"));
    let beta_path = only_alpha
        .skills
        .iter()
        .find(|s| s.name == "beta-skill")
        .expect("beta-skill discovered")
        .path_to_skills_md
        .clone();
    let alpha_path = only_beta
        .skills
        .iter()
        .find(|s| s.name == "alpha-skill")
        .expect("alpha-skill discovered")
        .path_to_skills_md
        .clone();
    assert!(
        only_alpha.disabled_paths.contains(&beta_path),
        "alpha's view must disable beta"
    );
    assert!(
        only_beta.disabled_paths.contains(&alpha_path),
        "beta's view must disable alpha"
    );
}

/// Same allowlist twice must still hit the cache (no regression from the split).
#[tokio::test]
async fn same_allowlist_hits_the_cache_on_the_second_call() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    write_user_skill(&codex_home, "alpha", "alpha-skill", "alpha");

    let allowlist = Some(vec!["alpha-*".to_string()]);
    let first = skills_for_config_with_allowlist(
        &skill_service,
        &cwd,
        &config_layer_stack,
        &[],
        allowlist.clone(),
    )
    .await;
    let second = skills_for_config_with_allowlist(
        &skill_service,
        &cwd,
        &config_layer_stack,
        &[],
        allowlist,
    )
    .await;

    assert_eq!(
        skill_service.config_load_count(),
        1,
        "the second identical load must be a cache hit"
    );
    assert_eq!(first.disabled_paths, second.disabled_paths);
    assert_eq!(
        first.allowed_skills_for_implicit_invocation(),
        second.allowed_skills_for_implicit_invocation()
    );
}

/// `[skills]` config rules still decide enabled/disabled, so changing them must
/// force a rescan even when roots and allowlist are unchanged.
#[tokio::test]
async fn changed_skill_config_rules_still_miss() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    write_user_skill(&codex_home, "alpha", "alpha-skill", "alpha");

    let enabled_stack = config_stack(&codex_home, "");
    let _ = skills_for_config_with_allowlist(
        &skill_service,
        &cwd,
        &enabled_stack,
        &[],
        Some(vec!["alpha-*".to_string()]),
    )
    .await;
    assert_eq!(skill_service.config_load_count(), 1);

    let disabled_stack = config_stack(
        &codex_home,
        &name_toggle_config("alpha-skill", /*enabled*/ false),
    );
    let outcome = skills_for_config_with_allowlist(
        &skill_service,
        &cwd,
        &disabled_stack,
        &[],
        Some(vec!["alpha-*".to_string()]),
    )
    .await;
    assert_eq!(
        skill_service.config_load_count(),
        2,
        "a changed [skills] rule must force a rescan"
    );
    let alpha_path = outcome
        .skills
        .iter()
        .find(|skill| skill.name == "alpha-skill")
        .expect("alpha-skill discovered")
        .path_to_skills_md
        .clone();
    assert!(
        outcome.disabled_paths.contains(&alpha_path),
        "the disabled rule must still take effect"
    );
}

/// Roots still decide the scan, so a different project root must miss.
#[tokio::test]
async fn changed_roots_still_miss() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let project_a = tempfile::tempdir().expect("tempdir");
    let project_b = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    write_repo_skill(&project_a, "project-a");
    write_repo_skill(&project_b, "project-b");
    let allowlist = Some(vec!["project-*".to_string()]);

    let _ = skills_for_config_with_allowlist(
        &skill_service,
        &project_a,
        &config_layer_stack,
        &[],
        allowlist.clone(),
    )
    .await;
    let _ = skills_for_config_with_allowlist(
        &skill_service,
        &project_b,
        &config_layer_stack,
        &[],
        allowlist,
    )
    .await;
    assert_eq!(
        skill_service.config_load_count(),
        2,
        "distinct roots must each scan"
    );
}

/// The `None` (no filter) and `Some(...)` paths must not leak into each other
/// through the shared scan cache.
///
/// `apply_allowlist` returns the cached value untouched for `None`, so if the
/// cache ever held a filtered value an unfiltered caller would silently inherit
/// it. This pins both orders: `None` first then `Some`, and `Some` first then
/// `None` (the order that would expose a cache holding a filtered value).
#[tokio::test]
async fn unfiltered_and_filtered_callers_do_not_leak_through_the_cache() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    write_user_skill(&codex_home, "alpha", "alpha-skill", "alpha");
    write_user_skill(&codex_home, "beta", "beta-skill", "beta");

    // None first: everything stays allowed.
    let unfiltered = skills_for_config_with_allowlist(
        &skill_service,
        &cwd,
        &config_layer_stack,
        &[],
        None,
    )
    .await;
    assert_eq!(skill_service.config_load_count(), 1);
    assert!(unfiltered.disabled_paths.is_empty());

    // Then Some(alpha): reuses the scan but must now filter beta out.
    let filtered = skills_for_config_with_allowlist(
        &skill_service,
        &cwd,
        &config_layer_stack,
        &[],
        Some(vec!["alpha-*".to_string()]),
    )
    .await;
    assert_eq!(
        skill_service.config_load_count(),
        1,
        "a later allowlist must reuse the scan"
    );
    let beta_path = filtered
        .skills
        .iter()
        .find(|skill| skill.name == "beta-skill")
        .expect("beta-skill discovered")
        .path_to_skills_md
        .clone();
    assert!(
        filtered.disabled_paths.contains(&beta_path),
        "the filtered caller must disable beta even though None ran first"
    );
    assert_eq!(
        filtered
            .allowed_skills_for_implicit_invocation()
            .iter()
            .map(|skill| skill.name.as_str())
            .collect::<Vec<_>>(),
        vec!["alpha-skill"]
    );

    // Reverse order on a fresh service: Some first writes the scan, then a
    // None caller must still see everything allowed (no leaked filter).
    let codex_home2 = tempfile::tempdir().expect("tempdir");
    let cwd2 = tempfile::tempdir().expect("tempdir");
    let stack2 = config_stack(&codex_home2, "");
    let service2 = SkillService::new(
        codex_home2.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    write_user_skill(&codex_home2, "alpha", "alpha-skill", "alpha");
    write_user_skill(&codex_home2, "beta", "beta-skill", "beta");
    let filtered_first = skills_for_config_with_allowlist(
        &service2,
        &cwd2,
        &stack2,
        &[],
        Some(vec!["alpha-*".to_string()]),
    )
    .await;
    assert_eq!(service2.config_load_count(), 1);
    assert!(!filtered_first.disabled_paths.is_empty());

    let unfiltered_after = skills_for_config_with_allowlist(
        &service2,
        &cwd2,
        &stack2,
        &[],
        None,
    )
    .await;
    assert_eq!(
        service2.config_load_count(),
        1,
        "the unfiltered caller must reuse the scan"
    );
    assert!(
        unfiltered_after.disabled_paths.is_empty(),
        "an unfiltered caller must not inherit a previous caller's allowlist filter"
    );
    assert!(
        unfiltered_after
            .allowed_skills_for_implicit_invocation()
            .iter()
            .any(|skill| skill.name == "beta-skill"),
        "beta must be allowed again for the unfiltered caller"
    );
}

/// An empty allowlist disables every skill, unlike `None` which filters nothing.
#[tokio::test]
async fn empty_allowlist_disables_all_skills() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    write_user_skill(&codex_home, "alpha", "alpha-skill", "alpha");

    let outcome = skills_for_config_with_allowlist(
        &skill_service,
        &cwd,
        &config_layer_stack,
        &[],
        Some(Vec::new()),
    )
    .await;
    assert!(
        outcome.allowed_skills_for_implicit_invocation().is_empty(),
        "an empty allowlist must allow nothing"
    );
    assert!(
        !outcome.disabled_paths.is_empty(),
        "an empty allowlist must disable the discovered skills"
    );
}

#[tokio::test]
async fn skills_for_cwd_loads_repo_and_user_roots_with_local_fs() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let repo_dot_codex = cwd.path().join(".morpheus");
    fs::create_dir_all(&repo_dot_codex).expect("create repo config dir");

    write_user_skill(&codex_home, "user", "user-skill", "from local user root");
    let repo_skill_dir = repo_dot_codex.join("skills/repo");
    fs::create_dir_all(&repo_skill_dir).expect("create repo skill dir");
    fs::write(
        repo_skill_dir.join("SKILL.md"),
        "---\nname: repo-skill\ndescription: from repo root\n---\n\n# Body\n",
    )
    .expect("write repo skill");

    let config_layer_stack = ConfigLayerStack::new(
        vec![
            user_config_layer(&codex_home, ""),
            ConfigLayerEntry::new(
                ConfigLayerSource::Project {
                    dot_codex_folder: repo_dot_codex.abs(),
                },
                toml::Value::Table(toml::map::Map::new()),
            ),
        ],
        Default::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("valid config layer stack");
    let skills_input = SkillsLoadInput::new(
        cwd.path().abs(),
        Vec::new(),
        skill_stack(&config_layer_stack),
        bundled_skills_enabled_from_config_stack(&config_layer_stack),
    );
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );

    let outcome = skill_service
        .skills_for_cwd(
            &skills_input,
            /*force_reload*/ true,
            Some(Arc::clone(&LOCAL_FS)),
        )
        .await;

    assert!(
        outcome.errors.is_empty(),
        "unexpected errors: {:?}",
        outcome.errors
    );
    let loaded_names = outcome
        .skills
        .iter()
        .map(|skill| skill.name.as_str())
        .collect::<HashSet<_>>();
    assert!(loaded_names.contains("user-skill"));
    assert!(loaded_names.contains("repo-skill"));
}

#[tokio::test]
async fn skills_for_cwd_without_fs_falls_back_to_local_repo_roots() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let repo_dot_codex = cwd.path().join(".morpheus");
    fs::create_dir_all(&repo_dot_codex).expect("create repo config dir");
    let repo_agents = cwd.path().join(".agents/skills/repo-agents");
    fs::create_dir_all(&repo_agents).expect("create repo agents skill dir");

    write_user_skill(&codex_home, "user", "user-skill", "from local user root");
    let repo_skill_dir = repo_dot_codex.join("skills/repo");
    fs::create_dir_all(&repo_skill_dir).expect("create repo skill dir");
    fs::write(
        repo_skill_dir.join("SKILL.md"),
        "---\nname: repo-skill\ndescription: from repo root\n---\n\n# Body\n",
    )
    .expect("write repo skill");
    fs::write(
        repo_agents.join("SKILL.md"),
        "---\nname: repo-agents-skill\ndescription: from repo agents root\n---\n\n# Body\n",
    )
    .expect("write repo agents skill");

    let config_layer_stack = ConfigLayerStack::new(
        vec![
            user_config_layer(&codex_home, ""),
            ConfigLayerEntry::new(
                ConfigLayerSource::Project {
                    dot_codex_folder: repo_dot_codex.abs(),
                },
                toml::Value::Table(toml::map::Map::new()),
            ),
        ],
        Default::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("valid config layer stack");
    let skills_input = SkillsLoadInput::new(
        cwd.path().abs(),
        Vec::new(),
        skill_stack(&config_layer_stack),
        bundled_skills_enabled_from_config_stack(&config_layer_stack),
    );
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );

    let outcome = skill_service
        .skills_for_cwd(&skills_input, /*force_reload*/ true, /*fs*/ None)
        .await;

    assert!(
        outcome.errors.is_empty(),
        "unexpected errors: {:?}",
        outcome.errors
    );
    let loaded_names = outcome
        .skills
        .iter()
        .map(|skill| skill.name.as_str())
        .collect::<HashSet<_>>();
    assert!(loaded_names.contains("user-skill"));
    assert!(loaded_names.contains("repo-skill"));
    assert!(loaded_names.contains("repo-agents-skill"));
}

#[tokio::test]
async fn skills_for_config_excludes_bundled_skills_when_disabled_in_config() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let bundled_skill_dir = codex_home.path().join("skills/.system/bundled-skill");
    fs::create_dir_all(&bundled_skill_dir).expect("create bundled skill dir");
    fs::write(
        bundled_skill_dir.join("SKILL.md"),
        "---\nname: bundled-skill\ndescription: from bundled root\n---\n\n# Body\n",
    )
    .expect("write bundled skill");
    let config_layer_stack = config_stack(&codex_home, "[skills.bundled]\nenabled = false\n");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ false,
    );

    // Recreate the cached bundled skill after startup cleanup so this assertion exercises
    // root selection rather than relying on directory removal succeeding.
    fs::create_dir_all(&bundled_skill_dir).expect("recreate bundled skill dir");
    fs::write(
        bundled_skill_dir.join("SKILL.md"),
        "---\nname: bundled-skill\ndescription: from bundled root\n---\n\n# Body\n",
    )
    .expect("rewrite bundled skill");

    let outcome =
        skills_for_config_with_stack(&skill_service, &cwd, &config_layer_stack, &[]).await;
    assert!(
        outcome
            .skills
            .iter()
            .all(|skill| skill.name != "bundled-skill")
    );
    assert!(
        outcome
            .skills
            .iter()
            .all(|skill| skill.scope != SkillScope::System)
    );
}

#[tokio::test]
async fn user_only_discovery_excludes_project_roots_and_project_disable_rules() {
    let home = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    write_user_skill(&home, "user", "user-skill", "user");
    let project_folder = cwd.path().join(".morpheus");
    let repo_skill = project_folder.join("skills/repo/SKILL.md");
    fs::create_dir_all(repo_skill.parent().unwrap()).unwrap();
    fs::write(&repo_skill, "---\nname: repo-skill\ndescription: repo\n---\nbody").unwrap();
    let mut entries = skill_stack(&config_stack(&home, ""))
        .get_layers(skill_service_api::SkillConfigLayerStackOrdering::LowestPrecedenceFirst, true)
        .into_iter().cloned().collect::<Vec<_>>();
    entries.push(skill_service_api::SkillConfigLayerEntry::new_with_config_folder(
        ConfigLayerSource::Project { dot_codex_folder: project_folder.abs() },
        toml::from_str("[[skills.config]]\nname='user-skill'\nenabled=false\n").unwrap(),
        Some(project_folder.abs()), false,
    ));
    let mut input = SkillsLoadInput::new(
        cwd.path().abs(), vec![], SkillConfigLayerStack::new(entries), true,
    );
    input.include_project_sources = false;
    let service = SkillService::new(home.path().abs(), false);
    let roots = service.skill_roots_for_config(&input, None).await;
    assert!(roots.iter().all(|root| !root.path.starts_with(cwd.path())));
    let preview = service.skills_for_cwd(&input, true, None).await;
    assert!(preview.skills.iter().all(|skill| skill.name != "repo-skill"));
    let user = preview.skills.iter().find(|skill| skill.name == "user-skill").unwrap();
    assert!(preview.is_skill_enabled(user));
    let configured = service.skills_for_config(&input, None).await;
    let user = configured.skills.iter().find(|skill| skill.name == "user-skill").unwrap();
    assert!(configured.is_skill_enabled(user));
}

#[tokio::test]
async fn local_disk_preview_does_not_replace_shared_plugin_cwd_cache() {
    let home = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    let stack = config_stack(&home, "");
    let service = SkillService::new(home.path().abs(), false);
    let plugin_path = write_plugin_skill(&home, "market", "plugin", "demo", "plugin-skill", "plugin");
    let plugin_root = plugin_path.parent().unwrap().parent().unwrap().abs();
    let normal = SkillsLoadInput::new(
        cwd.path().abs(),
        vec![PluginSkillRoot { path: plugin_root, plugin_id: "plugin@market".into() }],
        skill_stack(&stack), false,
    );
    let before = service.skills_for_cwd(&normal, false, Some(Arc::clone(&LOCAL_FS))).await;
    assert!(before.skills.iter().any(|skill| skill.name == "plugin:plugin-skill"));
    let preview = SkillsLoadInput::new(cwd.path().abs(), vec![], skill_stack(&stack), false);
    let preview_result = service.skills_for_cwd(&preview, true, None).await;
    assert!(preview_result.skills.iter().all(|skill| skill.name != "plugin:plugin-skill"));
    let after = service.skills_for_cwd(&normal, false, Some(Arc::clone(&LOCAL_FS))).await;
    assert!(after.skills.iter().any(|skill| skill.name == "plugin:plugin-skill"));
    // The fresh local preview also bypasses reads of the old cwd cache.
    write_user_skill(&home, "new", "fresh-user-skill", "fresh");
    let fresh = service.skills_for_cwd(&preview, true, None).await;
    assert!(fresh.skills.iter().any(|skill| skill.name == "fresh-user-skill"));
    let still_cached = service.skills_for_cwd(&normal, false, Some(Arc::clone(&LOCAL_FS))).await;
    assert!(still_cached.skills.iter().all(|skill| skill.name != "fresh-user-skill"));
}

#[tokio::test]
async fn skills_for_cwd_uses_cached_result_until_force_reload() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    let _ = skills_for_config_with_stack(&skill_service, &cwd, &config_layer_stack, &[]).await;
    let base_input = SkillsLoadInput::new(
        cwd.path().abs(),
        Vec::new(),
        skill_stack(&config_layer_stack),
        bundled_skills_enabled_from_config_stack(&config_layer_stack),
    );
    let outcome_a = skill_service
        .skills_for_cwd(
            &base_input,
            /*force_reload*/ false,
            Some(Arc::clone(&LOCAL_FS)),
        )
        .await;
    assert!(
        outcome_a
            .skills
            .iter()
            .all(|skill| skill.name != "late-skill")
    );

    write_user_skill(&codex_home, "late", "late-skill", "added after cache");

    let outcome_b = skill_service
        .skills_for_cwd(
            &base_input,
            /*force_reload*/ false,
            Some(Arc::clone(&LOCAL_FS)),
        )
        .await;
    assert!(
        outcome_b
            .skills
            .iter()
            .all(|skill| skill.name != "late-skill")
    );

    let outcome_reloaded = skill_service
        .skills_for_cwd(
            &base_input,
            /*force_reload*/ true,
            Some(Arc::clone(&LOCAL_FS)),
        )
        .await;
    assert!(
        outcome_reloaded
            .skills
            .iter()
            .any(|skill| skill.name == "late-skill")
    );
}

#[cfg_attr(windows, ignore)]
#[test]
fn disabled_paths_for_skills_allows_session_flags_to_override_user_layer() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let skill_path = write_demo_skill(&tempdir);
    let skill = test_skill("demo-skill", skill_path.clone());
    let user_file = AbsolutePathBuf::try_from(tempdir.path().join("config.toml"))
        .expect("user config path should be absolute");
    let user_layer = ConfigLayerEntry::new(
        ConfigLayerSource::User {
            file: user_file,
            profile: None,
        },
        toml::from_str(&path_toggle_config(&skill_path, /*enabled*/ false))
            .expect("user layer toml"),
    );
    let session_layer = ConfigLayerEntry::new(
        ConfigLayerSource::SessionFlags,
        toml::from_str(&path_toggle_config(&skill_path, /*enabled*/ true))
            .expect("session layer toml"),
    );
    let stack = ConfigLayerStack::new(
        vec![user_layer, session_layer],
        Default::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("valid config layer stack");

    let skill_config_rules = skill_config_rules_from_stack(&skill_stack(&stack));
    assert_eq!(
        resolve_disabled_skill_paths(&[skill], &skill_config_rules),
        HashSet::new()
    );
}

#[cfg_attr(windows, ignore)]
#[test]
fn disabled_paths_for_skills_allows_session_flags_to_disable_user_enabled_skill() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let skill_path = write_demo_skill(&tempdir);
    let skill = test_skill("demo-skill", skill_path.clone());
    let user_file = AbsolutePathBuf::try_from(tempdir.path().join("config.toml"))
        .expect("user config path should be absolute");
    let user_layer = ConfigLayerEntry::new(
        ConfigLayerSource::User {
            file: user_file,
            profile: None,
        },
        toml::from_str(&path_toggle_config(&skill_path, /*enabled*/ true))
            .expect("user layer toml"),
    );
    let session_layer = ConfigLayerEntry::new(
        ConfigLayerSource::SessionFlags,
        toml::from_str(&path_toggle_config(&skill_path, /*enabled*/ false))
            .expect("session layer toml"),
    );
    let stack = ConfigLayerStack::new(
        vec![user_layer, session_layer],
        Default::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("valid config layer stack");

    let skill_config_rules = skill_config_rules_from_stack(&skill_stack(&stack));
    assert_eq!(
        resolve_disabled_skill_paths(&[skill], &skill_config_rules),
        HashSet::from([skill_path
            .abs()
            .canonicalize()
            .expect("skill path should canonicalize")])
    );
}

#[cfg_attr(windows, ignore)]
#[test]
fn disabled_paths_for_skills_disables_matching_name_selectors() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let skill_path = write_demo_skill(&tempdir);
    let skill = test_skill("github:yeet", skill_path.clone());
    let user_file = AbsolutePathBuf::try_from(tempdir.path().join("config.toml"))
        .expect("user config path should be absolute");
    let user_layer = ConfigLayerEntry::new(
        ConfigLayerSource::User {
            file: user_file,
            profile: None,
        },
        toml::from_str(&name_toggle_config("github:yeet", /*enabled*/ false))
            .expect("user layer toml"),
    );
    let stack = ConfigLayerStack::new(
        vec![user_layer],
        Default::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("valid config layer stack");

    let skill_config_rules = skill_config_rules_from_stack(&skill_stack(&stack));
    assert_eq!(
        resolve_disabled_skill_paths(&[skill], &skill_config_rules),
        HashSet::from([skill_path
            .abs()
            .canonicalize()
            .expect("skill path should canonicalize")])
    );
}

#[cfg_attr(windows, ignore)]
#[test]
fn disabled_paths_for_skills_allows_name_selector_to_override_path_selector() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let skill_path = write_demo_skill(&tempdir);
    let skill = test_skill("github:yeet", skill_path.clone());
    let user_file = AbsolutePathBuf::try_from(tempdir.path().join("config.toml"))
        .expect("user config path should be absolute");
    let user_layer = ConfigLayerEntry::new(
        ConfigLayerSource::User {
            file: user_file,
            profile: None,
        },
        toml::from_str(&path_toggle_config(&skill_path, /*enabled*/ false))
            .expect("user layer toml"),
    );
    let session_layer = ConfigLayerEntry::new(
        ConfigLayerSource::SessionFlags,
        toml::from_str(&name_toggle_config("github:yeet", /*enabled*/ true))
            .expect("session layer toml"),
    );
    let stack = ConfigLayerStack::new(
        vec![user_layer, session_layer],
        Default::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("valid config layer stack");

    let skill_config_rules = skill_config_rules_from_stack(&skill_stack(&stack));
    assert_eq!(
        resolve_disabled_skill_paths(&[skill], &skill_config_rules),
        HashSet::new()
    );
}

#[cfg_attr(windows, ignore)]
#[tokio::test]
async fn skills_for_config_ignores_cwd_cache_when_session_flags_reenable_skill() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    let skill_dir = codex_home.path().join("skills").join("demo");
    fs::create_dir_all(&skill_dir).expect("create skill dir");
    let skill_path = skill_dir.join("SKILL.md");
    fs::write(
        &skill_path,
        "---\nname: demo-skill\ndescription: demo description\n---\n\n# Body\n",
    )
    .expect("write skill");
    let disabled_skill_config = path_toggle_config(&skill_path, /*enabled*/ false);
    let enabled_skill_config = path_toggle_config(&skill_path, /*enabled*/ true);
    let parent_stack = config_stack(&codex_home, &disabled_skill_config);
    let child_stack =
        config_stack_with_session_flags(&codex_home, &disabled_skill_config, &enabled_skill_config);
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    let parent_input = SkillsLoadInput::new(
        cwd.path().abs(),
        Vec::new(),
        skill_stack(&parent_stack),
        bundled_skills_enabled_from_config_stack(&parent_stack),
    );

    let parent_outcome = skill_service
        .skills_for_cwd(
            &parent_input,
            /*force_reload*/ true,
            Some(Arc::clone(&LOCAL_FS)),
        )
        .await;
    let parent_skill = parent_outcome
        .skills
        .iter()
        .find(|skill| skill.name == "demo-skill")
        .expect("demo skill should be discovered");
    assert_eq!(parent_outcome.is_skill_enabled(parent_skill), false);

    let child_outcome = skills_for_config_with_stack(&skill_service, &cwd, &child_stack, &[]).await;
    let child_skill = child_outcome
        .skills
        .iter()
        .find(|skill| skill.name == "demo-skill")
        .expect("demo skill should be discovered");
    assert_eq!(child_outcome.is_skill_enabled(child_skill), true);
}

/// Two different cwds share the cwd-independent roots, so the second load must
/// reuse those per-root scans instead of re-walking them, while still
/// discovering each project's own repo skill.
#[tokio::test]
async fn distinct_cwds_reuse_shared_root_scans_and_keep_repo_skills() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let project_a = tempfile::tempdir().expect("tempdir");
    let project_b = tempfile::tempdir().expect("tempdir");
    write_user_skill(&codex_home, "shared", "shared-user-skill", "shared");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    write_repo_skill(&project_a, "project-a");
    write_repo_skill(&project_b, "project-b");

    let first_a =
        skills_for_config_with_stack(&skill_service, &project_a, &config_layer_stack, &[]).await;
    assert!(first_a.skills.iter().any(|skill| skill.name == "project-a"));
    assert!(first_a.skills.iter().any(|skill| skill.name == "shared-user-skill"));
    let scans_after_a = skill_service.root_scan_count();

    let first_b =
        skills_for_config_with_stack(&skill_service, &project_b, &config_layer_stack, &[]).await;
    assert!(first_b.skills.iter().any(|skill| skill.name == "project-b"));
    assert!(first_b.skills.iter().any(|skill| skill.name == "shared-user-skill"));
    let scans_after_b = skill_service.root_scan_count();

    // Both loads are distinct full keys (different repo roots), so both pay a
    // config-key miss. But the shared roots must be walked only once, so the
    // second load adds fewer root scans than the first.
    assert_eq!(
        skill_service.config_load_count(),
        2,
        "distinct cwds must still be distinct config keys"
    );
    // The only root the second cwd adds is its own repo root: the shared
    // user/system roots must be reused, not re-walked.
    assert_eq!(
        scans_after_b - scans_after_a,
        1,
        "second cwd must reuse shared roots and walk only its own repo root: after_a={scans_after_a} after_b={scans_after_b}"
    );
}

/// Reusing cached per-root scans must not change the assembled outcome.
#[tokio::test]
async fn cached_root_scans_assemble_the_same_outcome_as_a_fresh_scan() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let project = tempfile::tempdir().expect("tempdir");
    write_user_skill(&codex_home, "shared", "shared-user-skill", "shared");
    let plugin_skill = write_plugin_skill(
        &codex_home,
        "market",
        "probe",
        "probe-dir",
        "probe-plugin-skill",
        "from plugin",
    );
    let plugin_root = plugin_skill.parent().unwrap().parent().unwrap().to_path_buf();
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(codex_home.path().abs(), /*bundled_skills_enabled*/ true);
    write_repo_skill(&project, "project-a");
    let plugin_roots = vec![AbsolutePathBuf::try_from(plugin_root).unwrap()];

    let warm =
        skills_for_config_with_stack(&skill_service, &project, &config_layer_stack, &plugin_roots)
            .await;
    let cached =
        skills_for_config_with_stack(&skill_service, &project, &config_layer_stack, &plugin_roots)
            .await;
    let fresh_service =
        SkillService::new(codex_home.path().abs(), /*bundled_skills_enabled*/ true);
    let fresh =
        skills_for_config_with_stack(&fresh_service, &project, &config_layer_stack, &plugin_roots)
            .await;

    let names = |outcome: &SkillLoadOutcome| {
        outcome
            .skills
            .iter()
            .map(|skill| (skill.name.clone(), skill.path_to_skills_md.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&cached), names(&warm));
    assert_eq!(names(&cached), names(&fresh));
    assert_eq!(cached.errors, fresh.errors);
    assert_eq!(cached.disabled_paths, fresh.disabled_paths);

    // Independent reference: walk the same roots with the legacy whole-scan
    // entry point (no per-root cache) and compare element by element.
    // Use the same plugin id as the cached path so a `plugin_id`/`scope`
    // divergence would also be caught.
    let input = SkillsLoadInput::new(
        project.path().abs(),
        plugin_roots
            .iter()
            .cloned()
            .map(|path| PluginSkillRoot {
                path,
                plugin_id: "test-plugin@test".to_string(),
            })
            .collect(),
        skill_stack(&config_layer_stack),
        bundled_skills_enabled_from_config_stack(&config_layer_stack),
    );
    let roots = skill_service
        .skill_roots_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
        .await;
    let reference = crate::loader::load_skills_from_roots_whole_scan_for_tests(roots).await;
    // Full structural equality: name, description, scope, plugin id, path,
    // dependencies and policy all have to match the independent reference.
    assert_eq!(cached.skills, reference.skills);
    assert_eq!(cached.errors, reference.errors);
    assert_eq!(
        cached.skill_roots(),
        reference.skill_roots(),
        "load context must be identical"
    );
}

/// Invalidating a shared root must evict it, so a later load re-walks it;
/// invalidating an unrelated repo root must not.
#[tokio::test]
async fn invalidating_a_shared_root_forces_it_to_be_rescanned() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let project_a = tempfile::tempdir().expect("tempdir");
    let project_b = tempfile::tempdir().expect("tempdir");
    write_user_skill(&codex_home, "shared", "shared-user-skill", "shared");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(codex_home.path().abs(), /*bundled_skills_enabled*/ true);
    write_repo_skill(&project_a, "project-a");
    let repo_root_b = write_repo_skill(&project_b, "project-b");
    let shared_root = codex_home.path().join("skills");

    let _ =
        skills_for_config_with_stack(&skill_service, &project_a, &config_layer_stack, &[]).await;
    let scans_before = skill_service.root_scan_count();

    skill_service.invalidate_cache_for_paths(&[repo_root_b]);
    let _ =
        skills_for_config_with_stack(&skill_service, &project_b, &config_layer_stack, &[]).await;
    let scans_after_unrelated = skill_service.root_scan_count();
    assert_eq!(
        scans_after_unrelated - scans_before,
        1,
        "only project B's new repo root should be walked"
    );

    skill_service.invalidate_cache_for_paths(&[shared_root.clone()]);
    let reloaded =
        skills_for_config_with_stack(&skill_service, &project_a, &config_layer_stack, &[]).await;
    assert!(
        reloaded
            .skills
            .iter()
            .any(|skill| skill.name == "shared-user-skill")
    );
    assert!(
        skill_service.root_scan_count() > scans_after_unrelated,
        "the invalidated shared root must be scanned again"
    );

    // Content-level proof: edit the SKILL.md under the shared root, invalidate
    // its path, and confirm the new description is visible. This is the exact
    // "watcher changed a file but the shared layer still hits" hole the new
    // cache could otherwise introduce.
    let skill_md = shared_root.join("shared").join("SKILL.md");
    fs::write(
        &skill_md,
        "---\nname: shared-user-skill\ndescription: edited description\n---\n\n# Body\n",
    )
    .unwrap();
    skill_service.invalidate_cache_for_paths(&[skill_md]);
    let refreshed =
        skills_for_config_with_stack(&skill_service, &project_a, &config_layer_stack, &[]).await;
    assert!(
        refreshed.skills.iter().any(|skill| {
            skill.name == "shared-user-skill" && skill.description == "edited description"
        }),
        "an invalidated shared root must serve the edited SKILL.md content"
    );
}

/// Attaching a watcher for one project must not discard another project's
/// cached load: the two threads share one process-wide service, so a blanket
/// clear here is what made cold opens re-scan.
#[tokio::test]
async fn invalidating_paths_keeps_unrelated_cwd_cached() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let project_a = tempfile::tempdir().expect("tempdir");
    let project_b = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    // Each project gets its own repo skill root, so the two loads use distinct
    // cache keys exactly as two real projects would.
    let repo_root_a = write_repo_skill(&project_a, "project-a");
    let repo_root_b = write_repo_skill(&project_b, "project-b");

    let first_a =
        skills_for_config_with_stack(&skill_service, &project_a, &config_layer_stack, &[]).await;
    assert!(first_a.skills.iter().any(|skill| skill.name == "project-a"));
    let first_b =
        skills_for_config_with_stack(&skill_service, &project_b, &config_layer_stack, &[]).await;
    assert!(first_b.skills.iter().any(|skill| skill.name == "project-b"));
    assert_eq!(skill_service.config_load_count(), 2, "distinct roots miss");

    // Project B attaches its watcher; project A's entry must survive.
    skill_service.invalidate_cache_for_paths(&[repo_root_b]);
    let _ =
        skills_for_config_with_stack(&skill_service, &project_a, &config_layer_stack, &[]).await;
    assert_eq!(
        skill_service.config_load_count(),
        2,
        "invalidating another project must not evict project A"
    );

    // Project A's own root is invalidated, so its next load is a real miss.
    skill_service.invalidate_cache_for_paths(&[repo_root_a]);
    let _ =
        skills_for_config_with_stack(&skill_service, &project_a, &config_layer_stack, &[]).await;
    assert_eq!(
        skill_service.config_load_count(),
        3,
        "invalidating a root the entry read from must force a reload"
    );
}

/// A watcher event reports the changed file, which is nested under the skill
/// root. The root must still be matched, and unrelated roots must be kept.
#[tokio::test]
async fn invalidating_nested_changed_file_matches_its_skill_root() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let project = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    let repo_root = write_repo_skill(&project, "project-skill");

    let _ = skills_for_config_with_stack(&skill_service, &project, &config_layer_stack, &[]).await;
    assert_eq!(skill_service.config_load_count(), 1);

    let changed = repo_root.join("project-skill").join("SKILL.md");
    skill_service.invalidate_cache_for_paths(&[changed]);
    let reloaded =
        skills_for_config_with_stack(&skill_service, &project, &config_layer_stack, &[]).await;
    assert_eq!(
        skill_service.config_load_count(),
        2,
        "a changed file under a skill root must invalidate that entry"
    );
    assert!(
        reloaded
            .skills
            .iter()
            .any(|skill| skill.name == "project-skill")
    );
}

/// The full clear stays available for explicit invalidation paths (plugin
/// install, config reload), which must keep dropping every entry.
///
/// A cwd cache entry must also be invalidated when a root it scanned was
/// empty, otherwise a skill added there later would never be discovered.
#[tokio::test]
async fn invalidating_a_root_with_no_skills_still_evicts_the_cwd_entry() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let project = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    // The repo root exists but holds no skill yet.
    let repo_root = project.path().join(".agents").join("skills");
    fs::create_dir_all(&repo_root).expect("create empty repo skills root");
    let input = SkillsLoadInput::new(
        project.path().abs(),
        Vec::new(),
        skill_stack(&config_layer_stack),
        bundled_skills_enabled_from_config_stack(&config_layer_stack),
    );
    let before = service
        .skills_for_cwd(&input, /*force_reload*/ false, Some(Arc::clone(&LOCAL_FS)))
        .await;
    assert!(before.skills.iter().all(|skill| skill.name != "late-skill"));

    // Add a skill under that previously empty root, then invalidate the root.
    let skill_dir = repo_root.join("late-skill");
    fs::create_dir_all(&skill_dir).expect("create skill dir");
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: late-skill\ndescription: added later\n---\n\n# Body\n",
    )
    .expect("write skill");
    service.invalidate_cache_for_paths(&[repo_root]);

    let after = service
        .skills_for_cwd(&input, /*force_reload*/ false, Some(Arc::clone(&LOCAL_FS)))
        .await;
    assert!(
        after.skills.iter().any(|skill| skill.name == "late-skill"),
        "a skill added under a previously empty root must be discovered after invalidation"
    );
}

#[tokio::test]
async fn full_clear_still_drops_all_entries() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let project_a = tempfile::tempdir().expect("tempdir");
    let project_b = tempfile::tempdir().expect("tempdir");
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    write_repo_skill(&project_a, "project-a");
    write_repo_skill(&project_b, "project-b");

    let _ = skills_for_config_with_stack(&skill_service, &project_a, &config_layer_stack, &[]).await;
    let _ = skills_for_config_with_stack(&skill_service, &project_b, &config_layer_stack, &[]).await;
    assert_eq!(skill_service.config_load_count(), 2);

    skill_service.clear_cache();
    let _ = skills_for_config_with_stack(&skill_service, &project_a, &config_layer_stack, &[]).await;
    let _ = skills_for_config_with_stack(&skill_service, &project_b, &config_layer_stack, &[]).await;
    assert_eq!(
        skill_service.config_load_count(),
        4,
        "an explicit full clear must still invalidate every entry"
    );
}

/// Bounded-concurrency root scanning must produce exactly the serial result.
///
/// `scan_skill_outcome` walks independent roots with `buffered`, which yields in
/// input order. This compares a real concurrent load against a serial reference
/// built from the same roots (walk one at a time, then assemble/filter/finalize
/// with the same helpers), so any ordering, dedupe, or assembly divergence
/// fails here. `buffered` is also asserted to touch each root exactly once.
#[tokio::test]
async fn concurrent_root_scan_matches_serial_reference() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let project = tempfile::tempdir().expect("tempdir");
    write_user_skill(&codex_home, "shared", "shared-user-skill", "shared");
    write_user_skill(&codex_home, "zeta", "zeta-user-skill", "zeta");
    write_repo_skill(&project, "project-a");
    write_repo_skill(&project, "project-b");
    let plugin_skill = write_plugin_skill(
        &codex_home,
        "test-marketplace",
        "test-plugin",
        "plugin-dir",
        "plugin-skill",
        "from plugin",
    );
    let plugin_root = plugin_skill
        .parent()
        .and_then(std::path::Path::parent)
        .expect("plugin skill has a root")
        .to_path_buf();
    let config_layer_stack = config_stack(&codex_home, "");
    let skill_service = SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    );
    let plugin_roots = vec![AbsolutePathBuf::try_from(plugin_root).unwrap()];
    let input = SkillsLoadInput::new(
        project.path().abs(),
        plugin_roots
            .iter()
            .cloned()
            .map(|path| PluginSkillRoot {
                path,
                plugin_id: "test-plugin@test".to_string(),
            })
            .collect(),
        skill_stack(&config_layer_stack),
        bundled_skills_enabled_from_config_stack(&config_layer_stack),
    );
    let roots = skill_service
        .skill_roots_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
        .await;
    assert!(
        roots.len() >= 3,
        "fixture must exercise several independent roots, got {}",
        roots.len()
    );
    let scopes: Vec<_> = roots.iter().map(|root| root.scope).collect();
    assert!(
        scopes.contains(&SkillScope::Repo)
            && scopes.contains(&SkillScope::User)
            && scopes.contains(&SkillScope::System),
        "fixture must span repo, user and system roots so scope/plugin ordering is exercised: {scopes:?}"
    );

    // Serial reference: the same per-root scans, folded one root at a time with
    // the same assemble/filter/finalize steps `scan_skill_outcome` uses. Take the
    // roots by value here; the concurrent load below recomputes them.
    let mut serial_scanned = Vec::new();
    for root in roots {
        let scan = Arc::new(crate::loader::scan_skill_root(&root).await);
        serial_scanned.push((root, scan));
    }
    let serial = {
        let outcome = crate::filter_skill_load_outcome_for_product(
            crate::loader::assemble_skill_outcome(serial_scanned),
            skill_service.restriction_product,
        );
        let rules =
            crate::config_rules::skill_config_rules_from_stack(&input.discovery_layer_stack());
        let disabled = crate::config_rules::resolve_disabled_skill_paths(&outcome.skills, &rules);
        finalize_skill_outcome(outcome, disabled)
    };

    let roots = skill_service
        .skill_roots_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
        .await;
    // Recompute the roots for the concurrent path and require the same ordered
    // set, so the two sides can never scan different trees.
    let concurrent_roots = skill_service
        .skill_roots_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
        .await;
    assert_eq!(
        concurrent_roots
            .iter()
            .map(|root| (root.path.clone(), root.scope, root.plugin_id.clone()))
            .collect::<Vec<_>>(),
        roots
            .iter()
            .map(|root| (root.path.clone(), root.scope, root.plugin_id.clone()))
            .collect::<Vec<_>>(),
        "root discovery must be deterministic between the reference and concurrent load"
    );
    let scans_before = skill_service.root_scan_count();
    let concurrent = skill_service
        .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
        .await;
    assert!(
        concurrent
            .skills
            .iter()
            .any(|skill| skill.plugin_id.is_some()),
        "fixture must discover a plugin-scoped skill so plugin_id ordering is exercised"
    );
    let scans = skill_service.root_scan_count() - scans_before;

    // Full structural equality: order, name, description, scope, plugin id,
    // source path, errors and load context all have to match.
    assert_eq!(
        concurrent.skills, serial.skills,
        "skill list must match exactly"
    );
    assert_eq!(
        concurrent.errors, serial.errors,
        "errors must match exactly"
    );
    assert_eq!(concurrent.disabled_paths, serial.disabled_paths);
    assert_eq!(
        concurrent.skill_roots(),
        serial.skill_roots(),
        "load context must match exactly"
    );
    assert_eq!(
        scans,
        roots.len(),
        "every root must be walked exactly once (no duplicate or skipped scan)"
    );
    // Guard the fixture itself: the roots must be distinct, or the scan-count
    // assertion above would not prove dedupe.
    let unique: HashSet<_> = roots.iter().map(|root| root.path.clone()).collect();
    assert_eq!(unique.len(), roots.len(), "fixture roots must be unique");
}

/// Two distinct cold loads that share the user/system roots must walk each
/// shared root only once even when they overlap inside the walk.
///
/// The gate holds both leaders inside their first root walk, so the second load
/// is guaranteed to reach the shared roots while the first is still walking
/// them. Without per-root single-flight the shared user/system roots would be
/// walked twice (once per load); with it the `root_scan_count` grows by exactly
/// the number of distinct roots across both loads.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_distinct_keys_share_root_single_flight() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let project_a = tempfile::tempdir().expect("tempdir");
    let project_b = tempfile::tempdir().expect("tempdir");
    write_user_skill(&codex_home, "shared", "shared-user-skill", "shared");
    write_repo_skill(&project_a, "project-a");
    write_repo_skill(&project_b, "project-b");
    let config_layer_stack = config_stack(&codex_home, "");
    let service = Arc::new(SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    ));
    let gate = service.install_test_root_scan_gate();

    // Compute each load's distinct roots up front (before the `TempDir`s move
    // into the spawned tasks) so the scan-count expectation is known.
    let roots_a = service
        .skill_roots_for_config(
            &SkillsLoadInput::new(
                project_a.path().abs(),
                Vec::new(),
                skill_stack(&config_layer_stack),
                bundled_skills_enabled_from_config_stack(&config_layer_stack),
            ),
            Some(Arc::clone(&LOCAL_FS)),
        )
        .await;
    let roots_b = service
        .skill_roots_for_config(
            &SkillsLoadInput::new(
                project_b.path().abs(),
                Vec::new(),
                skill_stack(&config_layer_stack),
                bundled_skills_enabled_from_config_stack(&config_layer_stack),
            ),
            Some(Arc::clone(&LOCAL_FS)),
        )
        .await;
    // Identify roots by the same identity `RootScanCacheKey` uses (path +
    // scope rank + plugin id), so the expectation tracks the real key rather
    // than assuming a path is unique across scopes.
    let distinct: HashSet<_> = roots_a
        .iter()
        .chain(roots_b.iter())
        .map(|root| {
            (
                root.path.clone(),
                scope_rank(root.scope),
                root.plugin_id.clone(),
            )
        })
        .collect();

    let a = {
        let service = Arc::clone(&service);
        let stack = config_layer_stack.clone();
        tokio::spawn(async move {
            skills_for_config_with_stack(&service, &project_a, &stack, &[]).await
        })
    };
    let b = {
        let service = Arc::clone(&service);
        let stack = config_layer_stack.clone();
        tokio::spawn(async move {
            skills_for_config_with_stack(&service, &project_b, &stack, &[]).await
        })
    };

    // Both loads park on their (distinct) repo root walk; wait deterministically
    // for both to arrive so the overlap is proven, not slept for.
    service.wait_for_gated_root_scans(2).await;
    // Open the gate; all blocked leaders resume and the shared roots coalesce.
    let _ = gate.send(true);

    let outcome_a = a.await.expect("load a joins");
    let outcome_b = b.await.expect("load b joins");
    assert!(outcome_a.skills.iter().any(|s| s.name == "project-a"));
    assert!(outcome_b.skills.iter().any(|s| s.name == "project-b"));
    assert!(
        outcome_a
            .skills
            .iter()
            .any(|s| s.name == "shared-user-skill")
    );
    assert!(
        outcome_b
            .skills
            .iter()
            .any(|s| s.name == "shared-user-skill")
    );

    // Distinct full keys: two config loads.
    assert_eq!(service.config_load_count(), 2);

    // Every root must be walked exactly once across both loads: the shared
    // user/system roots are coalesced, and each project's repo root is unique to
    // its load.
    assert_eq!(
        service.root_scan_count(),
        distinct.len(),
        "shared roots must be walked once across concurrent loads (got {} scans for {} distinct roots)",
        service.root_scan_count(),
        distinct.len(),
    );
}

/// The process-wide semaphore must bound concurrent root walks even when
/// several distinct cold loads scan at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 16)]
async fn concurrent_loads_respect_global_root_scan_bound() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    write_user_skill(&codex_home, "shared", "shared-user-skill", "shared");
    let config_layer_stack = config_stack(&codex_home, "");
    let service = Arc::new(SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    ));
    // Each project has its own repo root, so the loads share the user/system
    // roots but each adds a distinct root: enough independent roots to exceed
    // the global bound if it were not enforced.
    let projects: Vec<TempDir> = (0..8)
        .map(|index| {
            let project = tempfile::tempdir().expect("tempdir");
            write_repo_skill(&project, &format!("project-{index}"));
            project
        })
        .collect();

    let mut handles = Vec::new();
    for project in &projects {
        let service = Arc::clone(&service);
        let stack = config_layer_stack.clone();
        let cwd = project.path().abs();
        handles.push(tokio::spawn(async move {
            let input = SkillsLoadInput::new(
                cwd,
                Vec::new(),
                skill_stack(&stack),
                bundled_skills_enabled_from_config_stack(&stack),
            );
            service
                .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
                .await
        }));
    }
    for handle in handles {
        handle.await.expect("load joins");
    }

    assert!(
        service.root_scan_peak() <= ROOT_SCAN_GLOBAL_CONCURRENCY,
        "concurrent root walks ({}) must never exceed the global bound ({})",
        service.root_scan_peak(),
        ROOT_SCAN_GLOBAL_CONCURRENCY,
    );
    // No lower-bound sanity here: the semaphore is process-wide and shared with
    // other parallel tests, so this instance's peak can legitimately stay low
    // under cross-test contention. The `<= bound` invariant is the real
    // guarantee and still fails loudly if the semaphore is removed (verified
    // separately by a reverse check), while the overlap itself is proven
    // deterministically in `concurrent_distinct_keys_share_root_single_flight`.
}
