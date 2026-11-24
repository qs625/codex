use super::*;
use config_service::profile_toml::ConfigProfile;

fn workspace_goals(workspace: &std::path::Path) -> std::path::PathBuf {
    workspace.join(".morpheus").join("goals")
}

fn user_goals(codex_home: &TempDir) -> std::path::PathBuf {
    codex_home.path().join("goals")
}

#[tokio::test]
async fn goal_prompt_prefers_exact_workspace_then_user_home() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    let workspace = codex_home.path().join("workspace").join("nested");
    std::fs::create_dir_all(&workspace)?;
    std::fs::create_dir_all(workspace_goals(&workspace))?;
    std::fs::create_dir_all(user_goals(&codex_home))?;

    let ancestor = codex_home.path().join("workspace").join(".morpheus").join("goals");
    std::fs::create_dir_all(&ancestor)?;
    std::fs::write(ancestor.join("continuation.md"), "ancestor must not win")?;
    std::fs::write(
        workspace_goals(&workspace).join("continuation.md"),
        "  workspace prompt  ",
    )?;
    std::fs::write(
        user_goals(&codex_home).join("continuation.md"),
        "  user prompt  ",
    )?;

    let cwd = workspace.abs();
    let resolved = Config::resolve_goal_prompt_file(
        LOCAL_FS.as_ref(),
        "continuation.md",
        None,
        Some(&cwd),
        &codex_home.abs(),
    )
    .await?;
    let workspace_file = workspace_goals(&workspace).join("continuation.md");
    assert_eq!(
        resolved,
        Some((
            "workspace prompt".to_string(),
            GoalPromptSource::WorkspaceFile(workspace_file.abs()),
        ))
    );

    std::fs::remove_file(workspace_goals(&workspace).join("continuation.md"))?;
    let resolved = Config::resolve_goal_prompt_file(
        LOCAL_FS.as_ref(),
        "continuation.md",
        None,
        Some(&cwd),
        &codex_home.abs(),
    )
    .await?;
    assert_eq!(
        resolved,
        Some((
            "user prompt".to_string(),
            GoalPromptSource::UserFile(user_goals(&codex_home).join("continuation.md").abs()),
        ))
    );
    Ok(())
}

#[tokio::test]
async fn goal_prompt_missing_everywhere_reports_no_override() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    let workspace = codex_home.path().join("workspace");
    std::fs::create_dir_all(&workspace)?;

    let resolved = Config::resolve_goal_prompt_file(
        LOCAL_FS.as_ref(),
        "budget_limit.md",
        None,
        Some(&workspace.abs()),
        &codex_home.abs(),
    )
    .await?;
    assert_eq!(resolved, None);
    Ok(())
}

#[tokio::test]
async fn empty_goal_prompt_files_fall_back_like_missing() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    let workspace = codex_home.path().join("workspace");
    std::fs::create_dir_all(workspace_goals(&workspace))?;
    std::fs::create_dir_all(user_goals(&codex_home))?;
    std::fs::write(workspace_goals(&workspace).join("objective_updated.md"), "   ")?;
    std::fs::write(user_goals(&codex_home).join("objective_updated.md"), "\n\t ")?;

    let resolved = Config::resolve_goal_prompt_file(
        LOCAL_FS.as_ref(),
        "objective_updated.md",
        None,
        Some(&workspace.abs()),
        &codex_home.abs(),
    )
    .await?;
    assert_eq!(resolved, None);
    Ok(())
}

#[tokio::test]
async fn goal_prompt_read_error_surfaces_instead_of_falling_back() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    let workspace = codex_home.path().join("workspace");
    std::fs::create_dir_all(&workspace)?;
    // A directory where the prompt file is expected makes the read fail with
    // something other than NotFound/empty.
    std::fs::create_dir_all(workspace_goals(&workspace).join("continuation.md"))?;

    let err = Config::resolve_goal_prompt_file(
        LOCAL_FS.as_ref(),
        "continuation.md",
        None,
        Some(&workspace.abs()),
        &codex_home.abs(),
    )
    .await
    .expect_err("unreadable goal prompt file must not silently fall back");
    assert!(
        err.to_string().contains("workspace goal prompt file"),
        "unexpected error: {err}"
    );
    Ok(())
}

#[tokio::test]
async fn goal_prompt_without_cwd_still_uses_user_home() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    std::fs::create_dir_all(user_goals(&codex_home))?;
    std::fs::write(
        user_goals(&codex_home).join("continuation.md"),
        "user only",
    )?;

    let resolved =
        Config::resolve_goal_prompt_file(
            LOCAL_FS.as_ref(),
            "continuation.md",
            None,
            None,
            &codex_home.abs(),
        )
            .await?;
    assert_eq!(
        resolved,
        Some((
            "user only".to_string(),
            GoalPromptSource::UserFile(user_goals(&codex_home).join("continuation.md").abs()),
        ))
    );
    Ok(())
}

