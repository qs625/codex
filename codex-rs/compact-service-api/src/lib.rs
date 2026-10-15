use codex_utils_absolute_path::AbsolutePathBuf;
use protocol::models::ResponseItem;

pub const DEFAULT_AUTO_COMPACT_RATIO: f64 = 0.90;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoCompactPolicy {
    ratio: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoCompactTrigger {
    token_count: i64,
}

impl Default for AutoCompactPolicy {
    fn default() -> Self {
        Self {
            ratio: DEFAULT_AUTO_COMPACT_RATIO,
        }
    }
}

impl AutoCompactPolicy {
    pub fn resolve(ratio: Option<f64>) -> Result<Self, String> {
        let policy = Self {
            ratio: ratio.unwrap_or(DEFAULT_AUTO_COMPACT_RATIO),
        };
        policy.validate()?;
        Ok(policy)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.ratio.is_finite() || self.ratio <= 0.0 || self.ratio > 1.0 {
            return Err("model_auto_compact_ratio must be in range (0.0, 1.0]".to_string());
        }
        Ok(())
    }

    pub fn ratio(self) -> f64 {
        self.ratio
    }

    pub fn trigger(
        self,
        auto_compact_token_limit: Option<i64>,
        context_window: Option<i64>,
    ) -> Option<AutoCompactTrigger> {
        let token_count = match auto_compact_token_limit {
            Some(limit) if limit > 0 => limit,
            Some(_) => return None,
            None => {
                let context_window = context_window.filter(|limit| *limit > 0)?;
                ((context_window as f64) * self.ratio).ceil() as i64
            }
        };
        Some(AutoCompactTrigger { token_count })
    }
}

impl AutoCompactTrigger {
    pub fn token_count(self) -> i64 {
        self.token_count
    }

    pub fn is_reached_by(self, total_usage_tokens: i64) -> bool {
        total_usage_tokens >= self.token_count
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompactMemoryBundle {
    pub snapshots: Vec<CompactMemorySnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactReplacementFile {
    pub path: AbsolutePathBuf,
    pub role: CompactMemoryRole,
    pub label: Option<String>,
    pub token_limit: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactMemoryRole {
    CurrentWork,
    ProjectUnderstanding,
    UserPreferences,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactMemorySnapshot {
    pub role: CompactMemoryRole,
    pub label: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReplacementHistoryInput {
    pub initial_context: Vec<ResponseItem>,
    pub memory_bundle: CompactMemoryBundle,
    pub recent_real_user_messages: Vec<String>,
    pub final_output: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_compact_policy_resolves_default_and_override() {
        assert_eq!(AutoCompactPolicy::resolve(None).unwrap().ratio(), 0.90);
        assert_eq!(
            AutoCompactPolicy::resolve(Some(0.62)).unwrap().ratio(),
            0.62
        );
    }

    #[test]
    fn auto_compact_policy_rejects_invalid_ratios() {
        for ratio in [0.0, -0.1, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1.1] {
            let err =
                AutoCompactPolicy::resolve(Some(ratio)).expect_err("invalid ratio should fail");
            assert_eq!(err, "model_auto_compact_ratio must be in range (0.0, 1.0]");
        }
        assert!(AutoCompactPolicy::resolve(Some(1.0)).is_ok());
    }

    #[test]
    fn auto_compact_trigger_uses_explicit_limit_as_absolute_threshold() {
        let policy = AutoCompactPolicy::resolve(Some(0.50)).unwrap();
        let trigger = policy.trigger(Some(200_000), Some(272_000)).unwrap();

        assert_eq!(trigger.token_count(), 200_000);
        assert!(!trigger.is_reached_by(199_999));
        assert!(trigger.is_reached_by(200_000));
    }

    #[test]
    fn auto_compact_trigger_derives_default_ratio_from_context_window() {
        let trigger = AutoCompactPolicy::resolve(None)
            .unwrap()
            .trigger(None, Some(272_000))
            .unwrap();

        assert_eq!(trigger.token_count(), 244_800);
        assert!(!trigger.is_reached_by(244_799));
        assert!(trigger.is_reached_by(244_800));
    }

    #[test]
    fn auto_compact_trigger_uses_ratio_only_for_context_fallback() {
        assert_eq!(
            AutoCompactPolicy::resolve(Some(0.50))
                .unwrap()
                .trigger(None, Some(1_001))
                .unwrap()
                .token_count(),
            501
        );
        assert_eq!(
            AutoCompactPolicy::resolve(Some(1.0))
                .unwrap()
                .trigger(None, Some(1_000))
                .unwrap()
                .token_count(),
            1_000
        );
    }

    #[test]
    fn auto_compact_trigger_requires_a_positive_limit_or_context_window() {
        let policy = AutoCompactPolicy::default();

        assert_eq!(policy.trigger(None, None), None);
        assert_eq!(policy.trigger(Some(0), Some(1_000)), None);
        assert_eq!(policy.trigger(Some(-1), Some(1_000)), None);
        assert_eq!(policy.trigger(None, Some(0)), None);
        assert_eq!(policy.trigger(None, Some(-1)), None);
    }
}
