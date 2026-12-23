//! Research team/role registry, job admission, pure Market-Clock scheduling, and
//! shared cross-team report contracts (`FR-BOT-01`, `02`, `04`, `05`, PRD Bab 7.4, ROADMAP B-07).
//!
//! Core invariants:
//! - Research teams NEVER hold order/execution permissions (`TeamPermission` has no order variant,
//!   and parsing any order-like permission fails closed).
//! - Jobs for unregistered, inactive, out-of-scope, over-limit, or bypass-attempting teams are
//!   rejected with structured reasons and recorded in the admission audit ledger.
//! - Pure scheduling (`schedule_team_work`) uses an explicit `MarketClockAssessment` and `now`
//!   instant (zero system clock): closed/holiday -> `PrepareOnly`, missing calendar
//!   (`deferred_no_provider`) -> `Defer`, never assumed `Open`.
//! - Shared reports (`SharedTeamReport`) use one uniform contract across Equity, Forex, and Crypto
//!   and require valid non-empty reasons, sources, evidence refs, expiry, and SHA-256 payload hash.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::calendar::MarketClockAssessment;
use crate::decision::EvidenceItem;
use crate::error::{DomainError, DomainResult};
use crate::identity::MarketClass;
use crate::job::canonical_json_string;
use crate::quality::Availability;

pub const SHARED_TEAM_REPORT_VERSION: &str = "shared-team-report-v1";
pub const MAX_TEAM_ID_CHARS: usize = 64;

fn valid_id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')
}

/// Non-execution role of a registered worker/team (`FR-BOT-01`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeamRole {
    ResearchTeam,
    DiscoveryWorker,
    SaksiEvaluator,
    DataCollector,
}

impl TeamRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ResearchTeam => "research_team",
            Self::DiscoveryWorker => "discovery_worker",
            Self::SaksiEvaluator => "saksi_evaluator",
            Self::DataCollector => "data_collector",
        }
    }

    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw.trim() {
            "research_team" => Ok(Self::ResearchTeam),
            "discovery_worker" => Ok(Self::DiscoveryWorker),
            "saksi_evaluator" => Ok(Self::SaksiEvaluator),
            "data_collector" => Ok(Self::DataCollector),
            other => Err(DomainError::ValidationError(format!(
                "unknown or unsupported team role '{other}'"
            ))),
        }
    }
}

/// Permissions grantable to a research team. Intentionally contains ZERO order/execution
/// variants (`FR-BOT-01`, owner decision 3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeamPermission {
    ReadMarketData,
    RunResearch,
    PublishReport,
    EvaluateSaksi,
    RecordTicks,
}

impl TeamPermission {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ReadMarketData => "read_market_data",
            Self::RunResearch => "run_research",
            Self::PublishReport => "publish_report",
            Self::EvaluateSaksi => "evaluate_saksi",
            Self::RecordTicks => "record_ticks",
        }
    }

    /// Parses a permission string fail-closed; explicitly rejects any order/execution permission.
    pub fn parse(raw: &str) -> DomainResult<Self> {
        let norm = raw.trim().to_ascii_lowercase();
        if norm.contains("order") || norm.contains("execut") || norm.contains("trade") {
            return Err(DomainError::ValidationError(format!(
                "permission '{raw}' is forbidden: research teams never have order/execution permissions (FR-BOT-01)"
            )));
        }
        match norm.as_str() {
            "read_market_data" => Ok(Self::ReadMarketData),
            "run_research" => Ok(Self::RunResearch),
            "publish_report" => Ok(Self::PublishReport),
            "evaluate_saksi" => Ok(Self::EvaluateSaksi),
            "record_ticks" => Ok(Self::RecordTicks),
            other => Err(DomainError::ValidationError(format!(
                "unknown team permission '{other}'"
            ))),
        }
    }
}

/// Team lifecycle state (`registered` / `active` / `paused` / `retired`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeamLifecycle {
    Registered,
    Active,
    Paused,
    Retired,
}

impl TeamLifecycle {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Registered => "registered",
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Retired => "retired",
        }
    }

    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw.trim() {
            "registered" => Ok(Self::Registered),
            "active" => Ok(Self::Active),
            "paused" => Ok(Self::Paused),
            "retired" => Ok(Self::Retired),
            other => Err(DomainError::ValidationError(format!(
                "unknown team lifecycle '{other}'"
            ))),
        }
    }
}

