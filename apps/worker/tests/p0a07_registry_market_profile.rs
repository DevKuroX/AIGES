//! P0A-07 (A-09): versioned registry and market profile acceptance tests.

use std::path::PathBuf;

use aiges_domain::{
    config_sha256, evaluate_provider_health, load_provider_health_thresholds_from_str,
    load_registry_profile_bundle_from_str, utc_from_text, ContractType, DomainError,
    ListingMarketProfile, LookupPolicy, ProfileLookupError, ProviderHealthMetrics,
    ProviderHealthStatus, ProviderMetricValue, RegistryProfileBundle,
};
use aiges_storage::{
    load_listing_registry_as_of, load_market_profile_as_of, persist_registry_profile_bundle,
    SqliteMarketStore,
};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde_json::Value;
use tempfile::TempDir;

const FX_TOML: &str = include_str!("../../../config/market_profile.exness_fx_v0_1.toml");
const EXNESS_CRYPTO_TOML: &str =
    include_str!("../../../config/market_profile.exness_crypto_v0_1.toml");
const BINANCE_TOML: &str = include_str!("../../../config/market_profile.binance_spot_v0_1.toml");
const HEALTH_TOML: &str = include_str!("../../../config/provider_health.thresholds_v0_1.toml");

/// Small fixture containing only the provider fields used by the new market profiles.
const EXNESS_FIXTURE: &str = r#"{
  "AUDUSD": {"base_currency":"AUD","quote_currency":"USD","category":"Majors","contract_size":"100000","point_digits":5,"volume_min":"0.01","volume_step":"0.01","volume_max":"200"},
  "EURUSD": {"base_currency":"EUR","quote_currency":"USD","category":"Majors","contract_size":"100000","point_digits":5,"volume_min":"0.01","volume_step":"0.01","volume_max":"200"},
  "GBPUSD": {"base_currency":"GBP","quote_currency":"USD","category":"Majors","contract_size":"100000","point_digits":5,"volume_min":"0.01","volume_step":"0.01","volume_max":"200"},
  "NZDUSD": {"base_currency":"NZD","quote_currency":"USD","category":"Majors","contract_size":"100000","point_digits":5,"volume_min":"0.01","volume_step":"0.01","volume_max":"200"},
  "USDCAD": {"base_currency":"USD","quote_currency":"CAD","category":"Majors","contract_size":"100000","point_digits":5,"volume_min":"0.01","volume_step":"0.01","volume_max":"200"},
  "USDCHF": {"base_currency":"USD","quote_currency":"CHF","category":"Majors","contract_size":"100000","point_digits":5,"volume_min":"0.01","volume_step":"0.01","volume_max":"200"},
  "USDJPY": {"base_currency":"USD","quote_currency":"JPY","category":"Majors","contract_size":"100000","point_digits":3,"volume_min":"0.01","volume_step":"0.01","volume_max":"300"},
  "BTCUSD": {"base_currency":"BTC","quote_currency":"USD","category":"Crypto","contract_size":"1","point_digits":2,"volume_min":"0.01","volume_step":"0.01","volume_max":"200"},
  "ETHUSD": {"base_currency":"ETH","quote_currency":"USD","category":"Crypto","contract_size":"1","point_digits":2,"volume_min":"0.1","volume_step":"0.01","volume_max":"2000"}
}"#;

const BINANCE_FIXTURE: &str = r#"{
  "BTCUSDT": {"baseAsset":"BTC","quoteAsset":"USDT","tickSize":"0.01000000","minQty":"0.00001000","maxQty":"9000.00000000","stepSize":"0.00001000","minNotional":"5.00000000"},
  "ETHUSDT": {"baseAsset":"ETH","quoteAsset":"USDT","tickSize":"0.01000000","minQty":"0.00010000","maxQty":"9000.00000000","stepSize":"0.00010000","minNotional":"5.00000000"}
}"#;

fn utc(s: &str) -> DateTime<Utc> {
    utc_from_text(s).unwrap()
}

fn dec(raw: &str) -> Decimal {
    raw.parse().unwrap()
}

fn new_db(name: &str) -> (TempDir, PathBuf, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join(format!("{name}.sqlite"));
    drop(SqliteMarketStore::open(&db).unwrap());
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    (dir, db, conn)
}

fn contract_type_text(ct: &ContractType) -> &'static str {
    match ct {
        ContractType::Spot => "spot",
        ContractType::Cfd => "cfd",
        ContractType::Future => "future",
        ContractType::Other(_) => "other",
    }
}

