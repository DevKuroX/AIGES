-- P0A-18 (T0-15, AUD-P0-STORAGE-15, AUD-P0-STORAGE-30):
-- 1. Add `occurrence` column to corporate_action_events, trading_state_events, and
--    quarantine_records (preserving all legacy duplicate rows without deletion).
-- 2. Backfill `occurrence` via ROW_NUMBER() OVER (PARTITION BY <content>, ORDER BY id)
--    using COALESCE(col, x'00') so NULL and '' stay distinct.
-- 3. Create natural UNIQUE INDEXes matching the exact COALESCE expressions.
-- 4. Install BEFORE UPDATE / BEFORE DELETE append-only triggers on the 3 event tables
--    (AFTER backfilling occurrence).
-- 5. Install BEFORE INSERT append-only triggers on ALL 22 append-only tables so
--    INSERT OR REPLACE is rejected regardless of PRAGMA recursive_triggers, checking
--    EVERY unique key (PK, INTEGER PRIMARY KEY, UNIQUE column, partial unique index,
--    and natural-key unique index).

-- ---------------------------------------------------------------------------
-- 1. Add `occurrence` column
-- ---------------------------------------------------------------------------
ALTER TABLE corporate_action_events
    ADD COLUMN occurrence INTEGER NOT NULL DEFAULT 1 CHECK (occurrence >= 1);

ALTER TABLE trading_state_events
    ADD COLUMN occurrence INTEGER NOT NULL DEFAULT 1 CHECK (occurrence >= 1);

ALTER TABLE quarantine_records
    ADD COLUMN occurrence INTEGER NOT NULL DEFAULT 1 CHECK (occurrence >= 1);

-- ---------------------------------------------------------------------------
-- 2. Backfill `occurrence` for existing rows (no rows deleted, no content altered)
-- ---------------------------------------------------------------------------
UPDATE corporate_action_events
SET occurrence = ranked.rn
FROM (
    SELECT id,
           ROW_NUMBER() OVER (
               PARTITION BY
                   form_code,
                   form_name,
                   COALESCE(data_id, x'00'),
                   data_version,
                   COALESCE(correction_from, x'00'),
                   canonical_instrument_id,
                   symbol,
                   COALESCE(isin, x'00'),
                   COALESCE(issuer_name, x'00'),
                   COALESCE(issuer_status, x'00'),
                   action_type,
                   raw_jenis_form,
                   COALESCE(letter_number, x'00'),
                   COALESCE(subject, x'00'),
                   COALESCE(submit_datetime, x'00'),
                   COALESCE(effective_date, x'00'),
                   COALESCE(cum_date, x'00'),
                   COALESCE(ex_date, x'00'),
                   COALESCE(dps_datetime, x'00'),
                   COALESCE(payment_date, x'00'),
                   COALESCE(ratio_numerator, x'00'),
                   COALESCE(ratio_denominator, x'00'),
                   is_post_ex_revision,
                   source_product,
                   source_file,
                   COALESCE(event_time, x'00'),
                   COALESCE(source_published_at, x'00'),
                   COALESCE(available_at, x'00'),
                   COALESCE(valid_from, x'00'),
                   COALESCE(valid_to, x'00'),
                   COALESCE(source_time_raw, x'00')
               ORDER BY id
           ) AS rn
    FROM corporate_action_events
) AS ranked
WHERE corporate_action_events.id = ranked.id;

UPDATE trading_state_events
SET occurrence = ranked.rn
FROM (
    SELECT id,
           ROW_NUMBER() OVER (
               PARTITION BY
                   venue_id,
                   session_date,
                   orderbook_id,
                   COALESCE(symbol, x'00'),
                   COALESCE(isin, x'00'),
                   COALESCE(venue_segment, x'00'),
                   timestamp_ns,
                   trading_state,
                   reason,
                   source_product,
                   source_file
               ORDER BY id
           ) AS rn
    FROM trading_state_events
) AS ranked
WHERE trading_state_events.id = ranked.id;

