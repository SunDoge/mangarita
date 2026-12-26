//! Per-session accounting, independent of cancellation of UI work.
use serde_json::Value;
#[derive(Debug, Clone, Default)]
pub struct UsageTotals {
    pub requests: u64,
    pub failed: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub reported_cost: f64,
    pub unpriced: u64,
    pub unmetered: u64,
}
impl UsageTotals {
    pub fn record(&mut self, usage: Option<&Value>, failed: bool) {
        self.requests += 1;
        self.failed += u64::from(failed);
        let count = |field: &str| usage.and_then(|v| v[field].as_u64());
        let cached = usage
            .and_then(|v| v["prompt_tokens_details"]["cached_tokens"].as_u64())
            .or_else(|| count("cache_read_input_tokens"))
            .unwrap_or(0);
        // Messages reports cache reads and writes separately from uncached input.
        let input = count("prompt_tokens").or_else(|| {
            count("input_tokens").map(|tokens| {
                tokens
                    .saturating_add(cached)
                    .saturating_add(count("cache_creation_input_tokens").unwrap_or(0))
            })
        });
        let output = count("completion_tokens").or_else(|| count("output_tokens"));
        self.input_tokens = self.input_tokens.saturating_add(input.unwrap_or(0));
        self.output_tokens = self.output_tokens.saturating_add(output.unwrap_or(0));
        self.unmetered += u64::from(input.is_none() || output.is_none());
        self.cached_tokens = self.cached_tokens.saturating_add(cached);
        match usage
            .and_then(|v| v["cost"].as_f64())
            .filter(|v| v.is_finite() && *v >= 0.)
        {
            Some(cost) => self.reported_cost += cost,
            None => self.unpriced += 1,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_mixed_protocols_and_does_not_double_count_chat_cache_hits() {
        let mut totals = UsageTotals::default();
        totals.record(
            Some(&serde_json::json!({
                "input_tokens":5, "output_tokens":8, "cache_read_input_tokens":12,
                "cache_creation_input_tokens":3
            })),
            false,
        );
        totals.record(Some(&serde_json::json!({
            "prompt_tokens":40, "completion_tokens":6, "prompt_tokens_details":{"cached_tokens":18}
        })), false);
        assert_eq!(totals.input_tokens, 60);
        assert_eq!(totals.output_tokens, 14);
        assert_eq!(totals.cached_tokens, 30);
        assert_eq!(totals.unmetered, 0);
    }

    #[test]
    fn missing_usage_is_unknown_and_zero_cost_is_valid() {
        let mut totals = UsageTotals::default();
        totals.record(
            Some(&serde_json::json!({"prompt_tokens":10,"completion_tokens":3,"cost":0})),
            false,
        );
        totals.record(None, true);
        assert_eq!(totals.requests, 2);
        assert_eq!(totals.failed, 1);
        assert_eq!(totals.unpriced, 1);
        assert_eq!(totals.unmetered, 1);
        assert_eq!(totals.input_tokens, 10);
    }
}
