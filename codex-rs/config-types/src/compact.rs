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

    /// Derive the compaction trigger purely from the ratio and the model's real
    /// context window. There is no absolute per-model token threshold: the
    /// ratio is the single knob.
    pub fn trigger(self, context_window: Option<i64>) -> Option<AutoCompactTrigger> {
        let context_window = context_window.filter(|limit| *limit > 0)?;
        let token_count = ((context_window as f64) * self.ratio).ceil() as i64;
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
    fn auto_compact_trigger_derives_default_ratio_from_context_window() {
        let trigger = AutoCompactPolicy::resolve(None)
            .unwrap()
            .trigger(Some(272_000))
            .unwrap();

        assert_eq!(trigger.token_count(), 244_800);
        assert!(!trigger.is_reached_by(244_799));
        assert!(trigger.is_reached_by(244_800));
    }

    #[test]
    fn auto_compact_trigger_uses_configured_ratio() {
        assert_eq!(
            AutoCompactPolicy::resolve(Some(0.50))
                .unwrap()
                .trigger(Some(1_001))
                .unwrap()
                .token_count(),
            501
        );
        assert_eq!(
            AutoCompactPolicy::resolve(Some(1.0))
                .unwrap()
                .trigger(Some(1_000))
                .unwrap()
                .token_count(),
            1_000
        );
    }

    #[test]
    fn auto_compact_trigger_requires_a_positive_context_window() {
        let policy = AutoCompactPolicy::default();

        assert_eq!(policy.trigger(None), None);
        assert_eq!(policy.trigger(Some(0)), None);
        assert_eq!(policy.trigger(Some(-1)), None);
    }
}