UPDATE quarantine_records
SET occurrence = ranked.rn
FROM (
    SELECT id,
           ROW_NUMBER() OVER (
               PARTITION BY
                   run_id,
                   source_product,
                   source_file,
                   record_locator,
                   COALESCE(symbol, x'00'),
                   severity,
                   reason,
                   detail,
                   raw_excerpt
               ORDER BY id
           ) AS rn
    FROM quarantine_records
) AS ranked
WHERE quarantine_records.id = ranked.id;

-- ---------------------------------------------------------------------------
-- 3. Natural UNIQUE INDEXes (exact COALESCE expressions match WHERE NOT EXISTS)
-- ---------------------------------------------------------------------------
CREATE UNIQUE INDEX idx_corporate_action_events_natural
    ON corporate_action_events (
        form_code,
        form_name,
        COALESCE(data_id, x'00'),
        data_version,
        COALESCE(correction_from, x'00'),
        canonical_instrument_id,
        symbol,
        COALESCE(isin, x'00'),
        COALESCE(issuer_name, x'00'),
        COALESCE(issuer_status, x'00'),
        action_type,
        raw_jenis_form,
        COALESCE(letter_number, x'00'),
        COALESCE(subject, x'00'),
        COALESCE(submit_datetime, x'00'),
        COALESCE(effective_date, x'00'),
        COALESCE(cum_date, x'00'),
        COALESCE(ex_date, x'00'),
        COALESCE(dps_datetime, x'00'),
        COALESCE(payment_date, x'00'),
        COALESCE(ratio_numerator, x'00'),
        COALESCE(ratio_denominator, x'00'),
        is_post_ex_revision,
        source_product,
        source_file,
        COALESCE(event_time, x'00'),
        COALESCE(source_published_at, x'00'),
        COALESCE(available_at, x'00'),
        COALESCE(valid_from, x'00'),
        COALESCE(valid_to, x'00'),
        COALESCE(source_time_raw, x'00'),
        occurrence
    );

CREATE UNIQUE INDEX idx_trading_state_events_natural
    ON trading_state_events (
        venue_id,
        session_date,
        orderbook_id,
        COALESCE(symbol, x'00'),
        COALESCE(isin, x'00'),
        COALESCE(venue_segment, x'00'),
        timestamp_ns,
        trading_state,
        reason,
        source_product,
        source_file,
        occurrence
    );

CREATE UNIQUE INDEX idx_quarantine_records_natural
    ON quarantine_records (
        run_id,
        source_product,
        source_file,
        record_locator,
        COALESCE(symbol, x'00'),
        severity,
        reason,
        detail,
        raw_excerpt,
        occurrence
    );

-- ---------------------------------------------------------------------------
-- 4. BEFORE UPDATE / BEFORE DELETE append-only triggers for the 3 event tables
-- ---------------------------------------------------------------------------
CREATE TRIGGER trg_corporate_action_events_no_update
BEFORE UPDATE ON corporate_action_events
BEGIN
    SELECT RAISE(ABORT, 'corporate_action_events is append-only');
END;

CREATE TRIGGER trg_corporate_action_events_no_delete
BEFORE DELETE ON corporate_action_events
BEGIN
    SELECT RAISE(ABORT, 'corporate_action_events is append-only');
END;

CREATE TRIGGER trg_trading_state_events_no_update
BEFORE UPDATE ON trading_state_events
BEGIN
    SELECT RAISE(ABORT, 'trading_state_events is append-only');
END;

CREATE TRIGGER trg_trading_state_events_no_delete
BEFORE DELETE ON trading_state_events
BEGIN
    SELECT RAISE(ABORT, 'trading_state_events is append-only');
END;

CREATE TRIGGER trg_quarantine_records_no_update
BEFORE UPDATE ON quarantine_records
BEGIN
    SELECT RAISE(ABORT, 'quarantine_records is append-only');
END;

CREATE TRIGGER trg_quarantine_records_no_delete
BEFORE DELETE ON quarantine_records
BEGIN
    SELECT RAISE(ABORT, 'quarantine_records is append-only');
END;

