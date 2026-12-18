pub mod decision;
pub mod error;
pub mod identity;
pub mod market;
pub mod observation;
pub mod profile;
pub mod provenance;
pub mod quality;
pub mod quarantine;
pub mod saksi;

pub use decision::{
    CostModel, Direction, EntryMode, EvaluatedResearchRecord, EventAssessment, EventDecision,
    EvidenceItem, MarketContextSnapshot, MarketRegimeState, ResearchCandidate, ResearchDecision,
    ResearchOutput, RiskAssessment, RiskDecision, RiskMasterRules, TopMoverSnapshotItem,
};
pub use error::{DomainError, DomainResult};
pub use identity::{
    CanonicalInstrument, CanonicalInstrumentId, ContractType, CurrencyCode, EquityReference,
    ExternalId, InstrumentRegistration, Isin, Listing, ListingId, MarketClass, Provider,
    ProviderId, Symbol, Venue, VenueId, VenueKind, VenueSegment,
};
pub use market::{
    CorporateActionEvent, CorporateActionType, DailyBar, IndexBar, PriceAdjustmentBasis,
    TradingStateEvent, AVAILABILITY_NOTE_UNVERIFIED_ZERO_TRADE,
};
pub use observation::{
    BarObservation, BarPeriod, BarPeriodUnit, BarPriceBasis, InstrumentEventObservation,
    InstrumentEventType, Observation, ObservationKind, ObservationValue, PriceSemantic,
    QuoteObservation, TradeObservation, VolumeKind,
};
pub use profile::{MarketProfile, TickSizeTier};
pub use provenance::{
    utc_from_text, utc_to_text, DataOriginClass, IntegrityReport, PointInTime, ProvenanceRecord,
    RawArtifact, TimestampSet,
};
pub use quality::{Availability, DataQuality};
pub use quarantine::{QuarantineReason, QuarantineRecord, QuarantineSeverity};
pub use saksi::{
    CandidateLifecycle, CohortSummary, PreSignalSnapshot, SaksiCohort, SaksiOutcome, SaksiReport,
    SaksiTradeResult, SimulationManifest, Tier2Audit, Tier2Breakdown, Tier2PortfolioSnapshot,
    Tier2SkipReason,
};
