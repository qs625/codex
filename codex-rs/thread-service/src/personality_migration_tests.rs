use super::*;
use pretty_assertions::assert_eq;
use protocol::ThreadId;
use protocol::protocol::EventMsg;
use protocol::protocol::RolloutItem;
use protocol::protocol::RolloutLine;
use protocol::protocol::SessionMeta;
use protocol::protocol::SessionMetaLine;
use protocol::protocol::SessionSource;
use protocol::protocol::UserMessageEvent;
use rollout::ARCHIVED_SESSIONS_SUBDIR;
use rollout::SESSIONS_SUBDIR;
use tempfile::TempDir;
use tokio::io::AsyncWriteExt;

const TEST_TIMESTAMP: &str = "2025-01-01T00-00-00";

async fn read_config_toml(codex_home: &Path) -> io::Result<ConfigToml> {
    let contents = tokio::fs::read_to_string(codex_home.join("config.toml")).await?;
    toml::from_str(&contents).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

async fn maybe_migrate_personality_for_test(
    codex_home: &Path,
    config_toml: &ConfigToml,
) -> io::Result<PersonalityMigrationStatus> {
    let store = thread_store::LocalThreadStore::new(
        thread_store::LocalThreadStoreConfig {
            codex_home: codex_home.to_path_buf(),
            sqlite_home: codex_home.to_path_buf(),
            default_model_provider_id: "openai".to_string(),
        },
        /*state_db*/ None,
    );
    maybe_migrate_personality(codex_home, config_toml, &store).await
}

async fn write_session_with_user_event(codex_home: &Path) -> io::Result<()> {
    let thread_id = ThreadId::new();
    let dir = codex_home
        .join(SESSIONS_SUBDIR)
        .join("2025")
        .join("01")
        .join("01");
    write_rollout_with_user_event(&dir, thread_id).await
}

async fn write_archived_session_with_user_event(codex_home: &Path) -> io::Result<()> {
    let thread_id = ThreadId::new();
    let dir = codex_home.join(ARCHIVED_SESSIONS_SUBDIR);
    write_rollout_with_user_event(&dir, thread_id).await
}

async fn write_rollout_with_user_event(dir: &Path, thread_id: ThreadId) -> io::Result<()> {
    tokio::fs::create_dir_all(&dir).await?;
    let file_path = dir.join(format!("rollout-{TEST_TIMESTAMP}-{thread_id}.jsonl"));
    let mut file = tokio::fs::File::create(&file_path).await?;

    let session_meta = SessionMetaLine {
        meta: SessionMeta {
            id: thread_id,
            forked_from_id: None,
            timestamp: TEST_TIMESTAMP.to_string(),
            cwd: std::path::PathBuf::from("."),
            originator: "test_originator".to_string(),
            cli_version: "test_version".to_string(),
            source: SessionSource::Cli,
            thread_source: None,
            root_thread_mode: None,
            agent_path: None,
            agent_nickname: None,
            agent_role: None,
            model_provider: None,
            base_instructions: None,
            dynamic_tools: None,
            memory_mode: None,
            subscriptions: None,
            external_reconnect: None,
        },
        git: None,
    };
    let meta_line = RolloutLine {
        timestamp: TEST_TIMESTAMP.to_string(),
        item: RolloutItem::SessionMeta(session_meta),
    };
    let user_event = RolloutLine {
        timestamp: TEST_TIMESTAMP.to_string(),
        item: RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "hello".to_string(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        })),
    };

    file.write_all(format!("{}\n", serde_json::to_string(&meta_line)?).as_bytes())
        .await?;
    file.write_all(format!("{}\n", serde_json::to_string(&user_event)?).as_bytes())
        .await?;
    Ok(())
}

#[tokio::test]
async fn applies_when_sessions_exist_and_no_personality() -> io::Result<()> {
    let temp = TempDir::new()?;
    write_session_with_user_event(temp.path()).await?;

    let config_toml = ConfigToml::default();
    let status = maybe_migrate_personality_for_test(temp.path(), &config_toml).await?;

    assert_eq!(status, PersonalityMigrationStatus::Applied);
    assert!(temp.path().join(PERSONALITY_MIGRATION_FILENAME).exists());

    let persisted = read_config_toml(temp.path()).await?;
    assert_eq!(persisted.personality, Some(Personality::Pragmatic));
    Ok(())
}

#[tokio::test]
async fn applies_when_only_archived_sessions_exist_and_no_personality() -> io::Result<()> {
    let temp = TempDir::new()?;
    write_archived_session_with_user_event(temp.path()).await?;

    let config_toml = ConfigToml::default();
    let status = maybe_migrate_personality_for_test(temp.path(), &config_toml).await?;

    assert_eq!(status, PersonalityMigrationStatus::Applied);
    assert!(temp.path().join(PERSONALITY_MIGRATION_FILENAME).exists());

    let persisted = read_config_toml(temp.path()).await?;
    assert_eq!(persisted.personality, Some(Personality::Pragmatic));
    Ok(())
}

#[tokio::test]
async fn skips_when_marker_exists() -> io::Result<()> {
    let temp = TempDir::new()?;
    create_marker(&temp.path().join(PERSONALITY_MIGRATION_FILENAME)).await?;

    let config_toml = ConfigToml::default();
    let status = maybe_migrate_personality_for_test(temp.path(), &config_toml).await?;

    assert_eq!(status, PersonalityMigrationStatus::SkippedMarker);
    assert!(!temp.path().join("config.toml").exists());
    Ok(())
}

#[tokio::test]
async fn skips_when_personality_explicit() -> io::Result<()> {
    let temp = TempDir::new()?;
    ConfigEditsBuilder::new(temp.path())
        .set_personality(Some(Personality::Friendly))
        .apply()
        .await
        .map_err(|err| io::Error::other(format!("failed to write config: {err}")))?;

    let config_toml = read_config_toml(temp.path()).await?;
    let status = maybe_migrate_personality_for_test(temp.path(), &config_toml).await?;

    assert_eq!(
        status,
        PersonalityMigrationStatus::SkippedExplicitPersonality
    );
    assert!(temp.path().join(PERSONALITY_MIGRATION_FILENAME).exists());

    let persisted = read_config_toml(temp.path()).await?;
    assert_eq!(persisted.personality, Some(Personality::Friendly));
    Ok(())
}

#[tokio::test]
async fn skips_when_no_sessions() -> io::Result<()> {
    let temp = TempDir::new()?;
    let config_toml = ConfigToml::default();
    let status = maybe_migrate_personality_for_test(temp.path(), &config_toml).await?;

    assert_eq!(status, PersonalityMigrationStatus::SkippedNoSessions);
    assert!(temp.path().join(PERSONALITY_MIGRATION_FILENAME).exists());
    assert!(!temp.path().join("config.toml").exists());
    Ok(())
}