-- ---------------------------------------------------------------------------
-- 5. BEFORE INSERT append-only triggers (refuse INSERT OR REPLACE without
--    requiring PRAGMA recursive_triggers) on all 22 append-only tables
--    Tables without an INTEGER PRIMARY KEY also check the implicit rowid, which is a
--    unique key too: REPLACE may name it and would delete that row (P0A-18-A1).
--    `occurrence` is NOT NULL DEFAULT 1: OR REPLACE turns a NULL into 1 only after this
--    trigger ran, so the three event triggers compare a NULL as 1 (P0A-18-A3).
-- ---------------------------------------------------------------------------

-- 1. raw_artifacts: PK (run_id, artifact_id)
CREATE TRIGGER trg_raw_artifacts_no_replace
BEFORE INSERT ON raw_artifacts
WHEN EXISTS (
    SELECT 1 FROM raw_artifacts
    WHERE run_id = NEW.run_id
      AND artifact_id = NEW.artifact_id
)
  OR EXISTS (SELECT 1 FROM raw_artifacts WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'raw_artifacts is append-only');
END;

-- 2. daily_bars: PK observation_id, UNIQUE corrects, partial idx_daily_bars_first
CREATE TRIGGER trg_daily_bars_no_replace
BEFORE INSERT ON daily_bars
WHEN (NEW.observation_id IS NOT NULL AND EXISTS (
         SELECT 1 FROM daily_bars WHERE observation_id = NEW.observation_id
     ))
  OR (NEW.corrects IS NOT NULL AND EXISTS (
         SELECT 1 FROM daily_bars WHERE corrects = NEW.corrects
     ))
  OR (NEW.corrects IS NULL AND EXISTS (
         SELECT 1 FROM daily_bars
         WHERE corrects IS NULL
           AND source_product = NEW.source_product
           AND trade_date = NEW.trade_date
           AND venue_segment = NEW.venue_segment
           AND symbol = NEW.symbol
           AND listing_id = NEW.listing_id
     ))
BEGIN
    SELECT RAISE(ABORT, 'daily_bars is append-only');
END;

-- 3. index_bars: PK observation_id, UNIQUE corrects, partial idx_index_bars_first
CREATE TRIGGER trg_index_bars_no_replace
BEFORE INSERT ON index_bars
WHEN (NEW.observation_id IS NOT NULL AND EXISTS (
         SELECT 1 FROM index_bars WHERE observation_id = NEW.observation_id
     ))
  OR (NEW.corrects IS NOT NULL AND EXISTS (
         SELECT 1 FROM index_bars WHERE corrects = NEW.corrects
     ))
  OR (NEW.corrects IS NULL AND EXISTS (
         SELECT 1 FROM index_bars
         WHERE corrects IS NULL
           AND source_product = NEW.source_product
           AND trade_date = NEW.trade_date
           AND index_name = NEW.index_name
           AND listing_id = NEW.listing_id
     ))
BEGIN
    SELECT RAISE(ABORT, 'index_bars is append-only');
END;

-- 4. intraday_bars: PK observation_id, UNIQUE corrects, partial idx_intraday_bars_first
CREATE TRIGGER trg_intraday_bars_no_replace
BEFORE INSERT ON intraday_bars
WHEN (NEW.observation_id IS NOT NULL AND EXISTS (
         SELECT 1 FROM intraday_bars WHERE observation_id = NEW.observation_id
     ))
  OR (NEW.corrects IS NOT NULL AND EXISTS (
         SELECT 1 FROM intraday_bars WHERE corrects = NEW.corrects
     ))
  OR (NEW.corrects IS NULL AND EXISTS (
         SELECT 1 FROM intraday_bars
         WHERE corrects IS NULL
           AND listing_id = NEW.listing_id
           AND timeframe = NEW.timeframe
           AND period_start = NEW.period_start
           AND price_basis = NEW.price_basis
     ))
BEGIN
    SELECT RAISE(ABORT, 'intraday_bars is append-only');
END;

-- 5. evaluated_research_records: PK signal_id
CREATE TRIGGER trg_evaluated_research_records_no_replace
BEFORE INSERT ON evaluated_research_records
WHEN EXISTS (
    SELECT 1 FROM evaluated_research_records
    WHERE signal_id = NEW.signal_id
)
  OR EXISTS (SELECT 1 FROM evaluated_research_records WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'evaluated_research_records is append-only');
END;