/// How a worker/job was invoked (PRD Bab 7.4: direct user call uses the exact same
/// input/output contract and provenance as controller-dispatched jobs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvocationMode {
    Controller,
    DirectUser,
}

impl InvocationMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Controller => "controller",
            Self::DirectUser => "direct_user",
        }
    }

    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw.trim() {
            "controller" => Ok(Self::Controller),
            "direct_user" => Ok(Self::DirectUser),
            other => Err(DomainError::ValidationError(format!(
                "unknown invocation_mode '{other}'"
            ))),
        }
    }
}

/// Registered research team/worker metadata and resource envelope (`FR-BOT-01`, `04`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamRecord {
    pub team_id: String,
    pub role: TeamRole,
    pub market_class: MarketClass,
    pub allowed_venues: Vec<String>,
    pub allowed_instruments: Vec<String>,
    pub permissions: Vec<TeamPermission>,
    pub lifecycle: TeamLifecycle,
    pub rules_version: String,
    pub max_concurrent_jobs: u32,
    pub last_heartbeat_at: Option<DateTime<Utc>>,
    pub registered_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl TeamRecord {
    pub fn validate(&self) -> DomainResult<()> {
        let id = self.team_id.trim();
        if id.is_empty()
            || id != self.team_id
            || id.len() > MAX_TEAM_ID_CHARS
            || !id.chars().all(valid_id_char)
        {
            return Err(DomainError::InvalidIdentifier {
                kind: "team_id",
                value: self.team_id.clone(),
            });
        }
        if self.allowed_venues.is_empty() || self.allowed_venues.iter().any(|v| v.trim().is_empty())
        {
            return Err(DomainError::ValidationError(format!(
                "team '{}' must declare at least one non-empty allowed venue",
                self.team_id
            )));
        }
        if self.allowed_instruments.is_empty()
            || self.allowed_instruments.iter().any(|i| i.trim().is_empty())
        {
            return Err(DomainError::ValidationError(format!(
                "team '{}' must declare at least one non-empty allowed instrument",
                self.team_id
            )));
        }
        if self.permissions.is_empty() {
            return Err(DomainError::ValidationError(format!(
                "team '{}' must declare at least one permission",
                self.team_id
            )));
        }
        let unique: BTreeSet<TeamPermission> = self.permissions.iter().copied().collect();
        if unique.len() != self.permissions.len() {
            return Err(DomainError::ValidationError(format!(
                "team '{}' has duplicate permissions",
                self.team_id
            )));
        }
        if self.rules_version.trim().is_empty() {
            return Err(DomainError::ValidationError(format!(
                "team '{}' must declare a non-empty rules_version",
                self.team_id
            )));
        }
        if self.max_concurrent_jobs < 1 {
            return Err(DomainError::ValidationError(format!(
                "team '{}' max_concurrent_jobs must be >= 1, got {}",
                self.team_id, self.max_concurrent_jobs
            )));
        }
        Ok(())
    }
}

/// Request evaluated before a research job is admitted to the queue (`FR-BOT-02`, `04`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchJobAdmissionRequest {
    pub team_id: String,
    pub market_class: MarketClass,
    pub venue_id: String,
    pub instruments: Vec<String>,
    pub required_permission: TeamPermission,
    /// Must always be `false`; any attempt to bypass Event Gate or Risk Engine is rejected (`FR-BOT-02`).
    pub bypass_event_or_risk: bool,
    pub invocation_mode: InvocationMode,
    pub requester: String,
}

/// Outcome of pure job admission validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum JobAdmissionDecision {
    Admitted,
    Rejected { reason_code: String, detail: String },
}

pub const ADMISSION_REJECT_BYPASS_FORBIDDEN: &str = "manager_bypass_forbidden";
pub const ADMISSION_REJECT_TEAM_UNREGISTERED: &str = "team_not_registered";
pub const ADMISSION_REJECT_TEAM_INACTIVE: &str = "team_not_active";
pub const ADMISSION_REJECT_MARKET_CLASS: &str = "market_class_out_of_scope";
pub const ADMISSION_REJECT_VENUE: &str = "venue_out_of_scope";
pub const ADMISSION_REJECT_INSTRUMENT: &str = "instrument_out_of_scope";
pub const ADMISSION_REJECT_PERMISSION: &str = "permission_denied";
pub const ADMISSION_REJECT_CONCURRENCY_LIMIT: &str = "max_concurrent_jobs_exceeded";