#[tokio::test]
async fn explicit_goal_prompt_dir_scopes_all_three_messages() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    let workspace = codex_home.path().join("workspace");
    std::fs::create_dir_all(workspace_goals(&workspace))?;
    std::fs::create_dir_all(user_goals(&codex_home))?;
    std::fs::write(
        workspace_goals(&workspace).join("continuation.md"),
        "workspace prompt",
    )?;
    std::fs::write(
        user_goals(&codex_home).join("continuation.md"),
        "user prompt",
    )?;

    let explicit_dir = codex_home.path().join("explicit-goals");
    std::fs::create_dir_all(&explicit_dir)?;
    std::fs::write(explicit_dir.join("continuation.md"), "  explicit prompt  ")?;
    let explicit_dir = explicit_dir.abs();

    let resolved = Config::resolve_goal_prompt_file(
        LOCAL_FS.as_ref(),
        "continuation.md",
        Some(&explicit_dir),
        Some(&workspace.abs()),
        &codex_home.abs(),
    )
    .await?;
    assert_eq!(
        resolved,
        Some((
            "explicit prompt".to_string(),
            GoalPromptSource::ExplicitDir(explicit_dir.clone()),
        ))
    );

    // A message the explicit dir does not provide must not silently borrow a
    // workspace or user file: it falls back to the embedded default instead.
    let resolved = Config::resolve_goal_prompt_file(
        LOCAL_FS.as_ref(),
        "budget_limit.md",
        Some(&explicit_dir),
        Some(&workspace.abs()),
        &codex_home.abs(),
    )
    .await?;
    assert_eq!(resolved, None);
    Ok(())
}

#[tokio::test]
async fn explicit_goal_prompt_dir_read_error_surfaces() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    let workspace = codex_home.path().join("workspace");
    std::fs::create_dir_all(&workspace)?;
    let explicit_dir = codex_home.path().join("explicit-goals");
    std::fs::create_dir_all(explicit_dir.join("continuation.md"))?;

    let err = Config::resolve_goal_prompt_file(
        LOCAL_FS.as_ref(),
        "continuation.md",
        Some(&explicit_dir.abs()),
        Some(&workspace.abs()),
        &codex_home.abs(),
    )
    .await
    .expect_err("unreadable explicit goal prompt file must surface");
    assert!(
        err.to_string().contains("experimental goal prompt file"),
        "unexpected error: {err}"
    );
    Ok(())
}

#[tokio::test]
async fn explicit_goal_prompt_path_pointing_at_a_file_is_rejected() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    let workspace = codex_home.path().join("workspace");
    std::fs::create_dir_all(&workspace)?;
    let not_a_dir = codex_home.path().join("goal_prompts.md");
    std::fs::write(&not_a_dir, "single file")?;

    let err = Config::resolve_goal_prompt_file(
        LOCAL_FS.as_ref(),
        "continuation.md",
        Some(&not_a_dir.abs()),
        Some(&workspace.abs()),
        &codex_home.abs(),
    )
    .await
    .expect_err("a file where a directory is expected must be rejected");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    assert!(
        err.to_string().contains("must be a directory"),
        "unexpected error: {err}"
    );
    Ok(())
}

#[tokio::test]
async fn config_toml_goal_prompt_dir_reaches_runtime_config() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    let workspace = codex_home.path().join("workspace");
    std::fs::create_dir_all(&workspace)?;
    let goals_dir = codex_home.path().join("explicit-goals");
    std::fs::create_dir_all(&goals_dir)?;

    let config = Config::load_from_base_config_with_overrides(
        ConfigToml {
            experimental_goal_prompt_file: Some(goals_dir.abs()),
            ..Default::default()
        },
        ConfigOverrides {
            cwd: Some(workspace),
            ..Default::default()
        },
        codex_home.abs(),
    )
    .await?;

    assert_eq!(config.goal_prompt_dir, Some(goals_dir.abs()));
    Ok(())
}

#[tokio::test]
async fn profile_goal_prompt_dir_overrides_global() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    let workspace = codex_home.path().join("workspace");
    std::fs::create_dir_all(&workspace)?;
    let global_dir = codex_home.path().join("global-goals");
    let profile_dir = codex_home.path().join("profile-goals");
    std::fs::create_dir_all(&global_dir)?;
    std::fs::create_dir_all(&profile_dir)?;

    let mut cfg = ConfigToml {
        experimental_goal_prompt_file: Some(global_dir.abs()),
        ..Default::default()
    };
    cfg.profiles.insert(
        "goals".to_string(),
        ConfigProfile {
            experimental_goal_prompt_file: Some(profile_dir.abs()),
            ..Default::default()
        },
    );

    let config = Config::load_from_base_config_with_overrides(
        cfg,
        ConfigOverrides {
            cwd: Some(workspace),
            config_profile: Some("goals".to_string()),
            ..Default::default()
        },
        codex_home.abs(),
    )
    .await?;

    assert_eq!(config.goal_prompt_dir, Some(profile_dir.abs()));
    Ok(())
}
