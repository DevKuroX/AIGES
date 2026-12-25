//! SQLite persistence for the research team/role registry, append-only lifecycle history,
//! job admission audit, and shared cross-team reports (`FR-BOT-01`, `02`, `04`, `05`, ROADMAP B-07).

use aiges_domain::{
    job_id_for_idempotency_key, utc_from_text, utc_to_text, validate_job_admission, DomainError,
    DomainResult, InvocationMode, JobAdmissionDecision, MarketClass, NewJob,
    ResearchJobAdmissionRequest, SharedTeamReport, TeamLifecycle, TeamPermission, TeamRecord,
    TeamRole,
};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::jobs::{
    build_queued_contract, insert_job_row, load_job_from, verify_existing_job_idempotency,
    SubmitJobResult,
};
use crate::SqliteMarketStore;

/// Admission audit rejection reason recorded when a research job submission collides with an
/// existing idempotency key carrying different content (`K-24`, `B-07`, batch `P0B-11`).
pub const ADMISSION_REJECT_IDEMPOTENCY_CONFLICT: &str = "idempotency_conflict";

/// Outcome of atomically admitting and enqueuing a research job (`FR-BOT-04`, `K-24`).
#[derive(Debug, Clone, PartialEq)]
pub enum ResearchJobSubmitOutcome {
    Admitted(Box<SubmitJobResult>),
    Rejected { reason_code: String, detail: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamLifecycleEvent {
    pub event_seq: i64,
    pub team_id: String,
    pub from_lifecycle: Option<TeamLifecycle>,
    pub to_lifecycle: TeamLifecycle,
    pub reason: String,
    pub actor: String,
    pub changed_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobAdmissionAuditEntry {
    pub audit_seq: i64,
    pub team_id: String,
    pub market_class: MarketClass,
    pub venue_id: String,
    pub instruments: Vec<String>,
    pub required_permission: TeamPermission,
    pub invocation_mode: InvocationMode,
    pub requester: String,
    pub decision: JobAdmissionDecision,
    pub evaluated_at: DateTime<Utc>,
}

fn storage_err(e: impl std::fmt::Display) -> DomainError {
    DomainError::StorageError(e.to_string())
}

fn load_team(conn: &Connection, team_id: &str) -> DomainResult<Option<TeamRecord>> {
    let mut stmt = conn
        .prepare(
            "SELECT team_id, role, market_class, allowed_venues_json, allowed_instruments_json,
                        permissions_json, lifecycle, rules_version, max_concurrent_jobs,
                        last_heartbeat_at, registered_at, updated_at
                 FROM research_teams WHERE team_id = ?1",
        )
        .map_err(storage_err)?;
    let mut rows = stmt.query(params![team_id]).map_err(storage_err)?;
    match rows.next().map_err(storage_err)? {
        Some(row) => Ok(Some(parse_team_row(row)?)),
        None => Ok(None),
    }
}

fn parse_team_row(row: &rusqlite::Row<'_>) -> DomainResult<TeamRecord> {
    let team_id: String = row.get(0).map_err(storage_err)?;
    let role_s: String = row.get(1).map_err(storage_err)?;
    let market_s: String = row.get(2).map_err(storage_err)?;
    let venues_json: String = row.get(3).map_err(storage_err)?;
    let insts_json: String = row.get(4).map_err(storage_err)?;
    let perms_json: String = row.get(5).map_err(storage_err)?;
    let lifecycle_s: String = row.get(6).map_err(storage_err)?;
    let rules_version: String = row.get(7).map_err(storage_err)?;
    let max_jobs: i64 = row.get(8).map_err(storage_err)?;
    let hb_opt: Option<String> = row.get(9).map_err(storage_err)?;
    let reg_s: String = row.get(10).map_err(storage_err)?;
    let upd_s: String = row.get(11).map_err(storage_err)?;

    let allowed_venues: Vec<String> = serde_json::from_str(&venues_json).map_err(storage_err)?;
    let allowed_instruments: Vec<String> =
        serde_json::from_str(&insts_json).map_err(storage_err)?;
    let perm_strings: Vec<String> = serde_json::from_str(&perms_json).map_err(storage_err)?;
    let mut permissions = Vec::with_capacity(perm_strings.len());
    for p in perm_strings {
        permissions.push(TeamPermission::parse(&p)?);
    }

    let last_heartbeat_at = hb_opt.map(|s| utc_from_text(&s)).transpose()?;

    Ok(TeamRecord {
        team_id,
        role: TeamRole::parse(&role_s)?,
        market_class: MarketClass::parse(&market_s)?,
        allowed_venues,
        allowed_instruments,
        permissions,
        lifecycle: TeamLifecycle::parse(&lifecycle_s)?,
        rules_version,
        max_concurrent_jobs: max_jobs as u32,
        last_heartbeat_at,
        registered_at: utc_from_text(&reg_s)?,
        updated_at: utc_from_text(&upd_s)?,
    })
}

fn count_active_team_jobs(conn: &Connection, team_id: &str) -> DomainResult<u32> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM jobs WHERE team_id = ?1 AND status IN ('QUEUED', 'RUNNING')",
            params![team_id],
            |r| r.get(0),
        )
        .map_err(storage_err)?;
    u32::try_from(count).map_err(|_| storage_err("active team job count overflow"))
}

fn insert_admission_audit_in_tx(
    conn: &Connection,
    req: &ResearchJobAdmissionRequest,
    decision: &JobAdmissionDecision,
    at: DateTime<Utc>,
) -> DomainResult<()> {
    let (dec_str, reason_code, detail) = match decision {
        JobAdmissionDecision::Admitted => (
            "admitted",
            None,
            "job admitted within team scope and limits".to_string(),
        ),
        JobAdmissionDecision::Rejected {
            reason_code,
            detail,
        } => ("rejected", Some(reason_code.as_str()), detail.clone()),
    };
    let insts_json = serde_json::to_string(&req.instruments).map_err(storage_err)?;
    let at_text = utc_to_text(&at);

    conn.execute(
        "INSERT INTO job_admission_audit
         (team_id, market_class, venue_id, instruments_json, required_permission,
          invocation_mode, requester, decision, reason_code, detail, evaluated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            req.team_id,
            req.market_class.as_str(),
            req.venue_id,
            insts_json,
            req.required_permission.as_str(),
            req.invocation_mode.as_str(),
            req.requester,
            dec_str,
            reason_code,
            detail,
            at_text,
        ],
    )
    .map_err(storage_err)?;
    Ok(())
}

impl SqliteMarketStore {
    /// Registers a new research team and records its initial append-only lifecycle entry.
    pub fn register_team(
        &mut self,
        team: &TeamRecord,
        actor: &str,
        reason: &str,
    ) -> DomainResult<()> {
        team.validate()?;
        if actor.trim().is_empty() || reason.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "register_team requires non-empty actor and reason".to_string(),
            ));
        }
        let venues_json = serde_json::to_string(&team.allowed_venues).map_err(storage_err)?;
        let insts_json = serde_json::to_string(&team.allowed_instruments).map_err(storage_err)?;
        let perm_strs: Vec<&str> = team.permissions.iter().map(|p| p.as_str()).collect();
        let perms_json = serde_json::to_string(&perm_strs).map_err(storage_err)?;
        let hb = team.last_heartbeat_at.as_ref().map(utc_to_text);
        let reg_text = utc_to_text(&team.registered_at);
        let upd_text = utc_to_text(&team.updated_at);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;
        tx.execute(
            "INSERT INTO research_teams
             (team_id, role, market_class, allowed_venues_json, allowed_instruments_json,
              permissions_json, lifecycle, rules_version, max_concurrent_jobs,
              last_heartbeat_at, registered_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                team.team_id,
                team.role.as_str(),
                team.market_class.as_str(),
                venues_json,
                insts_json,
                perms_json,
                team.lifecycle.as_str(),
                team.rules_version,
                team.max_concurrent_jobs as i64,
                hb,
                reg_text,
                upd_text,
            ],
        )
        .map_err(storage_err)?;

        tx.execute(
            "INSERT INTO team_lifecycle_events
             (team_id, from_lifecycle, to_lifecycle, reason, actor, changed_at)
             VALUES (?1, NULL, ?2, ?3, ?4, ?5)",
            params![
                team.team_id,
                team.lifecycle.as_str(),
                reason,
                actor,
                reg_text,
            ],
        )
        .map_err(storage_err)?;
        tx.commit().map_err(storage_err)?;
        Ok(())
    }

    /// Loads one registered team by id.
    pub fn get_team(&self, team_id: &str) -> DomainResult<Option<TeamRecord>> {
        load_team(&self.conn, team_id)
    }

    /// Lists all registered teams ordered by `team_id`.
    pub fn list_teams(&self) -> DomainResult<Vec<TeamRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT team_id, role, market_class, allowed_venues_json, allowed_instruments_json,
                        permissions_json, lifecycle, rules_version, max_concurrent_jobs,
                        last_heartbeat_at, registered_at, updated_at
                 FROM research_teams ORDER BY team_id",
            )
            .map_err(storage_err)?;
        let mut rows = stmt.query([]).map_err(storage_err)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(storage_err)? {
            out.push(parse_team_row(row)?);
        }
        Ok(out)
    }

    /// Transitions a team's lifecycle state and appends an immutable lifecycle audit event.
    pub fn transition_team_lifecycle(
        &mut self,
        team_id: &str,
        to_lifecycle: TeamLifecycle,
        actor: &str,
        reason: &str,
        at: DateTime<Utc>,
    ) -> DomainResult<TeamRecord> {
        if actor.trim().is_empty() || reason.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "transition_team_lifecycle requires non-empty actor and reason".to_string(),
            ));
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;
        let existing = load_team(&tx, team_id)?.ok_or_else(|| {
            DomainError::ValidationError(format!("team '{team_id}' is not registered"))
        })?;
        if existing.lifecycle == TeamLifecycle::Retired && to_lifecycle != TeamLifecycle::Retired {
            return Err(DomainError::ValidationError(format!(
                "retired team '{team_id}' cannot transition back to '{}'",
                to_lifecycle.as_str()
            )));
        }
        let at_text = utc_to_text(&at);
        tx.execute(
            "UPDATE research_teams SET lifecycle = ?1, updated_at = ?2 WHERE team_id = ?3",
            params![to_lifecycle.as_str(), at_text, team_id],
        )
        .map_err(storage_err)?;
        tx.execute(
            "INSERT INTO team_lifecycle_events
             (team_id, from_lifecycle, to_lifecycle, reason, actor, changed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                team_id,
                existing.lifecycle.as_str(),
                to_lifecycle.as_str(),
                reason,
                actor,
                at_text,
            ],
        )
        .map_err(storage_err)?;
        tx.commit().map_err(storage_err)?;
        self.get_team(team_id)?
            .ok_or_else(|| storage_err("team missing after lifecycle update"))
    }

    /// Updates a team's `max_concurrent_jobs` resource limit (`>= 1`) and records an audit event.
    pub fn update_team_limit(
        &mut self,
        team_id: &str,
        max_concurrent_jobs: u32,
        actor: &str,
        reason: &str,
        at: DateTime<Utc>,
    ) -> DomainResult<TeamRecord> {
        if max_concurrent_jobs < 1 {
            return Err(DomainError::ValidationError(
                "max_concurrent_jobs must be >= 1".to_string(),
            ));
        }
        if actor.trim().is_empty() || reason.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "update_team_limit requires non-empty actor and reason".to_string(),
            ));
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;
        let existing = load_team(&tx, team_id)?.ok_or_else(|| {
            DomainError::ValidationError(format!("team '{team_id}' is not registered"))
        })?;
        let at_text = utc_to_text(&at);
        let full_reason = format!(
            "limit_change {}->{}: {reason}",
            existing.max_concurrent_jobs, max_concurrent_jobs
        );
        tx.execute(
            "UPDATE research_teams SET max_concurrent_jobs = ?1, updated_at = ?2 WHERE team_id = ?3",
            params![max_concurrent_jobs as i64, at_text, team_id],
        )
        .map_err(storage_err)?;
        tx.execute(
            "INSERT INTO team_lifecycle_events
             (team_id, from_lifecycle, to_lifecycle, reason, actor, changed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                team_id,
                existing.lifecycle.as_str(),
                existing.lifecycle.as_str(),
                full_reason,
                actor,
                at_text,
            ],
        )
        .map_err(storage_err)?;
        tx.commit().map_err(storage_err)?;
        self.get_team(team_id)?
            .ok_or_else(|| storage_err("team missing after limit update"))
    }

    /// Updates a team's heartbeat timestamp.
    pub fn record_team_heartbeat(&mut self, team_id: &str, at: DateTime<Utc>) -> DomainResult<()> {
        let at_text = utc_to_text(&at);
        let changed = self
            .conn
            .execute(
                "UPDATE research_teams SET last_heartbeat_at = ?1, updated_at = ?1 WHERE team_id = ?2",
                params![at_text, team_id],
            )
            .map_err(storage_err)?;
        if changed == 0 {
            return Err(DomainError::ValidationError(format!(
                "team '{team_id}' is not registered"
            )));
        }
        Ok(())
    }

    /// Loads append-only lifecycle history for a team in sequence order.
    pub fn load_team_lifecycle_history(
        &self,
        team_id: &str,
    ) -> DomainResult<Vec<TeamLifecycleEvent>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT event_seq, team_id, from_lifecycle, to_lifecycle, reason, actor, changed_at
                 FROM team_lifecycle_events WHERE team_id = ?1 ORDER BY event_seq",
            )
            .map_err(storage_err)?;
        let mut rows = stmt.query(params![team_id]).map_err(storage_err)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(storage_err)? {
            let from_s: Option<String> = row.get(2).map_err(storage_err)?;
            let to_s: String = row.get(3).map_err(storage_err)?;
            let at_s: String = row.get(6).map_err(storage_err)?;
            out.push(TeamLifecycleEvent {
                event_seq: row.get(0).map_err(storage_err)?,
                team_id: row.get(1).map_err(storage_err)?,
                from_lifecycle: from_s.as_deref().map(TeamLifecycle::parse).transpose()?,
                to_lifecycle: TeamLifecycle::parse(&to_s)?,
                reason: row.get(4).map_err(storage_err)?,
                actor: row.get(5).map_err(storage_err)?,
                changed_at: utc_from_text(&at_s)?,
            });
        }
        Ok(out)
    }

    /// Validates a research job admission request against the registered team (counting active
    /// `QUEUED` + `RUNNING` jobs from the `jobs` table inside an `IMMEDIATE` transaction) and
    /// ALWAYS records the outcome in append-only `job_admission_audit`.
    pub fn admit_research_job(
        &mut self,
        req: &ResearchJobAdmissionRequest,
        at: DateTime<Utc>,
    ) -> DomainResult<JobAdmissionDecision> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;
        let team = load_team(&tx, &req.team_id)?;
        let active_job_count = count_active_team_jobs(&tx, &req.team_id)?;
        let decision = validate_job_admission(team.as_ref(), active_job_count, req);
        insert_admission_audit_in_tx(&tx, req, &decision, at)?;
        tx.commit().map_err(storage_err)?;
        Ok(decision)
    }

    /// Atomically checks idempotency, counts active (`QUEUED` + `RUNNING`) jobs for `team_id`,
    /// evaluates `validate_job_admission`, writes `job_admission_audit`, and inserts the job row
    /// with `team_id` in ONE `IMMEDIATE` transaction (`FR-BOT-04`, `K-24`, batch `P0B-11`).
    ///
    /// Invariants:
    /// - Only job types requiring team admission (`JobType::required_permission().is_some()`) are
    ///   accepted; `new_job.scope.team` must equal `team_id` and `new_job.scope.instruments` must
    ///   be `["*"]` (otherwise `ValidationError` with no job and no audit row).
    /// - Same key + matching content returns the existing job (`created = false`) with no new job
    ///   and no new audit row.
    /// - Same key + conflicting content commits one `rejected` (`idempotency_conflict`) audit row
    ///   and returns `Err(DomainError::IdempotencyConflict { .. })`.
    /// - Admission rejection commits one `rejected` audit row without inserting a job.
    /// - Any DB/storage/unknown-version error rolls back the entire transaction (leaving no
    ///   orphaned `admitted` audit row or partial job).
    pub fn submit_research_job(
        &mut self,
        new_job: &NewJob,
        team_id: &str,
        market_class: MarketClass,
        venue_id: &str,
        invocation_mode: InvocationMode,
        now: DateTime<Utc>,
    ) -> DomainResult<ResearchJobSubmitOutcome> {
        let Some(required_permission) = new_job.job_type.required_permission() else {
            return Err(DomainError::ValidationError(format!(
                "job_type '{}' is not a research job; use submit_job instead",
                new_job.job_type.as_str()
            )));
        };
        new_job.validate()?;
        if team_id.trim().is_empty() || team_id.trim() != team_id {
            return Err(DomainError::ValidationError(
                "team_id must be non-empty and trimmed".to_string(),
            ));
        }
        if new_job.scope.team != team_id {
            return Err(DomainError::ValidationError(format!(
                "research job scope.team '{}' must match admitted team_id '{team_id}'",
                new_job.scope.team
            )));
        }
        if new_job.scope.instruments.len() != 1 || new_job.scope.instruments[0] != "*" {
            return Err(DomainError::ValidationError(format!(
                "research job scope.instruments must be [\"*\"], got {:?}",
                new_job.scope.instruments
            )));
        }

        let payload = new_job.payload();
        let payload_json = payload.canonical_json()?;
        let payload_hash = new_job.payload_hash_v2()?;
        let job_id = job_id_for_idempotency_key(&new_job.idempotency_key)?;

        let admission_req = ResearchJobAdmissionRequest {
            team_id: team_id.to_string(),
            market_class,
            venue_id: venue_id.to_string(),
            instruments: new_job.scope.instruments.clone(),
            required_permission,
            bypass_event_or_risk: false,
            invocation_mode,
            requester: new_job.scope.requester.clone(),
        };

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_err)?;

        if let Some(existing) = load_job_from(&tx, &job_id)? {
            match verify_existing_job_idempotency(&existing, new_job, &payload_hash) {
                Ok(()) => {
                    tx.commit().map_err(storage_err)?;
                    return Ok(ResearchJobSubmitOutcome::Admitted(Box::new(
                        SubmitJobResult {
                            job: existing,
                            created: false,
                        },
                    )));
                }
                Err(err @ DomainError::IdempotencyConflict { .. }) => {
                    let conflict_decision = JobAdmissionDecision::Rejected {
                        reason_code: ADMISSION_REJECT_IDEMPOTENCY_CONFLICT.to_string(),
                        detail: err.to_string(),
                    };
                    insert_admission_audit_in_tx(&tx, &admission_req, &conflict_decision, now)?;
                    tx.commit().map_err(storage_err)?;
                    return Err(err);
                }
                Err(other) => {
                    return Err(other);
                }
            }
        }

        let team = load_team(&tx, team_id)?;
        let active_job_count = count_active_team_jobs(&tx, team_id)?;
        let decision = validate_job_admission(team.as_ref(), active_job_count, &admission_req);
        insert_admission_audit_in_tx(&tx, &admission_req, &decision, now)?;

        match decision {
            JobAdmissionDecision::Rejected {
                reason_code,
                detail,
            } => {
                tx.commit().map_err(storage_err)?;
                Ok(ResearchJobSubmitOutcome::Rejected {
                    reason_code,
                    detail,
                })
            }
            JobAdmissionDecision::Admitted => {
                let contract = build_queued_contract(
                    new_job,
                    job_id,
                    payload_hash,
                    payload_json,
                    Some(team_id.to_string()),
                    now,
                );
                insert_job_row(&tx, &contract)?;
                tx.commit().map_err(storage_err)?;
                Ok(ResearchJobSubmitOutcome::Admitted(Box::new(
                    SubmitJobResult {
                        job: contract,
                        created: true,
                    },
                )))
            }
        }
    }

    /// Loads append-only job admission audit entries for a team.
    pub fn load_job_admission_audit(
        &self,
        team_id: &str,
    ) -> DomainResult<Vec<JobAdmissionAuditEntry>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT audit_seq, team_id, market_class, venue_id, instruments_json,
                        required_permission, invocation_mode, requester, decision,
                        reason_code, detail, evaluated_at
                 FROM job_admission_audit WHERE team_id = ?1 ORDER BY audit_seq",
            )
            .map_err(storage_err)?;
        let mut rows = stmt.query(params![team_id]).map_err(storage_err)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(storage_err)? {
            let market_s: String = row.get(2).map_err(storage_err)?;
            let insts_json: String = row.get(4).map_err(storage_err)?;
            let perm_s: String = row.get(5).map_err(storage_err)?;
            let inv_s: String = row.get(6).map_err(storage_err)?;
            let dec_s: String = row.get(8).map_err(storage_err)?;
            let rc_opt: Option<String> = row.get(9).map_err(storage_err)?;
            let detail: String = row.get(10).map_err(storage_err)?;
            let at_s: String = row.get(11).map_err(storage_err)?;
            let decision = match dec_s.as_str() {
                "admitted" => JobAdmissionDecision::Admitted,
                "rejected" => JobAdmissionDecision::Rejected {
                    reason_code: rc_opt.unwrap_or_else(|| "unknown".to_string()),
                    detail,
                },
                other => return Err(storage_err(format!("corrupt admission decision '{other}'"))),
            };
            out.push(JobAdmissionAuditEntry {
                audit_seq: row.get(0).map_err(storage_err)?,
                team_id: row.get(1).map_err(storage_err)?,
                market_class: MarketClass::parse(&market_s)?,
                venue_id: row.get(3).map_err(storage_err)?,
                instruments: serde_json::from_str(&insts_json).map_err(storage_err)?,
                required_permission: TeamPermission::parse(&perm_s)?,
                invocation_mode: InvocationMode::parse(&inv_s)?,
                requester: row.get(7).map_err(storage_err)?,
                decision,
                evaluated_at: utc_from_text(&at_s)?,
            });
        }
        Ok(out)
    }

    /// Validates and persists a `SharedTeamReport` into append-only `shared_team_reports`.
    pub fn save_shared_team_report(&mut self, report: &SharedTeamReport) -> DomainResult<()> {
        report.validate()?;
        let report_json = serde_json::to_string(report).map_err(storage_err)?;
        self.conn
            .execute(
                "INSERT INTO shared_team_reports
                 (report_id, contract_version, team_id, market_class, invocation_mode,
                  created_at, expires_at, payload_hash_sha256, report_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    report.report_id,
                    report.contract_version,
                    report.team_id,
                    report.market_class.as_str(),
                    report.invocation_mode.as_str(),
                    utc_to_text(&report.created_at),
                    utc_to_text(&report.expires_at),
                    report.payload_hash_sha256,
                    report_json,
                ],
            )
            .map_err(storage_err)?;
        Ok(())
    }

    /// Loads persisted `SharedTeamReport`s optionally filtered by `team_id`.
    pub fn load_shared_team_reports(
        &self,
        team_id: Option<&str>,
    ) -> DomainResult<Vec<SharedTeamReport>> {
        let mut out = Vec::new();
        if let Some(tid) = team_id {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT report_json FROM shared_team_reports WHERE team_id = ?1 ORDER BY created_at, report_id",
                )
                .map_err(storage_err)?;
            let mut rows = stmt.query(params![tid]).map_err(storage_err)?;
            while let Some(row) = rows.next().map_err(storage_err)? {
                let raw: String = row.get(0).map_err(storage_err)?;
                let rep: SharedTeamReport = serde_json::from_str(&raw).map_err(storage_err)?;
                out.push(rep);
            }
        } else {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT report_json FROM shared_team_reports ORDER BY created_at, report_id",
                )
                .map_err(storage_err)?;
            let mut rows = stmt.query([]).map_err(storage_err)?;
            while let Some(row) = rows.next().map_err(storage_err)? {
                let raw: String = row.get(0).map_err(storage_err)?;
                let rep: SharedTeamReport = serde_json::from_str(&raw).map_err(storage_err)?;
                out.push(rep);
            }
        }
        Ok(out)
    }

    /// Returns whether a team id exists (convenience query).
    pub fn team_exists(&self, team_id: &str) -> DomainResult<bool> {
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM research_teams WHERE team_id = ?1",
                params![team_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage_err)?;
        Ok(found.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::{ADMISSION_REJECT_TEAM_UNREGISTERED, SHARED_TEAM_REPORT_VERSION};

    fn ts(raw: &str) -> DateTime<Utc> {
        utc_from_text(raw).unwrap()
    }

    fn sample_team(id: &str, class: MarketClass) -> TeamRecord {
        TeamRecord {
            team_id: id.to_string(),
            role: TeamRole::ResearchTeam,
            market_class: class,
            allowed_venues: vec!["EXNESS".to_string()],
            allowed_instruments: vec!["EURUSD".to_string()],
            permissions: vec![
                TeamPermission::ReadMarketData,
                TeamPermission::RunResearch,
                TeamPermission::PublishReport,
            ],
            lifecycle: TeamLifecycle::Registered,
            rules_version: "rules-v0.1".to_string(),
            max_concurrent_jobs: 2,
            last_heartbeat_at: None,
            registered_at: ts("2026-12-20T00:00:00Z"),
            updated_at: ts("2026-12-20T00:00:00Z"),
        }
    }

    #[test]
    fn team_lifecycle_is_append_only_and_limit_updates_are_audited() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let team = sample_team("fx-team-1", MarketClass::Forex);
        store
            .register_team(&team, "cli:owner", "initial registration")
            .unwrap();
        assert!(store.team_exists("fx-team-1").unwrap());

        let active = store
            .transition_team_lifecycle(
                "fx-team-1",
                TeamLifecycle::Active,
                "cli:owner",
                "start team",
                ts("2026-12-20T01:00:00Z"),
            )
            .unwrap();
        assert_eq!(active.lifecycle, TeamLifecycle::Active);

        let limited = store
            .update_team_limit(
                "fx-team-1",
                4,
                "cli:owner",
                "raise concurrency cap",
                ts("2026-12-20T02:00:00Z"),
            )
            .unwrap();
        assert_eq!(limited.max_concurrent_jobs, 4);

        let history = store.load_team_lifecycle_history("fx-team-1").unwrap();
        assert_eq!(history.len(), 3);
        assert_eq!(history[0].to_lifecycle, TeamLifecycle::Registered);
        assert_eq!(history[1].to_lifecycle, TeamLifecycle::Active);
        assert!(history[2].reason.contains("limit_change 2->4"));

        // Append-only triggers block UPDATE/DELETE on team_lifecycle_events
        assert!(store
            .conn
            .execute("DELETE FROM team_lifecycle_events", [])
            .is_err());
        assert!(store
            .conn
            .execute("UPDATE team_lifecycle_events SET reason = 'tampered'", [])
            .is_err());
    }

    #[test]
    fn job_admission_rejections_and_shared_reports_are_persisted_append_only() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let req = ResearchJobAdmissionRequest {
            team_id: "ghost-team".to_string(),
            market_class: MarketClass::Forex,
            venue_id: "EXNESS".to_string(),
            instruments: vec!["EURUSD".to_string()],
            required_permission: TeamPermission::RunResearch,
            bypass_event_or_risk: false,
            invocation_mode: InvocationMode::DirectUser,
            requester: "user:dev".to_string(),
        };
        let dec = store
            .admit_research_job(&req, ts("2026-12-20T03:00:00Z"))
            .unwrap();
        assert!(matches!(
            dec,
            JobAdmissionDecision::Rejected { reason_code, .. }
                if reason_code == ADMISSION_REJECT_TEAM_UNREGISTERED
        ));
        let audit = store.load_job_admission_audit("ghost-team").unwrap();
        assert_eq!(audit.len(), 1);
        assert_eq!(audit[0].invocation_mode, InvocationMode::DirectUser);
        assert!(store
            .conn
            .execute("DELETE FROM job_admission_audit", [])
            .is_err());

        // Shared report across 3 market classes (controller and direct_user)
        let payload = r#"{"summary":"ok"}"#.to_string();
        let hash = SharedTeamReport::compute_payload_hash(&payload).unwrap();
        for (idx, (class, mode)) in [
            (MarketClass::Forex, InvocationMode::Controller),
            (MarketClass::Equity, InvocationMode::DirectUser),
            (MarketClass::Crypto, InvocationMode::Controller),
        ]
        .into_iter()
        .enumerate()
        {
            let rep = SharedTeamReport {
                report_id: format!("rep-{idx}"),
                contract_version: SHARED_TEAM_REPORT_VERSION.to_string(),
                team_id: format!("team-{idx}"),
                role: TeamRole::ResearchTeam,
                invocation_mode: mode,
                market_class: class,
                venue_id: "VENUE".to_string(),
                instruments: vec!["INST".to_string()],
                rules_version: "rules-v0.1".to_string(),
                created_at: ts("2026-12-20T04:00:00Z"),
                expires_at: ts("2026-12-20T08:00:00Z"),
                priority_reason: "scheduled".to_string(),
                supporting_evidence: vec![],
                opposing_evidence: vec![],
                sources: vec!["src:1".to_string()],
                evidence_refs: vec!["ev:1".to_string()],
                payload_json: payload.clone(),
                payload_hash_sha256: hash.clone(),
            };
            store.save_shared_team_report(&rep).unwrap();
        }
        assert_eq!(store.load_shared_team_reports(None).unwrap().len(), 3);
        assert!(store
            .conn
            .execute("DELETE FROM shared_team_reports", [])
            .is_err());
    }

    fn active_idx_team(id: &str, max_concurrent_jobs: u32) -> TeamRecord {
        TeamRecord {
            team_id: id.to_string(),
            role: TeamRole::ResearchTeam,
            market_class: MarketClass::Equity,
            allowed_venues: vec!["IDX".to_string()],
            allowed_instruments: vec!["*".to_string()],
            permissions: vec![TeamPermission::RunResearch, TeamPermission::EvaluateSaksi],
            lifecycle: TeamLifecycle::Active,
            rules_version: "rules-v0.1".to_string(),
            max_concurrent_jobs,
            last_heartbeat_at: None,
            registered_at: ts("2026-12-20T00:00:00Z"),
            updated_at: ts("2026-12-20T00:00:00Z"),
        }
    }

    fn research_new_job(key: &str, team_id: &str, job_type: aiges_domain::JobType) -> NewJob {
        NewJob {
            job_type,
            scope: aiges_domain::JobScope {
                market: "idx_equity".to_string(),
                instruments: vec!["*".to_string()],
                team: team_id.to_string(),
                role: "research-baseline".to_string(),
                priority: 0,
                priority_reason: "test".to_string(),
                requester: "cli:owner".to_string(),
            },
            input_refs: vec!["data:v1".to_string()],
            idempotency_key: key.to_string(),
            payload: serde_json::json!({"date": "2021-02-05"}),
            scheduled_at: None,
            deadline: None,
            timeout_seconds: 60,
            max_attempts: 1,
        }
    }

    #[test]
    fn submit_research_job_enforces_registration_scope_permissions_and_active_queue_cap() {
        use aiges_domain::{
            JobStatus, JobType, ADMISSION_REJECT_CONCURRENCY_LIMIT, ADMISSION_REJECT_INSTRUMENT,
            ADMISSION_REJECT_MARKET_CLASS, ADMISSION_REJECT_PERMISSION,
            ADMISSION_REJECT_TEAM_INACTIVE, ADMISSION_REJECT_VENUE,
        };
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let now = ts("2026-12-20T05:00:00Z");

        // Unregistered team -> Rejected + audit row, 0 jobs.
        let unreg = store
            .submit_research_job(
                &research_new_job("k-unreg", "ghost", JobType::RunResearchBaseline),
                "ghost",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(matches!(
            unreg,
            ResearchJobSubmitOutcome::Rejected { ref reason_code, .. }
                if reason_code == ADMISSION_REJECT_TEAM_UNREGISTERED
        ));
        assert_eq!(store.list_jobs().unwrap().len(), 0);
        assert_eq!(store.load_job_admission_audit("ghost").unwrap().len(), 1);

        // Paused team -> Rejected (`team_not_active`).
        let mut paused = active_idx_team("t-paused", 2);
        paused.lifecycle = TeamLifecycle::Paused;
        store.register_team(&paused, "op", "init").unwrap();
        let out = store
            .submit_research_job(
                &research_new_job("k-paused", "t-paused", JobType::RunResearchBaseline),
                "t-paused",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(matches!(
            out,
            ResearchJobSubmitOutcome::Rejected { ref reason_code, .. }
                if reason_code == ADMISSION_REJECT_TEAM_INACTIVE
        ));

        // Wrong market class -> Rejected (`market_class_out_of_scope`).
        let mut fx_team = active_idx_team("t-fx", 2);
        fx_team.market_class = MarketClass::Forex;
        store.register_team(&fx_team, "op", "init").unwrap();
        let out = store
            .submit_research_job(
                &research_new_job("k-mc", "t-fx", JobType::RunResearchBaseline),
                "t-fx",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(matches!(
            out,
            ResearchJobSubmitOutcome::Rejected { ref reason_code, .. }
                if reason_code == ADMISSION_REJECT_MARKET_CLASS
        ));

        // Wrong venue -> Rejected (`venue_out_of_scope`).
        let mut exness_team = active_idx_team("t-venue", 2);
        exness_team.allowed_venues = vec!["EXNESS".to_string()];
        store.register_team(&exness_team, "op", "init").unwrap();
        let out = store
            .submit_research_job(
                &research_new_job("k-venue", "t-venue", JobType::RunResearchBaseline),
                "t-venue",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(matches!(
            out,
            ResearchJobSubmitOutcome::Rejected { ref reason_code, .. }
                if reason_code == ADMISSION_REJECT_VENUE
        ));

        // Instrument scope without `*` -> Rejected (`instrument_out_of_scope`).
        let mut narrow_team = active_idx_team("t-narrow", 2);
        narrow_team.allowed_instruments = vec!["BBCA".to_string()];
        store.register_team(&narrow_team, "op", "init").unwrap();
        let out = store
            .submit_research_job(
                &research_new_job("k-inst", "t-narrow", JobType::RunResearchBaseline),
                "t-narrow",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(matches!(
            out,
            ResearchJobSubmitOutcome::Rejected { ref reason_code, .. }
                if reason_code == ADMISSION_REJECT_INSTRUMENT
        ));

        // Missing EvaluateSaksi permission -> Rejected (`permission_denied`).
        let mut no_saksi = active_idx_team("t-no-saksi", 2);
        no_saksi.permissions = vec![TeamPermission::RunResearch];
        store.register_team(&no_saksi, "op", "init").unwrap();
        let out = store
            .submit_research_job(
                &research_new_job("k-perm", "t-no-saksi", JobType::RunSaksiShadow),
                "t-no-saksi",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(matches!(
            out,
            ResearchJobSubmitOutcome::Rejected { ref reason_code, .. }
                if reason_code == ADMISSION_REJECT_PERMISSION
        ));
        assert_eq!(store.list_jobs().unwrap().len(), 0);

        // Active cap counts QUEUED + RUNNING (catches M3: counting only RUNNING would admit k-cap-2).
        store
            .register_team(&active_idx_team("t-cap1", 1), "op", "init")
            .unwrap();
        let j1 = store
            .submit_research_job(
                &research_new_job("k-cap-1", "t-cap1", JobType::RunResearchBaseline),
                "t-cap1",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        let j1_id = match j1 {
            ResearchJobSubmitOutcome::Admitted(sub) => {
                assert!(sub.created);
                assert_eq!(sub.job.status, JobStatus::Queued);
                assert_eq!(sub.job.team_id.as_deref(), Some("t-cap1"));
                sub.job.job_id
            }
            other => panic!("expected admitted, got {other:?}"),
        };
        // While j1 is QUEUED (not RUNNING yet!), second distinct key must hit max_concurrent_jobs.
        let j2_queued = store
            .submit_research_job(
                &research_new_job("k-cap-2", "t-cap1", JobType::RunResearchBaseline),
                "t-cap1",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(matches!(
            j2_queued,
            ResearchJobSubmitOutcome::Rejected { ref reason_code, .. }
                if reason_code == ADMISSION_REJECT_CONCURRENCY_LIMIT
        ));
        // Claiming j1 to RUNNING still blocks a new job.
        store.claim_job(&j1_id, now).unwrap().unwrap();
        let j2_running = store
            .submit_research_job(
                &research_new_job("k-cap-3", "t-cap1", JobType::RunResearchBaseline),
                "t-cap1",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(matches!(
            j2_running,
            ResearchJobSubmitOutcome::Rejected { ref reason_code, .. }
                if reason_code == ADMISSION_REJECT_CONCURRENCY_LIMIT
        ));
        // Once j1 finishes, a new job is admitted.
        store
            .finish_attempt(
                &j1_id,
                1,
                aiges_domain::AttemptOutcome::Succeeded,
                None,
                None,
                None,
                None,
                now,
            )
            .unwrap();
        let j3 = store
            .submit_research_job(
                &research_new_job("k-cap-4", "t-cap1", JobType::RunResearchBaseline),
                "t-cap1",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(matches!(
            j3,
            ResearchJobSubmitOutcome::Admitted(sub) if sub.created
        ));
    }

    #[test]
    fn submit_research_job_idempotency_p14_conflicts_audit_and_scope_validation() {
        use aiges_domain::JobType;
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let now = ts("2026-12-20T06:00:00Z");
        store
            .register_team(&active_idx_team("team-a", 3), "op", "init")
            .unwrap();
        store
            .register_team(&active_idx_team("team-b", 3), "op", "init")
            .unwrap();

        // Scope validation: scope.team != team_id or scope.instruments != ["*"] -> ValidationError, 0 jobs, 0 audit (catches M17).
        let mut bad_team_scope =
            research_new_job("k-bad-scope", "team-a", JobType::RunResearchBaseline);
        bad_team_scope.scope.team = "research".to_string();
        let err = store
            .submit_research_job(
                &bad_team_scope,
                "team-a",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap_err();
        assert!(matches!(err, DomainError::ValidationError(_)));
        assert_eq!(store.list_jobs().unwrap().len(), 0);
        assert_eq!(store.load_job_admission_audit("team-a").unwrap().len(), 0);

        let mut bad_inst_scope =
            research_new_job("k-bad-inst", "team-a", JobType::RunResearchBaseline);
        bad_inst_scope.scope.instruments = vec!["BBCA".to_string()];
        let err = store
            .submit_research_job(
                &bad_inst_scope,
                "team-a",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap_err();
        assert!(matches!(err, DomainError::ValidationError(_)));
        assert_eq!(store.list_jobs().unwrap().len(), 0);
        assert_eq!(store.load_job_admission_audit("team-a").unwrap().len(), 0);

        // Submit original job under team-a.
        let mut orig = research_new_job("p14-key", "team-a", JobType::RunResearchBaseline);
        orig.input_refs = vec!["ref:2".to_string(), "ref:1".to_string()];
        let first = match store
            .submit_research_job(
                &orig,
                "team-a",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap()
        {
            ResearchJobSubmitOutcome::Admitted(sub) => sub,
            other => panic!("expected admitted, got {other:?}"),
        };
        assert!(first.created);
        assert_eq!(store.load_job_admission_audit("team-a").unwrap().len(), 1);

        // Re-submit identical content (reordered input_refs, different requester) -> existing job, NO new audit row (catches M13 & M16).
        let mut resend = orig.clone();
        resend.input_refs = vec!["ref:1".to_string(), "ref:2".to_string()];
        resend.scope.requester = "another-caller".to_string();
        let again = match store
            .submit_research_job(
                &resend,
                "team-a",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap()
        {
            ResearchJobSubmitOutcome::Admitted(sub) => sub,
            other => panic!("expected admitted existing, got {other:?}"),
        };
        assert!(!again.created);
        assert_eq!(again.job.job_id, first.job.job_id);
        assert_eq!(store.list_jobs().unwrap().len(), 1);
        assert_eq!(
            store.load_job_admission_audit("team-a").unwrap().len(),
            1,
            "idempotent return must not write a second audit row"
        );

        // p14 conflict #1: same key, different team (team-b) -> IdempotencyConflict + 1 rejected audit row for team-b (catches M7 team & M15).
        let mut diff_team = orig.clone();
        diff_team.scope.team = "team-b".to_string();
        let err = store
            .submit_research_job(
                &diff_team,
                "team-b",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap_err();
        assert!(matches!(err, DomainError::IdempotencyConflict { .. }));
        let audit_b = store.load_job_admission_audit("team-b").unwrap();
        assert_eq!(audit_b.len(), 1);
        assert!(matches!(
            &audit_b[0].decision,
            JobAdmissionDecision::Rejected { reason_code, .. }
                if reason_code == ADMISSION_REJECT_IDEMPOTENCY_CONFLICT
        ));

        // p14 conflict #2: same key, same team-a, different input_refs -> IdempotencyConflict + 1 rejected audit row.
        let mut diff_refs = orig.clone();
        diff_refs.input_refs = vec!["ref:3".to_string()];
        let err = store
            .submit_research_job(
                &diff_refs,
                "team-a",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap_err();
        assert!(matches!(err, DomainError::IdempotencyConflict { .. }));
        let audit_a = store.load_job_admission_audit("team-a").unwrap();
        assert_eq!(audit_a.len(), 2);
        assert!(matches!(
            &audit_a[1].decision,
            JobAdmissionDecision::Rejected { reason_code, .. }
                if reason_code == ADMISSION_REJECT_IDEMPOTENCY_CONFLICT
        ));

        // Existing job untouched.
        assert_eq!(store.list_jobs().unwrap().len(), 1);
        assert_eq!(
            store.get_job(&first.job.job_id).unwrap().unwrap(),
            first.job
        );
    }

    #[test]
    fn submit_research_job_handles_legacy_v1_row_compatibly_and_conflicts_on_input_refs() {
        use aiges_domain::job::JOB_CONTRACT_VERSION_V1;
        use aiges_domain::{JobContract, JobStatus, JobType};
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let now = ts("2026-12-20T07:00:00Z");
        store
            .register_team(&active_idx_team("team-a", 2), "op", "init")
            .unwrap();

        // Insert a legacy job-contract-v1 row with old placeholders (team="research", instruments=[]).
        let old_payload = serde_json::json!({"date": "2021-02-05"});
        let mut old_job = research_new_job(
            "legacy-research-v1",
            "research",
            JobType::RunResearchBaseline,
        );
        old_job.scope.instruments = vec![];
        old_job.payload = old_payload;
        old_job.input_refs = vec!["db:old".to_string(), "cfg:1".to_string()];
        let job_id = job_id_for_idempotency_key(&old_job.idempotency_key).unwrap();
        let v1_hash = old_job.payload().payload_hash_sha256().unwrap();
        let v1_json = old_job.payload().canonical_json().unwrap();
        let v1_contract = JobContract {
            job_id: job_id.clone(),
            job_type: old_job.job_type,
            contract_version: JOB_CONTRACT_VERSION_V1.to_string(),
            scope: old_job.scope.clone(),
            team_id: None,
            input_refs: old_job.input_refs.clone(),
            idempotency_key: old_job.idempotency_key.clone(),
            payload_hash_sha256: v1_hash.clone(),
            payload_json: v1_json,
            created_at: now,
            scheduled_at: None,
            started_at: None,
            finished_at: None,
            deadline: None,
            timeout_seconds: 60,
            max_attempts: 1,
            attempt_count: 0,
            last_heartbeat_at: None,
            status: JobStatus::Queued,
            result_ref: None,
            error_class: None,
            error_message: None,
        };
        insert_job_row(&store.conn, &v1_contract).unwrap();

        // Re-sending under team-a with ["*"] and reordered input_refs matches v1 row (catches M8).
        let mut resend =
            research_new_job("legacy-research-v1", "team-a", JobType::RunResearchBaseline);
        resend.input_refs = vec!["cfg:1".to_string(), "db:old".to_string()];
        let out = store
            .submit_research_job(
                &resend,
                "team-a",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        match out {
            ResearchJobSubmitOutcome::Admitted(sub) => {
                assert!(!sub.created);
                assert_eq!(sub.job.job_id, job_id);
                assert_eq!(sub.job.contract_version, JOB_CONTRACT_VERSION_V1);
            }
            other => panic!("expected admitted existing v1, got {other:?}"),
        }
        assert_eq!(store.load_job_admission_audit("team-a").unwrap().len(), 0);

        // Different input_refs -> IdempotencyConflict with two distinct hashes + 1 rejected audit row (catches M12).
        let mut diff_refs = resend;
        diff_refs.input_refs = vec!["db:new".to_string()];
        let err = store
            .submit_research_job(
                &diff_refs,
                "team-a",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap_err();
        match err {
            DomainError::IdempotencyConflict {
                existing_payload_hash,
                incoming_payload_hash,
                ..
            } => assert_ne!(existing_payload_hash, incoming_payload_hash),
            other => panic!("expected IdempotencyConflict, got {other:?}"),
        }
        let audits = store.load_job_admission_audit("team-a").unwrap();
        assert_eq!(audits.len(), 1);
        assert!(matches!(
            &audits[0].decision,
            JobAdmissionDecision::Rejected { reason_code, .. }
                if reason_code == ADMISSION_REJECT_IDEMPOTENCY_CONFLICT
        ));
    }

    /// P0B-11-A3: active job counting must be scoped per `team_id`, so a full team A
    /// (both QUEUED and RUNNING) never blocks admission for team B or team C.
    #[test]
    fn submit_research_job_active_count_is_scoped_per_team() {
        use aiges_domain::{JobType, ADMISSION_REJECT_CONCURRENCY_LIMIT};
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let now = ts("2026-12-20T08:00:00Z");
        for tid in ["team-a", "team-b", "team-c"] {
            store
                .register_team(&active_idx_team(tid, 1), "op", "init")
                .unwrap();
        }

        // Fill team-a's 1/1 slot with a QUEUED job.
        let j_a1 = match store
            .submit_research_job(
                &research_new_job("k-iso-a1", "team-a", JobType::RunResearchBaseline),
                "team-a",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap()
        {
            ResearchJobSubmitOutcome::Admitted(sub) => sub.job.job_id,
            other => panic!("expected team-a admitted, got {other:?}"),
        };
        let j_a2 = store
            .submit_research_job(
                &research_new_job("k-iso-a2", "team-a", JobType::RunResearchBaseline),
                "team-a",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(matches!(
            j_a2,
            ResearchJobSubmitOutcome::Rejected { ref reason_code, .. }
                if reason_code == ADMISSION_REJECT_CONCURRENCY_LIMIT
        ));

        // Team B must still be admitted even though Team A is at its QUEUED limit.
        let j_b1 = store
            .submit_research_job(
                &research_new_job("k-iso-b1", "team-b", JobType::RunResearchBaseline),
                "team-b",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(
            matches!(j_b1, ResearchJobSubmitOutcome::Admitted(ref sub) if sub.created),
            "team-b must be admitted while team-a is full (QUEUED), got {j_b1:?}"
        );

        // Claim team-a's job to RUNNING; team-c must still be admitted.
        store.claim_job(&j_a1, now).unwrap().unwrap();
        let j_c1 = store
            .submit_research_job(
                &research_new_job("k-iso-c1", "team-c", JobType::RunResearchBaseline),
                "team-c",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(
            matches!(j_c1, ResearchJobSubmitOutcome::Admitted(ref sub) if sub.created),
            "team-c must be admitted while team-a is full (RUNNING), got {j_c1:?}"
        );
    }

    #[test]
    fn corrupt_running_team_job_is_quarantined_and_frees_max_concurrent_jobs_cap() {
        use aiges_domain::{JobType, ADMISSION_REJECT_CONCURRENCY_LIMIT};
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let now = ts("2026-12-20T06:00:00Z");
        store
            .register_team(&active_idx_team("team-cap1", 1), "op", "init")
            .unwrap();

        let first = match store
            .submit_research_job(
                &research_new_job("k-corrupt-run", "team-cap1", JobType::RunResearchBaseline),
                "team-cap1",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap()
        {
            ResearchJobSubmitOutcome::Admitted(sub) => sub.job.job_id,
            other => panic!("expected admitted, got {other:?}"),
        };
        store.claim_job(&first, now).unwrap().unwrap();

        // While RUNNING, cap 1 blocks a second job.
        let blocked = store
            .submit_research_job(
                &research_new_job("k-next-blocked", "team-cap1", JobType::RunResearchBaseline),
                "team-cap1",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(matches!(
            blocked,
            ResearchJobSubmitOutcome::Rejected { ref reason_code, .. }
                if reason_code == ADMISSION_REJECT_CONCURRENCY_LIMIT
        ));

        // Corrupt the RUNNING row's scope_json, then run reap_stale_jobs (which quarantines active rows).
        store
            .conn
            .execute(
                "UPDATE jobs SET scope_json = '{corrupt' WHERE job_id = ?1",
                params![first.as_str()],
            )
            .unwrap();
        let reaped = store.reap_stale_jobs(now).unwrap();
        assert!(reaped.is_empty());

        // Corrupt RUNNING row is now FAILED, its open attempt is closed, and team-cap1 can submit again.
        let status: String = store
            .conn
            .query_row(
                "SELECT status FROM jobs WHERE job_id = ?1",
                params![first.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "FAILED");
        let attempts = store.load_job_attempts(&first).unwrap();
        assert_eq!(
            attempts[0].outcome,
            Some(aiges_domain::AttemptOutcome::FailedPermanent)
        );

        let next = store
            .submit_research_job(
                &research_new_job(
                    "k-after-quarantine",
                    "team-cap1",
                    JobType::RunResearchBaseline,
                ),
                "team-cap1",
                MarketClass::Equity,
                "IDX",
                InvocationMode::DirectUser,
                now,
            )
            .unwrap();
        assert!(
            matches!(next, ResearchJobSubmitOutcome::Admitted(ref sub) if sub.created),
            "team cap 1 must be freed once corrupt RUNNING row is quarantined, got {next:?}"
        );
    }
}