/// Pure job admission validator (`FR-BOT-02`, `FR-BOT-04`).
pub fn validate_job_admission(
    team: Option<&TeamRecord>,
    active_job_count: u32,
    req: &ResearchJobAdmissionRequest,
) -> JobAdmissionDecision {
    if req.bypass_event_or_risk {
        return JobAdmissionDecision::Rejected {
            reason_code: ADMISSION_REJECT_BYPASS_FORBIDDEN.to_string(),
            detail: "manager and workers cannot bypass Event Gate or Risk Engine (FR-BOT-02)"
                .to_string(),
        };
    }

    let Some(team) = team else {
        return JobAdmissionDecision::Rejected {
            reason_code: ADMISSION_REJECT_TEAM_UNREGISTERED.to_string(),
            detail: format!("team '{}' is not registered", req.team_id),
        };
    };

    if team.lifecycle != TeamLifecycle::Active {
        return JobAdmissionDecision::Rejected {
            reason_code: ADMISSION_REJECT_TEAM_INACTIVE.to_string(),
            detail: format!(
                "team '{}' is '{}' (must be 'active' to admit jobs)",
                team.team_id,
                team.lifecycle.as_str()
            ),
        };
    }

    if team.market_class != req.market_class {
        return JobAdmissionDecision::Rejected {
            reason_code: ADMISSION_REJECT_MARKET_CLASS.to_string(),
            detail: format!(
                "team '{}' is scoped to {} and cannot run {} jobs",
                team.team_id,
                team.market_class.as_str(),
                req.market_class.as_str()
            ),
        };
    }

    if !team
        .allowed_venues
        .iter()
        .any(|v| v.eq_ignore_ascii_case(&req.venue_id))
    {
        return JobAdmissionDecision::Rejected {
            reason_code: ADMISSION_REJECT_VENUE.to_string(),
            detail: format!(
                "venue '{}' is outside team '{}' scope",
                req.venue_id, team.team_id
            ),
        };
    }

    // A job must name what it researches; an empty list (or a blank name under a `*` scope)
    // would otherwise skip the instrument scope check below entirely (fail-open, auditor PR #64).
    if req.instruments.is_empty() || req.instruments.iter().any(|i| i.trim().is_empty()) {
        return JobAdmissionDecision::Rejected {
            reason_code: ADMISSION_REJECT_INSTRUMENT.to_string(),
            detail: format!("job for team '{}' names no instrument", team.team_id),
        };
    }

    let allows_all_instruments = team.allowed_instruments.iter().any(|i| i == "*");
    if !allows_all_instruments {
        for inst in &req.instruments {
            if !team
                .allowed_instruments
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(inst))
            {
                return JobAdmissionDecision::Rejected {
                    reason_code: ADMISSION_REJECT_INSTRUMENT.to_string(),
                    detail: format!(
                        "instrument '{}' is outside team '{}' scope",
                        inst, team.team_id
                    ),
                };
            }
        }
    }

    if !team.permissions.contains(&req.required_permission) {
        return JobAdmissionDecision::Rejected {
            reason_code: ADMISSION_REJECT_PERMISSION.to_string(),
            detail: format!(
                "team '{}' lacks required permission '{}'",
                team.team_id,
                req.required_permission.as_str()
            ),
        };
    }

    if active_job_count >= team.max_concurrent_jobs {
        return JobAdmissionDecision::Rejected {
            reason_code: ADMISSION_REJECT_CONCURRENCY_LIMIT.to_string(),
            detail: format!(
                "team '{}' reached max_concurrent_jobs ({}/{})",
                team.team_id, active_job_count, team.max_concurrent_jobs
            ),
        };
    }

    JobAdmissionDecision::Admitted
}

