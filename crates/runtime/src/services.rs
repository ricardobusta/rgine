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
}

impl ServiceConfig {
    pub(crate) fn is_empty(&self) -> bool {
        self.rewarded_ads.is_none()
    }

    pub(crate) fn validate_callbacks(&self, callbacks: &[ServiceResult]) -> Result<()> {
        ensure!(
            callbacks.len() <= MAX_CALLBACKS,
            "too many service callbacks"
        );
        ensure!(
            callbacks.is_empty() || self.rewarded_ads == Some(RewardProvider::Fake),
            "scripted service input requires the fake reward provider"
        );
        for result in callbacks {
            validate_attempt(&result.attempt)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    RewardedAds,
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
    attempt: String,
    accepted: bool,
}

#[derive(Default)]
pub(crate) struct Services {
    pending: Option<PendingReward>,
    used: BTreeSet<String>,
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
}

impl Services {
    pub(crate) fn process(&self, callbacks: &[ServiceResult]) -> ServiceStep {
        let mut pending = self.pending.clone();
        let mut events = Vec::new();
        for result in callbacks {
            let Some(request) = pending
                .as_mut()
                .filter(|request| request.attempt == result.attempt)
            else {
                continue;
            };
            match result.status {
                RewardStatus::Accepted if request.accepted => continue,
                RewardStatus::Accepted => request.accepted = true,
                RewardStatus::Confirmed if !request.accepted => continue,
                _ => pending = None,
            }
            events.push(result.clone());
        }
        ServiceStep { pending, events }
    }

    pub(crate) fn validate_request(
        &self,
        step: &ServiceStep,
        request: &ServiceRequest,
    ) -> Result<()> {
        validate_attempt(&request.attempt)?;
        ensure!(
            step.pending.is_none(),
            "a rewarded ad request is already in progress"
        );
        ensure!(
            !self.used.contains(&request.attempt),
            "reused service attempt ID"
        );
        ensure!(
            self.used.len() < MAX_ATTEMPTS,
            "session reward attempt limit reached"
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
        if let Some(request) = request {
            self.used.insert(request.attempt.clone());
            self.pending = Some(PendingReward {
                attempt: request.attempt,
                accepted: false,
            });
        }
    }

    pub(crate) fn report(&self) -> Value {
        json!({"rewardedAds":self.pending})
    }
}
