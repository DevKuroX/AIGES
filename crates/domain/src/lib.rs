pub mod api;
pub mod calendar;
pub mod config;
pub mod decision;
pub mod economic_calendar;
pub mod error;
pub mod ewmac;
pub mod execution_safety;
pub mod exit_event;
pub mod forecast;
pub mod identity;
pub mod job;
pub mod market;
pub mod numeric;
pub mod observation;
pub mod preregistration;
pub mod profile;
pub mod provenance;
pub mod quality;
pub mod quarantine;
pub mod saksi;
pub mod team;

pub use calendar::{
    evaluate_all_registered_venues, evaluate_market_clock, evaluate_market_clock_at,
    time_in_session_window, unverified_dates_between, MarketClockAssessment, UnverifiedDateEntry,
    VenueCalendar, VenueCalendarDay, VenueCalendarSession, VenueHolidayConfig, VenueHolidayEntry,
    VenueMarketClockEntry, DEFERRED_NO_PROVIDER, HOLIDAY_OWNER_CONFIG_REASON,
};
pub use config::{
    canonical_config_text, config_sha256, load_cost_model, load_cost_model_from_str,
    load_event_gate_config, load_event_gate_config_from_str, load_gap_profile_config,
    load_gap_profile_config_from_str, load_gap_profile_v2, load_gap_profile_v2_from_str,
    load_market_profile_spec, load_market_profile_spec_from_str, load_master_rules,
    load_master_rules_from_str, load_provider_health_thresholds,
    load_provider_health_thresholds_from_str, load_registry_profile_bundle,
    load_registry_profile_bundle_from_str, load_tier1_master_rules,
    load_tier1_master_rules_from_str, load_venue_holidays_config,
    load_venue_holidays_config_from_str, GapProfileConfigV2, GapProfileInstrumentV2, GapQuantiles,
    CONFIG_STATUS_EXPLORATORY_OD03, COST_MODEL_IDX_EXPLORATORY_VERSION,
    COST_MODEL_SYNTHETIC_FOREX_VERSION, EVENT_GATE_EXPLORATORY_P0_SOURCE,
    EVENT_GATE_EXPLORATORY_P0_STATUS, EVENT_GATE_EXPLORATORY_P0_VERSION,
    GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION, GAP_PROFILE_STATUS_CALIBRATED_OD22,
    GAP_PROFILE_STATUS_EXPLORATORY_OD22, GAP_PROFILE_STATUS_SYNTHETIC_TEST,
    GAP_PROFILE_SYNTHETIC_TEST_VERSION, MARKET_PROFILE_IDX_EQUITY_SOURCE,
    MARKET_PROFILE_IDX_EQUITY_STATUS, MARKET_PROFILE_IDX_EQUITY_VERSION,
    MASTER_RULES_EXPLORATORY_P0_VERSION, MASTER_RULES_TIER1_EXPLORATORY_VERSION,
    PROVIDER_HEALTH_THRESHOLDS_STATUS, PROVIDER_HEALTH_THRESHOLDS_VERSION,
    REGISTRY_PROFILE_BUNDLE_STATUS, REGISTRY_PROFILE_BUNDLE_VERSION,
    RETROSPECTIVE_GAP_PROFILE_LABEL, SWAP_UNIT_ACCOUNT_CURRENCY_PER_LOT_PER_NIGHT,
    VENUE_CALENDAR_EXNESS_V4_VERSION, VENUE_CALENDAR_EXNESS_VERSION, VENUE_HOLIDAYS_OWNER_SOURCE,
};
pub use decision::{
    CommissionCostModel, ComponentRate, CostModel, Direction, EntryMode, EvaluatedResearchRecord,
    EventAssessment, EventDecision, EventGateConfig, EvidenceItem, ExitKind, FxRateQuote,
    GapProfileConfig, GapProfileEntry, MarketContextSnapshot, MarketRegimeState, ResearchCandidate,
    ResearchDecision, ResearchOutput, RiskAssessment, RiskDecision, RiskMasterRules,
    RolloverProfile, SpreadCostModel, SwapCostModel, Tier1MasterRules, TopMoverSnapshotItem,
};
pub use economic_calendar::{
    assess_economic_blackout, load_economic_calendar, load_economic_calendar_from_str,
    load_economic_event_policy, load_economic_event_policy_from_str, EconomicBlackoutAssessment,
    EconomicBlackoutEventRef, EconomicBlackoutStatus, EconomicCalendarCoverage,
    EconomicCalendarUncovered, EconomicCalendarVersion, EconomicEvent, EconomicEventCategory,
    EconomicEventImpact, EconomicEventPolicy, EconomicEventStatus, EconomicEventTime,
    ECONOMIC_CALENDAR_OFFICIAL_V0_1_PATH, ECONOMIC_CALENDAR_OFFICIAL_V0_1_VERSION,
    ECONOMIC_EVENT_POLICY_STATUS_EXPLORATORY, ECONOMIC_EVENT_POLICY_V0_1_PATH,
    ECONOMIC_EVENT_POLICY_V0_1_VERSION, OFFICIAL_SOURCE_HOSTS,
};
pub use error::{DomainError, DomainResult};
pub use ewmac::{
    compute_ewmac_decisions_digest, load_ewmac_run_config, load_ewmac_run_config_from_str,
    load_instrument_spec_config, load_instrument_spec_config_from_str, AuditedValue,
    EwmacAccountConfig, EwmacAccountDecisionRecord, EwmacDecisionKind, EwmacDecisionRecord,
    EwmacLegSpec, EwmacReportCounts, EwmacRunConfig, EwmacSignalCandidate, EwmacTrialIdentity,
    ExitEventFailureRecord, InstrumentSpecConfig, InstrumentSpecEntry, PriorExitEventStatus,
    RecordedQuote, SwapCostInput, SwapMode, ValueStatus, EWMAC_RUN_CONFIG_VERSION,
    EWMAC_STATUS_PREREGISTERED_FORWARD_V1, EWMAC_STATUS_SYNTHETIC_TEST_ONLY, EWMAC_STRATEGY_ID,
    EWMAC_STRATEGY_VERSION, INSTRUMENT_SPECS_DEMO_VERSION, INSTRUMENT_SPECS_EXNESS_MAJOR_VERSION,
    STRATEGY_STORAGE_PROFILE_V1,
};
pub use execution_safety::{
    derive_close_idempotency_key, derive_order_idempotency_key, is_drawdown_breached,
    trading_day_utc, trading_week_utc, validate_human_resolution_actor, validate_non_empty_text,
    validate_order_transition, validate_origin_for_p1501, validate_safe_id, validate_sha256_hex,
    verify_order_matches_consumption, verify_token_consumption_bounds, AccountSafetyStatusReport,
    AuthorizationOrigin, AuthorizationTokenConsumptionRecord, AuthorizationTokenEventKind,
    AuthorizationTokenEventRecord, ConsumeAuthorizationTokenRequest, DispatchKind,
    DispatchLeaseRecord, DrawdownEvaluation, DrawdownHorizon, DrawdownLimits,
    DrawdownPeakResetRecord, EngineRunRecord, EntryActivationAction, EntryActivationEventRecord,
    EquityObservationRecord, FindingSeverity, IssueAuthorizationTokenRequest,
    IssuedAuthorizationToken, KillSwitchEventRecord, KillSwitchReadSource, KillSwitchScope,
    KillSwitchState, KillSwitchStatusReport, KillSwitchTriggerSource, NewOrderRequest,
    OrderAuthorizationProof, OrderBrokerUpdateKind, OrderBrokerUpdateRecord, OrderDirection,
    OrderEventKind, OrderEventRecord, OrderLifecycleState, OrderSubmissionRecord,
    PositionCloseEventRecord, PositionCloseRecord, PositionCloseRequest, PositionCloseState,
    PositionReconciliationEventKind, PositionReconciliationEventRecord, ProtectionStatus,
    ReconciliationFindingKind, ReconciliationFindingRecord, ReconciliationRunRecord,
    ReconciliationStatus, ResolveUnknownCloseByUserRequest, ResolveUnknownOrderByUserRequest,
    TokenRejection, UserUnknownCloseChoice, UserUnknownOrderChoice,
    DEFAULT_DISPATCH_MAX_DURATION_SECS, DISPATCH_LOCAL_MARGIN_SECS,
    DISPATCH_MUTATION_HTTP_TIMEOUT_SECS, DISPATCH_READ_HTTP_TIMEOUT_SECS,
    GLOBAL_KILL_SWITCH_SCOPE_KEY, MAX_USER_RESOLUTION_SNAPSHOT_AGE_SECS,
    PROPOSED_RECONCILE_INTERVAL_SECS, PROPOSED_RECONCILE_MAX_AGE_SECS, REASON_ACCOUNT_MISMATCH,
    REASON_AUTHORIZATION_MISMATCH, REASON_BLOCKING_CLOSE_FOR_POSITION,
    REASON_BROKER_OUTCOME_UNKNOWN, REASON_BROKER_REJECTED, REASON_CLOCK_ROLLBACK,
    REASON_CLOSE_CONFIRMED, REASON_CLOSE_REJECTED, REASON_CLOSE_SUBMITTED, REASON_CLOSE_UNKNOWN,
    REASON_CLOSE_VOLUME_EXCEEDS_POSITION, REASON_DIRECTION_MISMATCH, REASON_DISPATCH_PREEMPTED,
    REASON_DRAWDOWN_LIMIT, REASON_DRAWDOWN_LIMITS_NOT_CONFIGURED, REASON_ENTRY_ACTIVATED,
    REASON_ENTRY_DEACTIVATED, REASON_ENTRY_NOT_ACTIVE, REASON_ENTRY_NOT_ACTIVE_FOR_CURRENT_RUN,
    REASON_FORBIDDEN_ORIGIN, REASON_KILL_SWITCH_ACTIVE, REASON_KILL_SWITCH_REVOKED,
    REASON_MANUAL_ACTIVATION, REASON_MANUAL_DEACTIVATION, REASON_MIN_ELAPSED_NOT_MET,
    REASON_NO_CLEAN_RECONCILIATION_FOR_RUN, REASON_NO_ENGINE_RUN, REASON_OPERATION_POLL_TIMEOUT,
    REASON_ORDER_MISMATCH, REASON_PERIODIC_ABANDONED_TO_UNKNOWN,
    REASON_PERIODIC_CLOSE_ABANDONED_TO_UNKNOWN, REASON_POSITION_ACK_DIVERGENCE,
    REASON_POSITION_ACK_EXTERNAL, REASON_POSITION_CLOSED_AT_BROKER,
    REASON_POSITION_NOT_FOUND_IN_SNAPSHOT, REASON_PRE_SEND_SNAPSHOT_FAILED,
    REASON_PRICE_WORSE_THAN_BOUND, REASON_REAL_ACCOUNT_REJECTED,
    REASON_RECONCILE_AMBIGUOUS_MATCHES, REASON_RECONCILE_CLOSE_AMBIGUOUS,
    REASON_RECONCILE_CLOSE_POSITION_GONE, REASON_RECONCILE_CLOSE_VOLUME_REDUCED,
    REASON_RECONCILE_FILLED, REASON_RECONCILE_REJECTED, REASON_RECONCILE_UNPROTECTED_NO_OP_ID,
    REASON_RECONCILE_ZERO_MATCHES, REASON_RECONCILIATION_FAILED, REASON_RECONCILIATION_MISMATCH,
    REASON_RECONCILIATION_STALE, REASON_REQUEST_HASH_MISMATCH, REASON_SNAPSHOT_CONTRADICTS_CHOICE,
    REASON_STALE_POSITION_SNAPSHOT, REASON_STALE_SNAPSHOT,
    REASON_STARTUP_RECOVERY_CLOSE_TO_UNKNOWN, REASON_STARTUP_RECOVERY_SUBMITTED_TO_UNKNOWN,
    REASON_STOP_LOSS_MISMATCH, REASON_SUBMITTED_ORDER_BLOCKS_ACCOUNT, REASON_SYMBOL_MISMATCH,
    REASON_TOKEN_ALREADY_BOUND_TO_ORDER, REASON_TOKEN_ALREADY_CONSUMED, REASON_TOKEN_CONSUMED,
    REASON_TOKEN_EXPIRED, REASON_TOKEN_ISSUED, REASON_TOKEN_ISSUED_BEFORE_KILL_SWITCH,
    REASON_TOKEN_NOT_CONSUMED, REASON_TOKEN_NOT_FOUND, REASON_TOKEN_REVOKED,
    REASON_UNKNOWN_ORDER_BLOCKS_ACCOUNT, REASON_UNPROTECTED_POSITION_MISSING_SL,
    REASON_UNRESOLVED_CLOSE_BLOCKS_ACCOUNT, REASON_USER_RESOLVED_CLOSED,
    REASON_USER_RESOLVED_FILLED, REASON_USER_RESOLVED_NOT_CLOSED, REASON_USER_RESOLVED_NOT_FILLED,
    REASON_VERDICT_HASH_MISMATCH, REASON_VOLUME_EXCEEDS_BOUND, REASON_WARNINGS_HASH_MISMATCH,
};
pub use exit_event::{
    validate_exit_event, ExitEvent, ExitEventDisposition, ExitEventRejection,
    ExitEventSequenceState, PositionState, EXIT_EVENT_CONTRACT_VERSION, EXIT_EVENT_ID_MAX_CHARS,
    EXIT_EVENT_REASON_MAX_CHARS,
};
pub use forecast::{
    load_forecast_combination_config, load_forecast_combination_config_from_str, CombinedDecision,
    FamilyForecastBreakdown, ForecastCombinationConfig, ForecastCombinationOutput, ForecastValue,
    GateCounterfactualRecord, GateOutcome, GateStatus, InterFamilyWeighting,
    IntraFamilyAggregation, RegimeSizingContext, SourceDeclaration, SourceOutputContract,
    CONFIG_STATUS_EXPLORATORY_OD17, CONFIG_STATUS_LOCKED_K48_K51,
    FORECAST_COMBINATION_EWMAC_V1_VERSION, FORECAST_COMBINATION_EXPLORATORY_VERSION,
};
pub use identity::{
    CanonicalInstrument, CanonicalInstrumentId, ContractType, CurrencyCode, EquityReference,
    ExternalId, InstrumentRegistration, Isin, Listing, ListingId, MarketClass, Provider,
    ProviderId, Symbol, Venue, VenueId, VenueKind, VenueSegment,
};
pub use job::{
    canonical_json_string, job_id_for_idempotency_key, AttemptOutcome, Clock, ErrorClass,
    FixedClock, JobAttempt, JobContract, JobId, JobPayload, JobScope, JobStatus, JobType, NewJob,
    ReportContract, JOB_CONTRACT_VERSION, MAX_JOB_ATTEMPTS, MAX_JOB_TIMEOUT_SECONDS,
    REPORT_SCHEMA_VERSION,
};
pub use market::{
    CorporateActionEvent, CorporateActionType, DailyBar, IndexBar, PriceAdjustmentBasis,
    TradingStateEvent, AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE,
};
pub use numeric::{
    decimal_from_canonical_text, decimal_legacy_debug_text, decimal_to_canonical_text,
    round_down_to_increment, round_up_to_increment,
};
pub use observation::{
    BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis, InstrumentEventObservation,
    InstrumentEventType, Observation, ObservationKind, ObservationValue, PriceSemantic,
    QuoteObservation, TradeObservation, VolumeKind,
};
pub use preregistration::{
    parse_preregistration_document_from_str, preregistration_sha256_lf, EwmacDataPurpose,
    PreregisteredForwardOriginProof, PreregistrationDocument, RealForwardAuditInput,
    RealProvenanceAuditInput, StrategyOriginProof, CALENDAR_SHA256_PENDING_P0A25,
    DECISION_ROLE_FORWARD, DECISION_ROLE_PRE_ACTIVATION_REPLAY, EWMAC_V1_FORWARD_START_UTC,
    OD08_UNDECIDED_MARKER, PREREGISTRATION_EWMAC_V1_ID, PREREGISTRATION_EWMAC_V1_PATH,
    PREREGISTRATION_EWMAC_V1_SHA256, PREREGISTRATION_SCHEMA_VERSION_V1,
    REASON_HISTORICAL_EVALUATION_LOCKED, REASON_MIXED_OR_INVALID_REAL_ORIGIN,
    REASON_PREREGISTRATION_HASH_MISMATCH, REASON_PREREGISTRATION_MISMATCH,
    SWAP_ZERO_EXPLORATORY_LABEL,
};
pub use profile::{
    evaluate_provider_health, resolve_profile_at, DataWindow, DerivedMarketMetrics, DerivedMetric,
    ListingMarketProfile, LookupPolicy, MarketProfile, MarketProfileDerivation, MarketProfileSpec,
    ProfileLookupError, ProfileOriginMode, ProfileValidity, ProviderHealthMetrics,
    ProviderHealthStatus, ProviderHealthThresholdPair, ProviderHealthThresholdsSpec,
    ProviderMetricValue, RegistryProfileBundle, ResolvedMarketProfile, TickSizeTier,
    ATR_PCT_FORMULA_VERSION, AVG_DAILY_VALUE_IDR_FORMULA_VERSION,
    ESTIMATED_SPREAD_BPS_ASSUMED_FORMULA_VERSION, ESTIMATED_SPREAD_BPS_FORMULA_VERSION,
    RETROSPECTIVE_PROFILE_DISCLOSURE,
};
pub use provenance::{
    utc_from_text, utc_to_text, DataOriginClass, IntegrityReport, PointInTime, ProvenanceRecord,
    RawArtifact, SyntheticOriginProof, SyntheticProvenanceAuditInput, TimestampSet,
    REASON_NON_SYNTHETIC_INPUT,
};
pub use quality::{Availability, DataQuality};
pub use quarantine::{QuarantineReason, QuarantineRecord, QuarantineSeverity};
pub use rust_decimal::Decimal;
pub use rust_decimal_macros::dec;
pub use saksi::{
    replay_json_text, CandidateLifecycle, CohortSummary, PreSignalSnapshot, SaksiCohort,
    SaksiOutcome, SaksiReport, SaksiTradeResult, SimulationManifest, Tier2Audit, Tier2Breakdown,
    Tier2PortfolioSnapshot, Tier2SkipReason, LEGACY_DIGEST_VERSION,
};
pub use team::{
    schedule_team_work, validate_job_admission, InvocationMode, JobAdmissionDecision,
    ResearchJobAdmissionRequest, ScheduleDecision, SharedTeamReport, TeamLifecycle, TeamPermission,
    TeamRecord, TeamRole, ADMISSION_REJECT_BYPASS_FORBIDDEN, ADMISSION_REJECT_CONCURRENCY_LIMIT,
    ADMISSION_REJECT_INSTRUMENT, ADMISSION_REJECT_MARKET_CLASS, ADMISSION_REJECT_PERMISSION,
    ADMISSION_REJECT_TEAM_INACTIVE, ADMISSION_REJECT_TEAM_UNREGISTERED, ADMISSION_REJECT_VENUE,
    MAX_TEAM_ID_CHARS, SHARED_TEAM_REPORT_VERSION,
};