/// Pure scheduling decision driven by Market Clock availability (Decision 3.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ScheduleDecision {
    /// Venue calendar explicitly reports OPEN -> eligible for live research.
    Run,
    /// Market is closed/holiday -> schedule evaluation/preparation only, not live research.
    PrepareOnly { reason: String },
    /// Venue calendar unavailable (`deferred_no_provider`), team inactive, or venue suspended/halted.
    Defer { reason: String },
}

/// Pure scheduler (`schedule(team, venue_clock_state, now)`): zero I/O, zero system clock.
/// Never hardcodes crypto as 24/7 — relies strictly on `venue_clock.availability`.
pub fn schedule_team_work(
    team: &TeamRecord,
    venue_clock: &MarketClockAssessment,
    _now: DateTime<Utc>,
) -> ScheduleDecision {
    if team.lifecycle != TeamLifecycle::Active {
        return ScheduleDecision::Defer {
            reason: format!(
                "team '{}' is '{}' (not active)",
                team.team_id,
                team.lifecycle.as_str()
            ),
        };
    }

    match venue_clock.availability {
        Some(Availability::Open) => ScheduleDecision::Run,
        Some(Availability::Closed) | Some(Availability::Holiday) => ScheduleDecision::PrepareOnly {
            reason: venue_clock.reason.clone().unwrap_or_else(|| {
                format!(
                    "venue market closed ({}); evaluation/preparation only",
                    venue_clock.calendar_status
                )
            }),
        },
        Some(other) => ScheduleDecision::Defer {
            reason: venue_clock.reason.clone().unwrap_or_else(|| {
                format!(
                    "venue availability '{}' cannot run live research",
                    other.as_str()
                )
            }),
        },
        None => ScheduleDecision::Defer {
            reason: venue_clock.reason.clone().unwrap_or_else(|| {
                format!(
                    "venue calendar unavailable ({}): never assumed open",
                    venue_clock.calendar_status
                )
            }),
        },
    }
}

/// Unified inter-team report contract shared across Forex, Equity, and Crypto (`FR-BOT-05`, PRD 7.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedTeamReport {
    pub report_id: String,
    pub contract_version: String,
    pub team_id: String,
    pub role: TeamRole,
    pub invocation_mode: InvocationMode,
    pub market_class: MarketClass,
    pub venue_id: String,
    pub instruments: Vec<String>,
    pub rules_version: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub priority_reason: String,
    pub supporting_evidence: Vec<EvidenceItem>,
    pub opposing_evidence: Vec<EvidenceItem>,
    pub sources: Vec<String>,
    pub evidence_refs: Vec<String>,
    pub payload_json: String,
    pub payload_hash_sha256: String,
}

impl SharedTeamReport {
    /// Computes canonical SHA-256 hex digest of `payload_json`.
    pub fn compute_payload_hash(payload_json: &str) -> DomainResult<String> {
        let value: serde_json::Value = serde_json::from_str(payload_json).map_err(|e| {
            DomainError::ValidationError(format!("shared team report payload_json invalid: {e}"))
        })?;
        let canonical = canonical_json_string(&value)?;
        Ok(hex::encode(Sha256::digest(canonical.as_bytes())))
    }