fn seed_listing(conn: &Connection, p: &ListingMarketProfile) {
    conn.execute(
        "INSERT INTO venues (venue_id) VALUES (?1) ON CONFLICT DO NOTHING",
        params![p.venue_id.as_str()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO providers (provider_id) VALUES (?1) ON CONFLICT DO NOTHING",
        params![p.provider_id.as_str()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO canonical_instruments
         (canonical_instrument_id, market_class, underlying, isin, external_ids_json)
         VALUES (?1, ?2, NULL, NULL, '[]') ON CONFLICT DO NOTHING",
        params![p.canonical_instrument_id.as_str(), p.market_class.as_str()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO listings
         (listing_id, canonical_instrument_id, venue_id, provider_id, symbol, venue_segment,
          price_currency, settlement_currency, contract_type, valid_from, valid_to, name,
          isin, source_product)
         VALUES (?1, ?2, ?3, ?4, ?5, 'SPOT', ?6, ?7, ?8, '2019-01-01', NULL, NULL, NULL, 'test')
         ON CONFLICT(listing_id) DO NOTHING",
        params![
            p.listing_id.as_str(),
            p.canonical_instrument_id.as_str(),
            p.venue_id.as_str(),
            p.provider_id.as_str(),
            p.symbol.as_str(),
            p.price_currency.as_str(),
            p.settlement_currency.as_str(),
            contract_type_text(&p.contract_type),
        ],
    )
    .unwrap();
}

fn seed_bundle(conn: &Connection, bundle: &RegistryProfileBundle) {
    for p in &bundle.profiles {
        seed_listing(conn, p);
    }
}

fn bundle_with(profile: ListingMarketProfile) -> RegistryProfileBundle {
    RegistryProfileBundle {
        version: "registry-profile-v1".to_string(),
        status: "p0a07_registry_market_profile_v1".to_string(),
        source: "test".to_string(),
        sha256: "cd".repeat(32),
        profiles: vec![profile],
    }
}

fn first_fx_profile() -> ListingMarketProfile {
    load_registry_profile_bundle_from_str(FX_TOML)
        .unwrap()
        .profiles
        .into_iter()
        .find(|p| p.symbol.as_str() == "EURUSD")
        .unwrap()
}

#[test]
fn t1_config_numbers_match_provider_fixture_and_hashes_are_config_sha256() {
    let exness_fixture: Value = serde_json::from_str(EXNESS_FIXTURE).unwrap();
    let fx = load_registry_profile_bundle_from_str(FX_TOML).unwrap();
    assert_eq!(fx.sha256, config_sha256(FX_TOML));
    assert_eq!(fx.profiles.len(), 7);
    for profile in &fx.profiles {
        let expected = &exness_fixture[profile.symbol.as_str()];
        assert_eq!(
            profile.base_currency.as_str(),
            expected["base_currency"].as_str().unwrap()
        );
        assert_eq!(
            profile.quote_currency.as_str(),
            expected["quote_currency"].as_str().unwrap()
        );
        assert_eq!(profile.price_currency, profile.quote_currency);
        assert_eq!(profile.settlement_currency, profile.quote_currency);
        assert_eq!(
            profile.contract_size,
            dec(expected["contract_size"].as_str().unwrap())
        );
        assert_eq!(
            profile.lot_min,
            dec(expected["volume_min"].as_str().unwrap())
        );
        assert_eq!(
            profile.lot_step,
            dec(expected["volume_step"].as_str().unwrap())
        );
        assert_eq!(
            profile.lot_max,
            Some(dec(expected["volume_max"].as_str().unwrap()))
        );
        let digits = expected["point_digits"].as_u64().unwrap() as u8;
        assert_eq!(profile.point_digits, Some(digits));
        assert_eq!(
            profile.tick_tiers[0].tick_size,
            Decimal::new(1, u32::from(digits))
        );
        assert_eq!(profile.market_class, aiges_domain::MarketClass::Forex);
        assert_eq!(profile.contract_type, ContractType::Cfd);
        assert_eq!(
            profile.listing_id.as_str(),
            format!("exness:EXNESS_OTC:{}:SPOT", profile.symbol)
        );
        assert_eq!(profile.spec_sha256, config_sha256(FX_TOML));
    }

    let crypto = load_registry_profile_bundle_from_str(EXNESS_CRYPTO_TOML).unwrap();
    assert_eq!(crypto.sha256, config_sha256(EXNESS_CRYPTO_TOML));
    assert_eq!(crypto.profiles.len(), 2);
    for profile in &crypto.profiles {
        let expected = &exness_fixture[profile.symbol.as_str()];
        assert_eq!(
            profile.base_currency.as_str(),
            expected["base_currency"].as_str().unwrap()
        );
        assert_eq!(
            profile.quote_currency.as_str(),
            expected["quote_currency"].as_str().unwrap()
        );
        assert_eq!(
            profile.contract_size,
            dec(expected["contract_size"].as_str().unwrap())
        );
        assert_eq!(
            profile.lot_min,
            dec(expected["volume_min"].as_str().unwrap())
        );
        assert_eq!(
            profile.lot_step,
            dec(expected["volume_step"].as_str().unwrap())
        );
        assert_eq!(
            profile.lot_max,
            Some(dec(expected["volume_max"].as_str().unwrap()))
        );
        let digits = expected["point_digits"].as_u64().unwrap() as u8;
        assert_eq!(profile.point_digits, Some(digits));
        assert_eq!(
            profile.tick_tiers[0].tick_size,
            Decimal::new(1, u32::from(digits))
        );
        assert_eq!(profile.market_class, aiges_domain::MarketClass::Crypto);
    }

    let binance_fixture: Value = serde_json::from_str(BINANCE_FIXTURE).unwrap();
    let binance = load_registry_profile_bundle_from_str(BINANCE_TOML).unwrap();
    assert_eq!(binance.sha256, config_sha256(BINANCE_TOML));
    assert_eq!(binance.profiles.len(), 2);
    for profile in &binance.profiles {
        let expected = &binance_fixture[profile.symbol.as_str()];
        assert_eq!(
            profile.base_currency.as_str(),
            expected["baseAsset"].as_str().unwrap()
        );
        assert_eq!(
            profile.quote_currency.as_str(),
            expected["quoteAsset"].as_str().unwrap()
        );
        assert_eq!(
            profile.tick_tiers[0].tick_size,
            dec(expected["tickSize"].as_str().unwrap())
        );
        assert_eq!(profile.lot_min, dec(expected["minQty"].as_str().unwrap()));
        assert_eq!(
            profile.lot_max,
            Some(dec(expected["maxQty"].as_str().unwrap()))
        );
        assert_eq!(
            profile.lot_step,
            dec(expected["stepSize"].as_str().unwrap())
        );
        assert_eq!(
            profile.min_notional,
            Some(dec(expected["minNotional"].as_str().unwrap()))
        );
        assert_eq!(profile.point_digits, None);
        assert_eq!(profile.contract_size, dec!(1));
        assert_eq!(profile.contract_type, ContractType::Spot);
        assert_eq!(profile.market_class, aiges_domain::MarketClass::Crypto);
        assert_eq!(profile.spec_sha256, config_sha256(BINANCE_TOML));
    }
}

#[test]
fn t1_equity_registry_bundle_fixture_is_accepted_without_claiming_a08() {
    // Synthetic Equity fixture converted from config/market_profile.idx_equity_v0_1.toml
    // values to the registry contract. This proves the domain/loader accepts the third
    // class; global equities remain out of scope until A-08 (K-16).
    const EQUITY_FIXTURE: &str = r#"
version = "registry-profile-v1"
status = "p0a07_registry_market_profile_v1"
source = "test:equity-fixture"

[[profiles]]
listing_id = "idx:IDX:BBCA:SPOT"
canonical_instrument_id = "BBCA"
market_class = "equity"
venue_id = "IDX"
provider_id = "idx"
symbol = "BBCA"
contract_type = "spot"
base_currency = "IDR"
quote_currency = "IDR"
price_currency = "IDR"
settlement_currency = "IDR"
contract_size = "1"
lot_min = "100"
lot_step = "100"
tick_tiers = [
  { min_price_inclusive = "0", max_price_exclusive = "200", tick_size = "1" },
  { min_price_inclusive = "200", max_price_exclusive = "500", tick_size = "2" },
  { min_price_inclusive = "500", max_price_exclusive = "2000", tick_size = "5" },
  { min_price_inclusive = "2000", max_price_exclusive = "5000", tick_size = "10" },
  { min_price_inclusive = "5000", tick_size = "25" },
]
session_timezone = "Asia/Jakarta"
calendar_venue_id = "IDX"
profile_version = "market-profile-idx-equity-fixture-v0.1"
origin_mode = "retrospective_static_assumption"
observed_at = "2026-12-30T00:00:00Z"
recorded_at = "2026-12-30T00:00:00Z"
valid_from = "2019-01-01T00:00:00Z"
"#;
    let bundle = load_registry_profile_bundle_from_str(EQUITY_FIXTURE).unwrap();
    assert_eq!(bundle.profiles.len(), 1);
    let profile = &bundle.profiles[0];
    assert_eq!(profile.market_class, aiges_domain::MarketClass::Equity);
    assert_eq!(profile.contract_type, ContractType::Spot);
    assert_eq!(profile.tick_tiers.len(), 5);
    assert_eq!(profile.lot_min, dec!(100));
    assert_eq!(profile.session_timezone, "Asia/Jakarta");
    assert_eq!(profile.spec_sha256, config_sha256(EQUITY_FIXTURE));
}

#[test]
fn t2_validity_and_recorded_boundaries_exact_second_and_both_sides() {
    let (_dir, _db, mut conn) = new_db("t2");
    let mut p = first_fx_profile();
    p.profile_version = "market-profile-exness-fx-boundary".to_string();
    p.origin_mode = aiges_domain::ProfileOriginMode::ObservedPointInTime;
    p.observed_at = utc("2025-12-01T00:00:00Z");
    p.recorded_at = utc("2025-12-31T00:00:00Z");
    p.valid_from = utc("2026-01-01T00:00:00Z");
    p.valid_to = Some(utc("2026-02-01T00:00:00Z"));
    seed_listing(&conn, &p);
    let id = p.listing_id.clone();
    persist_registry_profile_bundle(&mut conn, &bundle_with(p)).unwrap();
    let query =
        |s: &str| load_market_profile_as_of(&conn, &id, utc(s), LookupPolicy::StrictPointInTime);
    assert!(matches!(
        query("2025-12-31T23:59:59Z").unwrap_err(),
        ProfileLookupError::NoProfileForTimestamp { .. }
    ));
    assert!(query("2026-01-01T00:00:00Z").is_ok());
    assert!(query("2026-01-31T23:59:59Z").is_ok());
    assert!(matches!(
        query("2026-02-01T00:00:00Z").unwrap_err(),
        ProfileLookupError::NoProfileForTimestamp { .. }
    ));

    // recorded_at boundary: exact recorded_at is point-in-time; one second before is retrospective.
    let mut q = first_fx_profile();
    q.profile_version = "market-profile-exness-fx-recorded".to_string();
    q.origin_mode = aiges_domain::ProfileOriginMode::ObservedPointInTime;
    q.observed_at = utc("2025-01-01T00:00:00Z");
    q.recorded_at = utc("2025-12-31T00:00:00Z");
    q.valid_from = utc("2025-01-01T00:00:00Z");
    q.valid_to = None;
    let (_dir2, _db2, mut conn2) = new_db("t2-recorded");
    let qid = q.listing_id.clone();
    seed_listing(&conn2, &q);
    persist_registry_profile_bundle(&mut conn2, &bundle_with(q)).unwrap();
    let at_recorded = load_market_profile_as_of(
        &conn2,
        &qid,
        utc("2025-12-31T00:00:00Z"),
        LookupPolicy::StrictPointInTime,
    )
    .unwrap();
    assert!(!at_recorded.is_retrospective);
    assert!(at_recorded.disclosure.is_none());
    let before = utc("2025-12-30T23:59:59Z");
    assert!(matches!(
        load_market_profile_as_of(&conn2, &qid, before, LookupPolicy::StrictPointInTime)
            .unwrap_err(),
        ProfileLookupError::OnlyRetrospectiveProfileAvailable { .. }
    ));
    let retrospective =
        load_market_profile_as_of(&conn2, &qid, before, LookupPolicy::AllowRetrospective).unwrap();
    assert!(retrospective.is_retrospective);
    assert!(retrospective.disclosure.is_some());
}

#[test]
fn poc_strict_rejects_retrospective_profile_for_2026_07_01_and_allow_labels_it() {
    let (_dir, _db, mut conn) = new_db("poc-retrospective");
    let fx = load_registry_profile_bundle_from_str(FX_TOML).unwrap();
    seed_bundle(&conn, &fx);
    let eur = fx
        .profiles
        .iter()
        .find(|p| p.symbol.as_str() == "EURUSD")
        .unwrap()
        .clone();
    persist_registry_profile_bundle(&mut conn, &fx).unwrap();
    let decision = utc("2026-07-01T00:00:00Z");
    let err = load_market_profile_as_of(
        &conn,
        &eur.listing_id,
        decision,
        LookupPolicy::StrictPointInTime,
    )
    .unwrap_err();
    assert!(matches!(
        err,
        ProfileLookupError::OnlyRetrospectiveProfileAvailable { .. }
    ));
    let resolved = load_market_profile_as_of(
        &conn,
        &eur.listing_id,
        decision,
        LookupPolicy::AllowRetrospective,
    )
    .unwrap();
    assert!(resolved.is_retrospective);
    assert_eq!(
        resolved.disclosure.as_deref(),
        Some(aiges_domain::RETROSPECTIVE_PROFILE_DISCLOSURE)
    );
    assert_eq!(
        resolved.profile.profile_version,
        "market-profile-exness-fx-v0.1"
    );
}

#[test]
fn t3_two_versions_same_listing_old_decision_keeps_old_version() {
    let (_dir, _db, mut conn) = new_db("t3");
    let base = first_fx_profile();
    let mut v1 = base.clone();
    v1.profile_version = "market-profile-exness-fx-v1".to_string();
    v1.origin_mode = aiges_domain::ProfileOriginMode::ObservedPointInTime;
    v1.observed_at = utc("2024-12-01T00:00:00Z");
    v1.recorded_at = utc("2025-01-01T00:00:00Z");
    v1.valid_from = utc("2025-01-01T00:00:00Z");
    v1.valid_to = Some(utc("2026-02-01T00:00:00Z"));
    let mut v2 = base;
    v2.profile_version = "market-profile-exness-fx-v2".to_string();
    v2.origin_mode = aiges_domain::ProfileOriginMode::ObservedPointInTime;
    v2.observed_at = utc("2026-01-01T00:00:00Z");
    v2.recorded_at = utc("2026-01-01T00:00:00Z");
    v2.valid_from = utc("2026-02-01T00:00:00Z");
    v2.valid_to = None;
    v2.lot_max = Some(dec!(300));
    let id = v1.listing_id.clone();
    seed_listing(&conn, &v1);
    persist_registry_profile_bundle(&mut conn, &bundle_with(v1)).unwrap();
    persist_registry_profile_bundle(&mut conn, &bundle_with(v2)).unwrap();
    let old = load_market_profile_as_of(
        &conn,
        &id,
        utc("2025-06-01T00:00:00Z"),
        LookupPolicy::StrictPointInTime,
    )
    .unwrap();
    assert_eq!(old.profile.profile_version, "market-profile-exness-fx-v1");
    let boundary_old = load_market_profile_as_of(
        &conn,
        &id,
        utc("2026-01-31T23:59:59Z"),
        LookupPolicy::StrictPointInTime,
    )
    .unwrap();
    assert_eq!(
        boundary_old.profile.profile_version,
        "market-profile-exness-fx-v1"
    );
    let new = load_market_profile_as_of(
        &conn,
        &id,
        utc("2026-02-01T00:00:00Z"),
        LookupPolicy::StrictPointInTime,
    )
    .unwrap();
    assert_eq!(new.profile.profile_version, "market-profile-exness-fx-v2");
    assert_eq!(new.profile.lot_max, Some(dec!(300)));
}

#[test]
fn t4_distinct_listings_never_swap_or_merge() {
    let (_dir, _db, mut conn) = new_db("t4");
    let exness = load_registry_profile_bundle_from_str(EXNESS_CRYPTO_TOML).unwrap();
    let binance = load_registry_profile_bundle_from_str(BINANCE_TOML).unwrap();
    seed_bundle(&conn, &exness);
    seed_bundle(&conn, &binance);
    persist_registry_profile_bundle(&mut conn, &exness).unwrap();
    persist_registry_profile_bundle(&mut conn, &binance).unwrap();
    let decision = utc("2026-07-01T00:00:00Z");
    let btc_cfd = exness
        .profiles
        .iter()
        .find(|p| p.symbol.as_str() == "BTCUSD")
        .unwrap();
    let btc_spot = binance
        .profiles
        .iter()
        .find(|p| p.symbol.as_str() == "BTCUSDT")
        .unwrap();
    let cfd = load_market_profile_as_of(
        &conn,
        &btc_cfd.listing_id,
        decision,
        LookupPolicy::AllowRetrospective,
    )
    .unwrap()
    .profile;
    let spot = load_market_profile_as_of(
        &conn,
        &btc_spot.listing_id,
        decision,
        LookupPolicy::AllowRetrospective,
    )
    .unwrap()
    .profile;
    assert_eq!(cfd.listing_id.as_str(), "exness:EXNESS_OTC:BTCUSD:SPOT");
    assert_eq!(cfd.venue_id.as_str(), "EXNESS_OTC");
    assert_eq!(cfd.profile_version, "market-profile-exness-crypto-v0.1");
    assert_eq!(spot.listing_id.as_str(), "binance:BINANCE:BTCUSDT:SPOT");
    assert_eq!(spot.venue_id.as_str(), "BINANCE");
    assert_eq!(spot.profile_version, "market-profile-binance-spot-v0.1");
    assert_eq!(spot.min_notional, Some(dec!(5)));
    assert_ne!(cfd.listing_id, spot.listing_id);

    // Two listings that share the same symbol and canonical id must still stay isolated.
    let (_dir2, _db2, mut conn2) = new_db("t4-same-symbol");
    let mut a = first_fx_profile();
    a.profile_version = "market-profile-exness-fx-v0.1".to_string();
    let mut b = a.clone();
    b.listing_id = aiges_domain::ListingId::new("exness:EXNESS_ALT:EURUSD:SPOT").unwrap();
    b.venue_id = aiges_domain::VenueId::new("EXNESS_ALT").unwrap();
    b.contract_size = dec!(200000);
    b.profile_version = "market-profile-exness-fx-alt-v0.1".to_string();
    seed_listing(&conn2, &a);
    seed_listing(&conn2, &b);
    persist_registry_profile_bundle(&mut conn2, &bundle_with(a.clone())).unwrap();
    persist_registry_profile_bundle(&mut conn2, &bundle_with(b.clone())).unwrap();
    let ra = load_market_profile_as_of(
        &conn2,
        &a.listing_id,
        decision,
        LookupPolicy::AllowRetrospective,
    )
    .unwrap()
    .profile;
    let rb = load_market_profile_as_of(
        &conn2,
        &b.listing_id,
        decision,
        LookupPolicy::AllowRetrospective,
    )
    .unwrap()
    .profile;
    assert_eq!(ra.listing_id, a.listing_id);
    assert_eq!(ra.contract_size, dec!(100000));
    assert_eq!(rb.listing_id, b.listing_id);
    assert_eq!(rb.contract_size, dec!(200000));
}

#[test]
fn bitemporal_c1_new_version_after_original_import_is_selected_by_valid_from() {
    let (_dir, _db, mut conn) = new_db("bitemporal-c1");
    let fx = load_registry_profile_bundle_from_str(FX_TOML).unwrap();
    seed_bundle(&conn, &fx);
    persist_registry_profile_bundle(&mut conn, &fx).unwrap();
    let old = first_fx_profile();
    let id = old.listing_id.clone();

    let mut new_version = old.clone();
    new_version.profile_version = "market-profile-exness-fx-v0.2".to_string();
    new_version.observed_at = utc("2027-02-19T00:00:00Z");
    new_version.recorded_at = utc("2027-02-20T00:00:00Z");
    new_version.valid_from = utc("2027-03-01T00:00:00Z");
    new_version.valid_to = None;
    new_version.lot_max = Some(dec!(250));
    persist_registry_profile_bundle(&mut conn, &bundle_with(new_version)).unwrap();

    let before_switch = load_market_profile_as_of(
        &conn,
        &id,
        utc("2027-02-28T23:59:59Z"),
        LookupPolicy::StrictPointInTime,
    )
    .unwrap();
    assert_eq!(
        before_switch.profile.profile_version,
        "market-profile-exness-fx-v0.1"
    );
    assert_eq!(before_switch.profile.lot_max, Some(dec!(200)));
    let at_switch = load_market_profile_as_of(
        &conn,
        &id,
        utc("2027-03-01T00:00:00Z"),
        LookupPolicy::StrictPointInTime,
    )
    .unwrap();
    assert_eq!(
        at_switch.profile.profile_version,
        "market-profile-exness-fx-v0.2"
    );
    assert_eq!(at_switch.profile.lot_max, Some(dec!(250)));
    let counts: (i64, i64) = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM listing_registry_versions WHERE listing_id = ?1),
                    (SELECT COUNT(*) FROM market_profile_versions WHERE listing_id = ?1)",
            params![id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(counts, (2, 2));
}

#[test]
fn bitemporal_c2_correction_keeps_february_and_never_beats_newer_valid_from_in_june() {
    let (_dir, _db, mut conn) = new_db("bitemporal-c2");
    let fx = load_registry_profile_bundle_from_str(FX_TOML).unwrap();
    seed_bundle(&conn, &fx);
    persist_registry_profile_bundle(&mut conn, &fx).unwrap();
    let old = first_fx_profile();
    let id = old.listing_id.clone();

    let mut new_version = old.clone();
    new_version.profile_version = "market-profile-exness-fx-v0.2".to_string();
    new_version.observed_at = utc("2027-02-19T00:00:00Z");
    new_version.recorded_at = utc("2027-02-20T00:00:00Z");
    new_version.valid_from = utc("2027-03-01T00:00:00Z");
    new_version.valid_to = None;
    new_version.lot_max = Some(dec!(250));
    persist_registry_profile_bundle(&mut conn, &bundle_with(new_version)).unwrap();

    let mut correction = old.clone();
    correction.profile_version = "market-profile-exness-fx-correction-v0.2".to_string();
    correction.observed_at = utc("2027-05-01T00:00:00Z");
    correction.recorded_at = utc("2027-05-15T00:00:00Z");
    correction.valid_from = utc("2019-01-01T00:00:00Z");
    correction.valid_to = None;
    correction.lot_max = Some(dec!(900));
    persist_registry_profile_bundle(&mut conn, &bundle_with(correction)).unwrap();

    for policy in [
        LookupPolicy::StrictPointInTime,
        LookupPolicy::AllowRetrospective,
    ] {
        let feb =
            load_market_profile_as_of(&conn, &id, utc("2027-02-28T12:00:00Z"), policy).unwrap();
        assert_eq!(
            feb.profile.profile_version, "market-profile-exness-fx-v0.1",
            "May correction must not change the February decision ({policy:?})"
        );
        let june =
            load_market_profile_as_of(&conn, &id, utc("2027-06-15T12:00:00Z"), policy).unwrap();
        assert_eq!(
            june.profile.profile_version, "market-profile-exness-fx-v0.2",
            "May correction must not beat the newer valid_from in June ({policy:?})"
        );
        assert_eq!(june.profile.lot_max, Some(dec!(250)));
    }
}

#[test]
fn bitemporal_rejects_same_recorded_at_overlap_backdated_and_in_file_overlap() {
    let (_dir, _db, mut conn) = new_db("bitemporal-reject");
    let mut base = first_fx_profile();
    base.profile_version = "market-profile-exness-fx-v1".to_string();
    base.valid_from = utc("2026-01-01T00:00:00Z");
    base.valid_to = Some(utc("2026-02-01T00:00:00Z"));
    base.recorded_at = utc("2026-12-30T02:06:00Z");
    base.observed_at = utc("2026-12-30T02:05:00Z");
    seed_listing(&conn, &base);
    persist_registry_profile_bundle(&mut conn, &bundle_with(base.clone())).unwrap();

    let mut same_recorded_overlap = base.clone();
    same_recorded_overlap.profile_version = "market-profile-exness-fx-v2".to_string();
    same_recorded_overlap.valid_from = utc("2026-01-15T00:00:00Z");
    same_recorded_overlap.valid_to = Some(utc("2026-03-01T00:00:00Z"));
    let err = persist_registry_profile_bundle(&mut conn, &bundle_with(same_recorded_overlap))
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("same recorded_at must not overlap"),
        "{err}"
    );

    let mut same_recorded_adjacent = base.clone();
    same_recorded_adjacent.profile_version = "market-profile-exness-fx-v3".to_string();
    same_recorded_adjacent.valid_from = utc("2026-02-01T00:00:00Z");
    same_recorded_adjacent.valid_to = Some(utc("2026-03-01T00:00:00Z"));
    persist_registry_profile_bundle(&mut conn, &bundle_with(same_recorded_adjacent)).unwrap();

    let mut backdated = base.clone();
    backdated.profile_version = "market-profile-exness-fx-v4".to_string();
    backdated.valid_from = utc("2026-03-01T00:00:00Z");
    backdated.valid_to = Some(utc("2026-04-01T00:00:00Z"));
    backdated.observed_at = utc("2026-11-01T00:00:00Z");
    backdated.recorded_at = utc("2026-12-01T00:00:00Z");
    let err = persist_registry_profile_bundle(&mut conn, &bundle_with(backdated)).unwrap_err();
    assert!(
        err.to_string().contains("recorded_at must not precede"),
        "{err}"
    );

    let first_start = FX_TOML.find("[[profiles]]").unwrap();
    let second_start = FX_TOML[first_start + 1..].find("[[profiles]]").unwrap() + first_start + 1;
    let block = &FX_TOML[first_start..second_start];
    let dup = block
        .replace(
            "profile_version = \"market-profile-exness-fx-v0.1\"",
            "profile_version = \"market-profile-exness-fx-dup-v0.1\"",
        )
        .replace(
            "recorded_at = \"2026-12-30T02:06:00Z\"",
            "recorded_at = \"2027-01-01T00:00:00Z\"",
        );
    let overlap = format!(
        "{}{}{}",
        &FX_TOML[..second_start],
        dup,
        &FX_TOML[second_start..]
    );
    assert!(
        load_registry_profile_bundle_from_str(&overlap).is_err(),
        "overlap inside one TOML bundle must stay rejected even with different recorded_at"
    );
}

#[test]
fn t5_persist_is_idempotent_and_rejects_conflicting_same_key() {
    let (_dir, _db, mut conn) = new_db("t5-idempotent");
    let fx = load_registry_profile_bundle_from_str(FX_TOML).unwrap();
    seed_bundle(&conn, &fx);
    let first = persist_registry_profile_bundle(&mut conn, &fx).unwrap();
    assert_eq!(first.listing_rows_inserted, 7);
    assert_eq!(first.profile_rows_inserted, 7);
    let second = persist_registry_profile_bundle(&mut conn, &fx).unwrap();
    assert_eq!(second.listing_rows_inserted, 0);
    assert_eq!(second.profile_rows_inserted, 0);
    assert_eq!(second.listing_rows_unchanged, 7);
    assert_eq!(second.profile_rows_unchanged, 7);
    let counts: (i64, i64) = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM listing_registry_versions),
                    (SELECT COUNT(*) FROM market_profile_versions)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(counts, (7, 7));

    let mut conflict = fx.clone();
    conflict.profiles[0].contract_size = dec!(200000);
    let err = persist_registry_profile_bundle(&mut conn, &conflict).unwrap_err();
    assert!(
        err.to_string()
            .contains("already exists with different content"),
        "{err}"
    );
}

#[test]
fn loader_rejects_false_pit_claim_overlap_lot_tick_and_unknown_fields() {
    let observed_claim = FX_TOML.replace(
        "origin_mode = \"retrospective_static_assumption\"",
        "origin_mode = \"observed_point_in_time\"",
    );
    assert!(load_registry_profile_bundle_from_str(&observed_claim).is_err());

    let first_start = FX_TOML.find("[[profiles]]").unwrap();
    let second_start = FX_TOML[first_start + 1..].find("[[profiles]]").unwrap() + first_start + 1;
    let block = &FX_TOML[first_start..second_start];
    let dup = block.replace(
        "profile_version = \"market-profile-exness-fx-v0.1\"",
        "profile_version = \"market-profile-exness-fx-dup-v0.1\"",
    );
    let overlap = format!(
        "{}{}{}",
        &FX_TOML[..second_start],
        dup,
        &FX_TOML[second_start..]
    );
    assert!(load_registry_profile_bundle_from_str(&overlap).is_err());

    let bad_lot = FX_TOML.replacen("lot_min = \"0.01\"", "lot_min = \"0.015\"", 1);
    assert!(load_registry_profile_bundle_from_str(&bad_lot).is_err());

    let bad_tick = FX_TOML.replacen("point_digits = 5", "point_digits = 4", 1);
    assert!(load_registry_profile_bundle_from_str(&bad_tick).is_err());

    let unknown_field = FX_TOML.replacen(
        "valid_from = \"2019-01-01T00:00:00Z\"",
        "valid_from = \"2019-01-01T00:00:00Z\"\nunknown_field = \"x\"",
        1,
    );
    assert!(load_registry_profile_bundle_from_str(&unknown_field).is_err());
}

#[test]
fn provider_health_config_loads_and_rejects_inverted_thresholds() {
    let thresholds = load_provider_health_thresholds_from_str(HEALTH_TOML).unwrap();
    assert_eq!(thresholds.sha256, config_sha256(HEALTH_TOML));
    let metrics = ProviderHealthMetrics {
        gap_rate_1h: dec!(0.01),
        gap_rate_6h: dec!(0.01),
        gap_rate_24h: dec!(0.01),
        staleness_rate: dec!(0.01),
        drift_mean_ms: ProviderMetricValue::NotApplicable,
        drift_p95_ms: ProviderMetricValue::NotApplicable,
    };
    assert_eq!(
        evaluate_provider_health(&metrics, &thresholds).unwrap(),
        ProviderHealthStatus::Healthy
    );
    let mut critical = metrics;
    critical.gap_rate_1h = dec!(0.05);
    assert_eq!(
        evaluate_provider_health(&critical, &thresholds).unwrap(),
        ProviderHealthStatus::Critical
    );
    let inverted = HEALTH_TOML.replacen("degraded = \"0.02\"", "degraded = \"0.9\"", 1);
    assert!(load_provider_health_thresholds_from_str(&inverted).is_err());
    let unknown = format!("{HEALTH_TOML}\nunknown = \"x\"\n");
    assert!(load_provider_health_thresholds_from_str(&unknown).is_err());
    let out_of_range = HEALTH_TOML.replacen("critical = \"0.05\"", "critical = \"1.5\"", 1);
    assert!(load_provider_health_thresholds_from_str(&out_of_range).is_err());
}

#[test]
fn listing_registry_lookup_is_strict_and_fail_closed() {
    let (_dir, _db, mut conn) = new_db("listing-registry");
    let p = first_fx_profile();
    seed_listing(&conn, &p);
    persist_registry_profile_bundle(&mut conn, &bundle_with(p.clone())).unwrap();
    let id = p.listing_id.clone();
    let at_recorded = load_listing_registry_as_of(&conn, &id, utc("2026-12-30T02:06:00Z")).unwrap();
    assert!(!at_recorded.is_retrospective);
    assert_eq!(at_recorded.profile.listing_id, id);
    let err = load_listing_registry_as_of(&conn, &id, utc("2026-07-01T00:00:00Z")).unwrap_err();
    assert!(matches!(
        err,
        ProfileLookupError::OnlyRetrospectiveProfileAvailable { .. }
    ));
    let missing = aiges_domain::ListingId::new("exness:EXNESS_OTC:GBPUSD:SPOT").unwrap();
    assert!(matches!(
        load_listing_registry_as_of(&conn, &missing, utc("2026-12-30T02:06:00Z")).unwrap_err(),
        ProfileLookupError::ListingNotRegistered { .. }
    ));
    let _: Result<(), DomainError> = Ok(());
}
