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
        let input = usage.and_then(|v| v["prompt_tokens"].as_u64());
        let output = usage.and_then(|v| v["completion_tokens"].as_u64());
        self.input_tokens += input.unwrap_or(0);
        self.output_tokens += output.unwrap_or(0);
        self.unmetered += u64::from(input.is_none() || output.is_none());
        self.cached_tokens += usage
            .and_then(|v| v["prompt_tokens_details"]["cached_tokens"].as_u64())
            .unwrap_or(0);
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
