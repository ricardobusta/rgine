//! Capability state shared by hosts and deterministic replays.
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const MAX_ATTEMPTS: usize = 4096;
const MAX_CALLBACKS: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RewardProvider {
    Fake,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServiceConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rewarded_ads: Option<RewardProvider>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_prompts: Option<RewardProvider>,
}

impl ServiceConfig {
    pub(crate) fn is_empty(&self) -> bool {
        self.rewarded_ads.is_none() && self.review_prompts.is_none()
    }

    pub(crate) fn validate_callbacks(&self, callbacks: &[ServiceResult]) -> Result<()> {
        ensure!(
            callbacks.len() <= MAX_CALLBACKS,
            "too many service callbacks"
        );
        for result in callbacks {
            validate_attempt(&result.attempt)?;
            ensure!(
                self.provider(result.capability) == Some(RewardProvider::Fake),
                "scripted service input requires a configured fake provider"
            );
            ensure!(
                result.capability != Capability::ReviewPrompts
                    || result.status != RewardStatus::Confirmed,
                "review prompts cannot confirm a reward"
            );
        }
        Ok(())
    }

    pub(crate) fn provider(&self, capability: Capability) -> Option<RewardProvider> {
        match capability {
            Capability::RewardedAds => self.rewarded_ads,
            Capability::ReviewPrompts => self.review_prompts,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    RewardedAds,
    ReviewPrompts,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServiceRequest {
    pub capability: Capability,
    pub attempt: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServiceResult {
    pub capability: Capability,
    pub attempt: String,
    pub status: RewardStatus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RewardStatus {
    Accepted,
    Confirmed,
    Closed,
    Cancelled,
    Failed,
    Unavailable,
}

#[derive(Clone, Serialize)]
struct PendingReward {
    capability: Capability,
    attempt: String,
    accepted: bool,
}

#[derive(Default)]
pub(crate) struct Services {
    pending: Option<PendingReward>,
    used: BTreeSet<String>,
    diagnostics: Diagnostics,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Diagnostics {
    ignored_callbacks: u64,
    last_callback: Option<CallbackDiagnostic>,
}

#[derive(Clone, Serialize)]
struct CallbackDiagnostic {
    capability: Capability,
    attempt: String,
    status: RewardStatus,
    outcome: &'static str,
    reason: Option<&'static str>,
}

fn validate_attempt(attempt: &str) -> Result<()> {
    ensure!(
        crate::project::valid_id(attempt),
        "invalid service attempt ID"
    );
    Ok(())
}

pub(crate) struct ServiceStep {
    pending: Option<PendingReward>,
    pub(crate) events: Vec<ServiceResult>,
    diagnostics: Diagnostics,
}

impl Services {
    pub(crate) fn process(&self, callbacks: &[ServiceResult]) -> ServiceStep {
        let mut pending = self.pending.clone();
        let mut events = Vec::new();
        let mut diagnostics = self.diagnostics.clone();
        for result in callbacks {
            let Some(request) = pending.as_mut().filter(|request| {
                request.attempt == result.attempt && request.capability == result.capability
            }) else {
                diagnostics.record(result, Some("no_pending_attempt"));
                continue;
            };
            match result.status {
                RewardStatus::Accepted if request.accepted => {
                    diagnostics.record(result, Some("already_accepted"));
                    continue;
                }
                RewardStatus::Accepted => request.accepted = true,
                RewardStatus::Confirmed if !request.accepted => {
                    diagnostics.record(result, Some("acceptance_required"));
                    continue;
                }
                _ => pending = None,
            }
            diagnostics.record(result, None);
            events.push(result.clone());
        }
        ServiceStep {
            pending,
            events,
            diagnostics,
        }
    }

    pub(crate) fn validate_request(
        &self,
        step: &ServiceStep,
        request: &ServiceRequest,
    ) -> Result<()> {
        validate_attempt(&request.attempt)?;
        ensure!(
            step.pending.is_none(),
            "a service request is already in progress"
        );
        ensure!(
            !self.used.contains(&request.attempt),
            "reused service attempt ID"
        );
        ensure!(
            self.used.len() < MAX_ATTEMPTS,
            "session service attempt limit reached"
        );
        Ok(())
    }

    pub(crate) fn commit(
        &mut self,
        step: ServiceStep,
        request: Option<ServiceRequest>,
        left_scene: bool,
    ) {
        self.pending = if left_scene { None } else { step.pending };
        self.diagnostics = step.diagnostics;
        if let Some(request) = request {
            self.used.insert(request.attempt.clone());
            self.pending = Some(PendingReward {
                capability: request.capability,
                attempt: request.attempt,
                accepted: false,
            });
        }
    }

    pub(crate) fn last_callback(&self) -> Option<String> {
        let callback = self.diagnostics.last_callback.as_ref()?;
        let name = |value: Value| value.as_str().unwrap_or_default().to_owned();
        let reason = callback.reason.map(|reason| format!(": {reason}"));
        Some(format!(
            "{}: {} ({}{})",
            name(json!(callback.capability)),
            name(json!(callback.status)),
            callback.outcome,
            reason.unwrap_or_default()
        ))
    }

    pub(crate) fn report(&self, config: &ServiceConfig) -> Value {
        json!({
            "rewardedAds": self.pending.as_ref().filter(|p| p.capability == Capability::RewardedAds),
            "reviewPrompts": self.pending.as_ref().filter(|p| p.capability == Capability::ReviewPrompts),
            "providers": {"rewardedAds":config.rewarded_ads, "reviewPrompts":config.review_prompts},
            "diagnostics":self.diagnostics,
        })
    }
}

impl Diagnostics {
    fn record(&mut self, result: &ServiceResult, reason: Option<&'static str>) {
        if reason.is_some() {
            self.ignored_callbacks = self.ignored_callbacks.saturating_add(1);
        }
        self.last_callback = Some(CallbackDiagnostic {
            capability: result.capability,
            attempt: result.attempt.clone(),
            status: result.status,
            outcome: if reason.is_some() {
                "ignored"
            } else {
                "delivered"
            },
            reason,
        });
    }
}