-- 6. saksi_runs: PK run_id
CREATE TRIGGER trg_saksi_runs_no_replace
BEFORE INSERT ON saksi_runs
WHEN EXISTS (
    SELECT 1 FROM saksi_runs
    WHERE run_id = NEW.run_id
)
  OR EXISTS (SELECT 1 FROM saksi_runs WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'saksi_runs is append-only');
END;

-- 7. saksi_evidence_ledger: PK (run_id, signal_id, cohort)
CREATE TRIGGER trg_saksi_evidence_ledger_no_replace
BEFORE INSERT ON saksi_evidence_ledger
WHEN EXISTS (
    SELECT 1 FROM saksi_evidence_ledger
    WHERE run_id = NEW.run_id
      AND signal_id = NEW.signal_id
      AND cohort = NEW.cohort
)
  OR EXISTS (SELECT 1 FROM saksi_evidence_ledger WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'saksi_evidence_ledger is append-only');
END;

-- 8. job_reports: PK report_id
CREATE TRIGGER trg_job_reports_no_replace
BEFORE INSERT ON job_reports
WHEN EXISTS (
    SELECT 1 FROM job_reports
    WHERE report_id = NEW.report_id
)
  OR EXISTS (SELECT 1 FROM job_reports WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'job_reports is append-only');
END;

-- 9. ledger_segment_refs: PK (ledger_ref_id, segment_id)
CREATE TRIGGER trg_ledger_segment_refs_no_replace
BEFORE INSERT ON ledger_segment_refs
WHEN EXISTS (
    SELECT 1 FROM ledger_segment_refs
    WHERE ledger_ref_id = NEW.ledger_ref_id
      AND segment_id = NEW.segment_id
)
  OR EXISTS (SELECT 1 FROM ledger_segment_refs WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'ledger_segment_refs is append-only');
END;

-- 10. exit_events: PK (signal_id, event_seq), UNIQUE event_id
CREATE TRIGGER trg_exit_events_no_replace
BEFORE INSERT ON exit_events
WHEN EXISTS (
         SELECT 1 FROM exit_events
         WHERE signal_id = NEW.signal_id
           AND event_seq = NEW.event_seq
     )
  OR EXISTS (
         SELECT 1 FROM exit_events
         WHERE event_id = NEW.event_id
     )
  OR EXISTS (SELECT 1 FROM exit_events WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'exit_events is append-only');
END;

-- 11. exit_event_journal: INTEGER PRIMARY KEY journal_seq
CREATE TRIGGER trg_exit_event_journal_no_replace
BEFORE INSERT ON exit_event_journal
WHEN NEW.journal_seq IS NOT NULL
 AND EXISTS (
     SELECT 1 FROM exit_event_journal
     WHERE journal_seq = NEW.journal_seq
 )
BEGIN
    SELECT RAISE(ABORT, 'exit_event_journal is append-only');
END;

-- 12. team_lifecycle_events: INTEGER PRIMARY KEY event_seq
CREATE TRIGGER trg_team_lifecycle_events_no_replace
BEFORE INSERT ON team_lifecycle_events
WHEN NEW.event_seq IS NOT NULL
 AND EXISTS (
     SELECT 1 FROM team_lifecycle_events
     WHERE event_seq = NEW.event_seq
 )
BEGIN
    SELECT RAISE(ABORT, 'team_lifecycle_events is append-only');
END;

-- 13. job_admission_audit: INTEGER PRIMARY KEY audit_seq
CREATE TRIGGER trg_job_admission_audit_no_replace
BEFORE INSERT ON job_admission_audit
WHEN NEW.audit_seq IS NOT NULL
 AND EXISTS (
     SELECT 1 FROM job_admission_audit
     WHERE audit_seq = NEW.audit_seq
 )
BEGIN
    SELECT RAISE(ABORT, 'job_admission_audit is append-only');
END;

-- 14. shared_team_reports: PK report_id
CREATE TRIGGER trg_shared_team_reports_no_replace
BEFORE INSERT ON shared_team_reports
WHEN EXISTS (
    SELECT 1 FROM shared_team_reports
    WHERE report_id = NEW.report_id
)
  OR EXISTS (SELECT 1 FROM shared_team_reports WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'shared_team_reports is append-only');
