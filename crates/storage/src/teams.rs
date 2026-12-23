//! SQLite persistence for the research team/role registry, append-only lifecycle history,
//! job admission audit, and shared cross-team reports (`FR-BOT-01`, `02`, `04`, `05`, ROADMAP B-07).

use aiges_domain::{
    utc_from_text, utc_to_text, validate_job_admission, DomainError, DomainResult, InvocationMode,
    JobAdmissionDecision, MarketClass, ResearchJobAdmissionRequest, SharedTeamReport,
    TeamLifecycle, TeamPermission, TeamRecord, TeamRole,
};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::SqliteMarketStore;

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

    /// Validates a research job admission request against the registered team and ALWAYS records
    /// the outcome (admitted or rejected with reason) in append-only `job_admission_audit`.
    pub fn admit_research_job(
        &mut self,
        req: &ResearchJobAdmissionRequest,
        active_job_count: u32,
        at: DateTime<Utc>,
    ) -> DomainResult<JobAdmissionDecision> {
        let team = self.get_team(&req.team_id)?;
        let decision = validate_job_admission(team.as_ref(), active_job_count, req);
        let (dec_str, reason_code, detail) = match &decision {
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

        self.conn
            .execute(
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
        Ok(decision)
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
            .admit_research_job(&req, 0, ts("2026-12-20T03:00:00Z"))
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
}