    /// Fail-closed validation of all mandatory fields (`FR-BOT-05`).
    pub fn validate(&self) -> DomainResult<()> {
        if self.report_id.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "shared team report requires non-empty report_id".to_string(),
            ));
        }
        if self.contract_version != SHARED_TEAM_REPORT_VERSION {
            return Err(DomainError::ValidationError(format!(
                "unsupported shared team report contract_version '{}' (expected '{SHARED_TEAM_REPORT_VERSION}')",
                self.contract_version
            )));
        }
        if self.team_id.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "shared team report requires non-empty team_id".to_string(),
            ));
        }
        if self.venue_id.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "shared team report requires non-empty venue_id".to_string(),
            ));
        }
        if self.instruments.is_empty() || self.instruments.iter().any(|i| i.trim().is_empty()) {
            return Err(DomainError::ValidationError(
                "shared team report requires at least one non-empty instrument".to_string(),
            ));
        }
        if self.rules_version.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "shared team report requires non-empty rules_version".to_string(),
            ));
        }
        if self.expires_at <= self.created_at {
            return Err(DomainError::ValidationError(
                "shared team report expires_at must be later than created_at".to_string(),
            ));
        }
        if self.priority_reason.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "shared team report requires non-empty priority_reason (FR-BOT-05)".to_string(),
            ));
        }
        if self.sources.is_empty() || self.sources.iter().any(|s| s.trim().is_empty()) {
            return Err(DomainError::ValidationError(
                "shared team report requires at least one non-empty source (FR-BOT-05)".to_string(),
            ));
        }
        if self.evidence_refs.is_empty() || self.evidence_refs.iter().any(|e| e.trim().is_empty()) {
            return Err(DomainError::ValidationError(
                "shared team report requires at least one non-empty evidence_ref (FR-BOT-05)"
                    .to_string(),
            ));
        }
        if self.payload_hash_sha256.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "shared team report requires non-empty payload_hash_sha256 (FR-BOT-05)".to_string(),
            ));
        }
        let expected = Self::compute_payload_hash(&self.payload_json)?;
        if self.payload_hash_sha256 != expected {
            return Err(DomainError::ValidationError(format!(
                "shared team report payload_hash_sha256 mismatch: expected '{expected}', got '{}'",
                self.payload_hash_sha256
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::DEFERRED_NO_PROVIDER;
    use crate::utc_from_text;

    fn ts(raw: &str) -> DateTime<Utc> {
        utc_from_text(raw).unwrap()
    }

    fn fx_team() -> TeamRecord {
        TeamRecord {
            team_id: "fx-major-research".to_string(),
            role: TeamRole::ResearchTeam,
            market_class: MarketClass::Forex,
            allowed_venues: vec!["EXNESS".to_string()],
            allowed_instruments: vec!["EURUSD".to_string(), "GBPUSD".to_string()],
            permissions: vec![
                TeamPermission::ReadMarketData,
                TeamPermission::RunResearch,
                TeamPermission::PublishReport,
            ],
            lifecycle: TeamLifecycle::Active,
            rules_version: "rules-v0.1".to_string(),
            max_concurrent_jobs: 2,
            last_heartbeat_at: None,
            registered_at: ts("2026-12-20T00:00:00Z"),
            updated_at: ts("2026-12-20T00:00:00Z"),
        }
    }

    fn base_req() -> ResearchJobAdmissionRequest {
        ResearchJobAdmissionRequest {
            team_id: "fx-major-research".to_string(),
            market_class: MarketClass::Forex,
            venue_id: "EXNESS".to_string(),
            instruments: vec!["EURUSD".to_string()],
            required_permission: TeamPermission::RunResearch,
            bypass_event_or_risk: false,
            invocation_mode: InvocationMode::Controller,
            requester: "controller:main".to_string(),
        }
    }

    #[test]
    fn job_without_instruments_is_rejected_even_for_scoped_team() {
        let mut req = base_req();
        req.instruments.clear();
        match validate_job_admission(Some(&fx_team()), 0, &req) {
            JobAdmissionDecision::Rejected { reason_code, .. } => {
                assert_eq!(reason_code, ADMISSION_REJECT_INSTRUMENT)
            }
            other => panic!("expected rejection, got {other:?}"),
        }
    }

    #[test]
    fn order_permissions_are_rejected_fail_closed() {
        for forbidden in [
            "place_order",
            "submit_order",
            "execute_order",
            "order",
            "trade_live",
        ] {
            assert!(
                TeamPermission::parse(forbidden).is_err(),
                "permission '{forbidden}' must be rejected (FR-BOT-01)"
            );
        }
        assert_eq!(
            TeamPermission::parse("run_research").unwrap(),
            TeamPermission::RunResearch
        );
    }

    #[test]
    fn job_admission_enforces_registration_lifecycle_scope_bypass_and_concurrency() {
        let team = fx_team();
        let req = base_req();

        // Valid active team within scope and concurrency -> Admitted
        assert_eq!(
            validate_job_admission(Some(&team), 1, &req),
            JobAdmissionDecision::Admitted
        );

        // Unregistered team -> Rejected (catches M1)
        assert!(matches!(
            validate_job_admission(None, 0, &req),
            JobAdmissionDecision::Rejected { reason_code, .. }
                if reason_code == ADMISSION_REJECT_TEAM_UNREGISTERED
        ));

        // Inactive (paused) team -> Rejected
        let mut paused = team.clone();
        paused.lifecycle = TeamLifecycle::Paused;
        assert!(matches!(
            validate_job_admission(Some(&paused), 0, &req),
            JobAdmissionDecision::Rejected { reason_code, .. }
                if reason_code == ADMISSION_REJECT_TEAM_INACTIVE
        ));

        // Wrong market class -> Rejected (catches M2)
        let mut wrong_class = req.clone();
        wrong_class.market_class = MarketClass::Crypto;
        assert!(matches!(
            validate_job_admission(Some(&team), 0, &wrong_class),
            JobAdmissionDecision::Rejected { reason_code, .. }
                if reason_code == ADMISSION_REJECT_MARKET_CLASS
        ));

        // Out-of-scope venue -> Rejected
        let mut wrong_venue = req.clone();
        wrong_venue.venue_id = "BINANCE".to_string();
        assert!(matches!(
            validate_job_admission(Some(&team), 0, &wrong_venue),
            JobAdmissionDecision::Rejected { reason_code, .. }
                if reason_code == ADMISSION_REJECT_VENUE
        ));

        // Out-of-scope instrument -> Rejected
        let mut wrong_inst = req.clone();
        wrong_inst.instruments = vec!["USDJPY".to_string()];
        assert!(matches!(
            validate_job_admission(Some(&team), 0, &wrong_inst),
            JobAdmissionDecision::Rejected { reason_code, .. }
                if reason_code == ADMISSION_REJECT_INSTRUMENT
        ));

        // Concurrency limit reached -> Rejected (catches M5)
        assert!(matches!(
            validate_job_admission(Some(&team), 2, &req),
            JobAdmissionDecision::Rejected { reason_code, .. }
                if reason_code == ADMISSION_REJECT_CONCURRENCY_LIMIT
        ));

        // Attempt to bypass Event Gate or Risk Engine -> Rejected (FR-BOT-02)
        let mut bypass = req.clone();
        bypass.bypass_event_or_risk = true;
        assert!(matches!(
            validate_job_admission(Some(&team), 0, &bypass),
            JobAdmissionDecision::Rejected { reason_code, .. }
                if reason_code == ADMISSION_REJECT_BYPASS_FORBIDDEN
        ));
    }

    #[test]
    fn scheduler_maps_open_closed_and_deferred_calendar_without_hardcoding_crypto() {
        let now = ts("2026-12-20T12:00:00Z");
        let mut crypto_team = fx_team();
        crypto_team.team_id = "crypto-spot-research".to_string();
        crypto_team.market_class = MarketClass::Crypto;

        let open_clock = MarketClockAssessment {
            availability: Some(Availability::Open),
            calendar_status: "open_trading_day".to_string(),
            calendar_id: Some("binance-24x7".to_string()),
            calendar_version: Some("v1".to_string()),
            calendar_source: Some("binance_24x7".to_string()),
            calendar_source_status: Some("provider_reported".to_string()),
            reason: None,
        };
        assert_eq!(
            schedule_team_work(&crypto_team, &open_clock, now),
            ScheduleDecision::Run
        );

        let closed_clock = MarketClockAssessment {
            availability: Some(Availability::Closed),
            calendar_status: "weekend_closed".to_string(),
            calendar_id: Some("exness-fx".to_string()),
            calendar_version: Some("v1".to_string()),
            calendar_source: Some("exness_trade_sessions".to_string()),
            calendar_source_status: Some("provider_reported".to_string()),
            reason: Some("weekend closed".to_string()),
        };
        assert!(matches!(
            schedule_team_work(&fx_team(), &closed_clock, now),
            ScheduleDecision::PrepareOnly { .. }
        ));

        // Venue without calendar (even for Crypto!) -> Defer, NEVER Run (catches M3)
        let deferred_clock = MarketClockAssessment {
            availability: None,
            calendar_status: DEFERRED_NO_PROVIDER.to_string(),
            calendar_id: None,
            calendar_version: None,
            calendar_source: None,
            calendar_source_status: None,
            reason: Some("no calendar registered".to_string()),
        };
        assert!(matches!(
            schedule_team_work(&crypto_team, &deferred_clock, now),
            ScheduleDecision::Defer { .. }
        ));
    }

    #[test]
    fn shared_team_report_validates_all_three_classes_and_rejects_missing_hash_or_source() {
        let payload = r#"{"net_forecast":"12","signal":"LONG"}"#.to_string();
        let hash = SharedTeamReport::compute_payload_hash(&payload).unwrap();

        for (class, venue, inst, mode) in [
            (
                MarketClass::Forex,
                "EXNESS",
                "EURUSD",
                InvocationMode::Controller,
            ),
            (
                MarketClass::Equity,
                "IDX",
                "BBCA",
                InvocationMode::DirectUser,
            ),
            (
                MarketClass::Crypto,
                "BINANCE",
                "BTCUSDT",
                InvocationMode::Controller,
            ),
        ] {
            let report = SharedTeamReport {
                report_id: format!("rep-{}", class.as_str()),
                contract_version: SHARED_TEAM_REPORT_VERSION.to_string(),
                team_id: format!("team-{}", class.as_str()),
                role: TeamRole::ResearchTeam,
                invocation_mode: mode,
                market_class: class,
                venue_id: venue.to_string(),
                instruments: vec![inst.to_string()],
                rules_version: "rules-v0.1".to_string(),
                created_at: ts("2026-12-20T12:00:00Z"),
                expires_at: ts("2026-12-20T16:00:00Z"),
                priority_reason: "scheduled market research".to_string(),
                supporting_evidence: vec![],
                opposing_evidence: vec![],
                sources: vec![format!("{venue}:h1_bars")],
                evidence_refs: vec!["ledger:sig-01".to_string()],
                payload_json: payload.clone(),
                payload_hash_sha256: hash.clone(),
            };
            report.validate().unwrap();
        }

        // Missing hash -> Err (catches M4)
        let mut no_hash = SharedTeamReport {
            report_id: "rep-bad".to_string(),
            contract_version: SHARED_TEAM_REPORT_VERSION.to_string(),
            team_id: "fx-major-research".to_string(),
            role: TeamRole::ResearchTeam,
            invocation_mode: InvocationMode::DirectUser,
            market_class: MarketClass::Forex,
            venue_id: "EXNESS".to_string(),
            instruments: vec!["EURUSD".to_string()],
            rules_version: "rules-v0.1".to_string(),
            created_at: ts("2026-12-20T12:00:00Z"),
            expires_at: ts("2026-12-20T16:00:00Z"),
            priority_reason: "test".to_string(),
            supporting_evidence: vec![],
            opposing_evidence: vec![],
            sources: vec!["exness:h1".to_string()],
            evidence_refs: vec!["ref-1".to_string()],
            payload_json: payload.clone(),
            payload_hash_sha256: String::new(),
        };
        assert!(no_hash.validate().is_err());

        // Missing sources -> Err (catches M4)
        no_hash.payload_hash_sha256 = hash;
        no_hash.sources.clear();
        assert!(no_hash.validate().is_err());
    }

    /// AUD-P0-RESEARCH-21: a wildcard scope still needs a named instrument.
    #[test]
    fn blank_instrument_is_rejected_even_with_wildcard_scope() {
        let mut team = fx_team();
        team.allowed_instruments = vec!["*".to_string()];
        let mut req = base_req();
        assert_eq!(
            validate_job_admission(Some(&team), 0, &req),
            JobAdmissionDecision::Admitted
        );
        req.instruments = vec!["EURUSD".to_string(), "  ".to_string()];
        assert!(matches!(
            validate_job_admission(Some(&team), 0, &req),
            JobAdmissionDecision::Rejected { reason_code, .. }
                if reason_code == ADMISSION_REJECT_INSTRUMENT
        ));
    }

    /// Mutation M19: only an explicit OPEN runs live research.
    #[test]
    fn scheduler_never_runs_on_halt_maintenance_or_reopening() {
        for availability in [
            Availability::HaltSuspended,
            Availability::Maintenance,
            Availability::Reopening,
        ] {
            let clock = MarketClockAssessment {
                availability: Some(availability),
                calendar_status: "closed_venue_state".to_string(),
                calendar_id: None,
                calendar_version: None,
                calendar_source: None,
                calendar_source_status: None,
                reason: None,
            };
            assert!(matches!(
                schedule_team_work(&fx_team(), &clock, ts("2026-12-20T12:00:00Z")),
                ScheduleDecision::Defer { .. }
            ));
        }
    }
}