END;

-- 15. research_decision_records: INTEGER PRIMARY KEY record_seq, UNIQUE record_id
CREATE TRIGGER trg_research_decision_records_no_replace
BEFORE INSERT ON research_decision_records
WHEN (NEW.record_seq IS NOT NULL AND EXISTS (
         SELECT 1 FROM research_decision_records WHERE record_seq = NEW.record_seq
     ))
  OR EXISTS (
         SELECT 1 FROM research_decision_records WHERE record_id = NEW.record_id
     )
BEGIN
    SELECT RAISE(ABORT, 'research_decision_records is append-only');
END;

-- 16. raw_payloads: PK (provider, payload_sha256)
CREATE TRIGGER trg_raw_payloads_no_replace
BEFORE INSERT ON raw_payloads
WHEN EXISTS (
    SELECT 1 FROM raw_payloads
    WHERE provider = NEW.provider
      AND payload_sha256 = NEW.payload_sha256
)
  OR EXISTS (SELECT 1 FROM raw_payloads WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'raw_payloads is append-only');
END;

-- 17. raw_payload_pages: INTEGER PRIMARY KEY page_id, UNIQUE (job_id, page_seq)
CREATE TRIGGER trg_raw_payload_pages_no_replace
BEFORE INSERT ON raw_payload_pages
WHEN (NEW.page_id IS NOT NULL AND EXISTS (
         SELECT 1 FROM raw_payload_pages WHERE page_id = NEW.page_id
     ))
  OR EXISTS (
         SELECT 1 FROM raw_payload_pages
         WHERE job_id = NEW.job_id
           AND page_seq = NEW.page_seq
     )
BEGIN
    SELECT RAISE(ABORT, 'raw_payload_pages is append-only');
END;

-- 18. saksi_run_price_versions: PK run_id
CREATE TRIGGER trg_saksi_run_price_versions_no_replace
BEFORE INSERT ON saksi_run_price_versions
WHEN EXISTS (
    SELECT 1 FROM saksi_run_price_versions
    WHERE run_id = NEW.run_id
)
  OR EXISTS (SELECT 1 FROM saksi_run_price_versions WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'saksi_run_price_versions is append-only');
END;

-- 19. saksi_decision_price_snapshots: PK (run_id, signal_id)
CREATE TRIGGER trg_saksi_decision_price_snapshots_no_replace
BEFORE INSERT ON saksi_decision_price_snapshots
WHEN EXISTS (
    SELECT 1 FROM saksi_decision_price_snapshots
    WHERE run_id = NEW.run_id
      AND signal_id = NEW.signal_id
)
  OR EXISTS (SELECT 1 FROM saksi_decision_price_snapshots WHERE rowid = NEW.rowid)
BEGIN
    SELECT RAISE(ABORT, 'saksi_decision_price_snapshots is append-only');
END;

-- 20. corporate_action_events: INTEGER PRIMARY KEY id, idx_corporate_action_events_natural
CREATE TRIGGER trg_corporate_action_events_no_replace
BEFORE INSERT ON corporate_action_events
WHEN (NEW.id IS NOT NULL AND EXISTS (
         SELECT 1 FROM corporate_action_events WHERE id = NEW.id
     ))
  OR EXISTS (
         SELECT 1 FROM corporate_action_events
         WHERE form_code = NEW.form_code
           AND form_name = NEW.form_name
           AND COALESCE(data_id, x'00') = COALESCE(NEW.data_id, x'00')
           AND data_version = NEW.data_version
           AND COALESCE(correction_from, x'00') = COALESCE(NEW.correction_from, x'00')
           AND canonical_instrument_id = NEW.canonical_instrument_id
           AND symbol = NEW.symbol
           AND COALESCE(isin, x'00') = COALESCE(NEW.isin, x'00')
           AND COALESCE(issuer_name, x'00') = COALESCE(NEW.issuer_name, x'00')
           AND COALESCE(issuer_status, x'00') = COALESCE(NEW.issuer_status, x'00')
           AND action_type = NEW.action_type
           AND raw_jenis_form = NEW.raw_jenis_form
           AND COALESCE(letter_number, x'00') = COALESCE(NEW.letter_number, x'00')
           AND COALESCE(subject, x'00') = COALESCE(NEW.subject, x'00')
           AND COALESCE(submit_datetime, x'00') = COALESCE(NEW.submit_datetime, x'00')
           AND COALESCE(effective_date, x'00') = COALESCE(NEW.effective_date, x'00')
           AND COALESCE(cum_date, x'00') = COALESCE(NEW.cum_date, x'00')
           AND COALESCE(ex_date, x'00') = COALESCE(NEW.ex_date, x'00')
           AND COALESCE(dps_datetime, x'00') = COALESCE(NEW.dps_datetime, x'00')
           AND COALESCE(payment_date, x'00') = COALESCE(NEW.payment_date, x'00')
           AND COALESCE(ratio_numerator, x'00') = COALESCE(NEW.ratio_numerator, x'00')
           AND COALESCE(ratio_denominator, x'00') = COALESCE(NEW.ratio_denominator, x'00')
           AND is_post_ex_revision = NEW.is_post_ex_revision
           AND source_product = NEW.source_product
           AND source_file = NEW.source_file
           AND COALESCE(event_time, x'00') = COALESCE(NEW.event_time, x'00')
           AND COALESCE(source_published_at, x'00') = COALESCE(NEW.source_published_at, x'00')
           AND COALESCE(available_at, x'00') = COALESCE(NEW.available_at, x'00')
           AND COALESCE(valid_from, x'00') = COALESCE(NEW.valid_from, x'00')
           AND COALESCE(valid_to, x'00') = COALESCE(NEW.valid_to, x'00')
           AND COALESCE(source_time_raw, x'00') = COALESCE(NEW.source_time_raw, x'00')
           AND occurrence = COALESCE(NEW.occurrence, 1)
     )
BEGIN
    SELECT RAISE(ABORT, 'corporate_action_events is append-only');
END;

-- 21. trading_state_events: INTEGER PRIMARY KEY id, idx_trading_state_events_natural
CREATE TRIGGER trg_trading_state_events_no_replace
BEFORE INSERT ON trading_state_events
WHEN (NEW.id IS NOT NULL AND EXISTS (
         SELECT 1 FROM trading_state_events WHERE id = NEW.id
     ))
  OR EXISTS (
         SELECT 1 FROM trading_state_events
         WHERE venue_id = NEW.venue_id
           AND session_date = NEW.session_date
           AND orderbook_id = NEW.orderbook_id
           AND COALESCE(symbol, x'00') = COALESCE(NEW.symbol, x'00')
           AND COALESCE(isin, x'00') = COALESCE(NEW.isin, x'00')
           AND COALESCE(venue_segment, x'00') = COALESCE(NEW.venue_segment, x'00')
           AND timestamp_ns = NEW.timestamp_ns
           AND trading_state = NEW.trading_state
           AND reason = NEW.reason
           AND source_product = NEW.source_product
           AND source_file = NEW.source_file
           AND occurrence = COALESCE(NEW.occurrence, 1)
     )
BEGIN
    SELECT RAISE(ABORT, 'trading_state_events is append-only');
END;

-- 22. quarantine_records: INTEGER PRIMARY KEY id, idx_quarantine_records_natural
CREATE TRIGGER trg_quarantine_records_no_replace
BEFORE INSERT ON quarantine_records
WHEN (NEW.id IS NOT NULL AND EXISTS (
         SELECT 1 FROM quarantine_records WHERE id = NEW.id
     ))
  OR EXISTS (
         SELECT 1 FROM quarantine_records
         WHERE run_id = NEW.run_id
           AND source_product = NEW.source_product
           AND source_file = NEW.source_file
           AND record_locator = NEW.record_locator
           AND COALESCE(symbol, x'00') = COALESCE(NEW.symbol, x'00')
           AND severity = NEW.severity
           AND reason = NEW.reason
           AND detail = NEW.detail
           AND raw_excerpt = NEW.raw_excerpt
           AND occurrence = COALESCE(NEW.occurrence, 1)
     )
BEGIN
    SELECT RAISE(ABORT, 'quarantine_records is append-only');
END;
