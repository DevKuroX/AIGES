//! Append-only versioned registry and market profile storage (P0A-07, A-09).
//!
//! Tables `listing_registry_versions` and `market_profile_versions` are written once and
//! never updated or deleted. Resolution is fail-closed: `load_market_profile_as_of` and
//! `load_listing_registry_as_of` return typed [`ProfileLookupError`] errors instead of
//! falling back to defaults or another date.

use aiges_domain::{
    decimal_to_canonical_text, CanonicalInstrumentId, ContractType, CurrencyCode, DomainError,
    DomainResult, Listing, ListingId, ListingMarketProfile, LookupPolicy, ProfileLookupError,
    ProviderId, RegistryProfileBundle, ResolvedMarketProfile, Symbol, VenueId, VenueSegment,
};
use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

/// Canonical fixed-width UTC text for lexicographic interval comparisons in SQLite.
fn registry_ts_text(value: &DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Nanos, true)
}

fn storage_err(err: rusqlite::Error) -> DomainError {
    DomainError::StorageError(err.to_string())
}

/// Result counts of an idempotent bundle persistence call.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PersistRegistryOutcome {
    pub listing_rows_inserted: usize,
    pub listing_rows_unchanged: usize,
    pub profile_rows_inserted: usize,
    pub profile_rows_unchanged: usize,
}

fn parse_listing_date(value: Option<String>) -> Result<Option<NaiveDate>, ProfileLookupError> {
    value
        .map(|raw| {
            NaiveDate::parse_from_str(&raw, "%Y-%m-%d").map_err(|e| {
                ProfileLookupError::Storage(format!("invalid listing date '{raw}': {e}"))
            })
        })
        .transpose()
}

fn parse_contract_type(raw: &str) -> ContractType {
    match raw {
        "spot" => ContractType::Spot,
        "cfd" => ContractType::Cfd,
        "future" => ContractType::Future,
        other => ContractType::Other(other.to_string()),
    }
}

fn load_listing_row(
    conn: &Connection,
    listing_id: &ListingId,
) -> Result<Option<Listing>, ProfileLookupError> {
    let row = conn
        .query_row(
            "SELECT listing_id, canonical_instrument_id, venue_id, provider_id, symbol,
                    venue_segment, price_currency, settlement_currency, contract_type,
                    valid_from, valid_to
             FROM listings WHERE listing_id = ?1",
            params![listing_id.as_str()],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, Option<String>>(9)?,
                    r.get::<_, Option<String>>(10)?,
                ))
            },
        )
        .optional()
        .map_err(|e| ProfileLookupError::Storage(e.to_string()))?;
    let Some((
        listing_raw,
        canonical_raw,
        venue_raw,
        provider_raw,
        symbol_raw,
        segment_raw,
        price_raw,
        settlement_raw,
        contract_raw,
        valid_from_raw,
        valid_to_raw,
    )) = row
    else {
        return Ok(None);
    };
    let map_err =
        |field: &str, err: DomainError| ProfileLookupError::Storage(format!("{field}: {err}"));
    let listing = Listing {
        listing_id: ListingId::new(&listing_raw).map_err(|e| map_err("listing_id", e))?,
        canonical_instrument_id: CanonicalInstrumentId::new(&canonical_raw)
            .map_err(|e| map_err("canonical_instrument_id", e))?,
        venue_id: VenueId::new(&venue_raw).map_err(|e| map_err("venue_id", e))?,
        provider_id: ProviderId::new(&provider_raw).map_err(|e| map_err("provider_id", e))?,
        symbol: Symbol::new(&symbol_raw).map_err(|e| map_err("symbol", e))?,
        segment: Some(VenueSegment::new(&segment_raw).map_err(|e| map_err("venue_segment", e))?),
        price_currency: CurrencyCode::new(&price_raw).map_err(|e| map_err("price_currency", e))?,
        settlement_currency: CurrencyCode::new(&settlement_raw)
            .map_err(|e| map_err("settlement_currency", e))?,
        contract_type: parse_contract_type(&contract_raw),
        valid_from: parse_listing_date(valid_from_raw)?,
        valid_to: parse_listing_date(valid_to_raw)?,
    };
    Ok(Some(listing))
}

fn load_payloads(
    conn: &Connection,
    sql: &str,
    listing_id: &ListingId,
) -> Result<Vec<ListingMarketProfile>, ProfileLookupError> {
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| ProfileLookupError::Storage(e.to_string()))?;
    let rows = stmt
        .query_map(params![listing_id.as_str()], |r| r.get::<_, String>(0))
        .map_err(|e| ProfileLookupError::Storage(e.to_string()))?;
    let mut profiles = Vec::new();
    for row in rows {
        let payload = row.map_err(|e| ProfileLookupError::Storage(e.to_string()))?;
        let profile: ListingMarketProfile = serde_json::from_str(&payload).map_err(|e| {
            ProfileLookupError::Storage(format!(
                "corrupt market profile payload for listing '{listing_id}': {e}"
            ))
        })?;
        profiles.push(profile);
    }
    Ok(profiles)
}

/// Loads the market profile covering `decision_time` for `listing_id` under `policy`.
/// Fails closed with typed errors; never falls back to defaults or another date.
pub fn load_market_profile_as_of(
    conn: &Connection,
    listing_id: &ListingId,
    decision_time: DateTime<Utc>,
    policy: LookupPolicy,
) -> Result<ResolvedMarketProfile, ProfileLookupError> {
    let Some(listing) = load_listing_row(conn, listing_id)? else {
        return Err(ProfileLookupError::ListingNotRegistered {
            listing_id: listing_id.to_string(),
        });
    };
    let profiles = load_payloads(
        conn,
        "SELECT payload_json FROM market_profile_versions
         WHERE listing_id = ?1 ORDER BY valid_from ASC, profile_version ASC",
        listing_id,
    )?;
    aiges_domain::resolve_profile_at(&profiles, &[listing], listing_id, decision_time, policy)
}

/// Loads the listing identity snapshot covering `decision_time` for `listing_id`.
/// Identity snapshots are point-in-time only (`StrictPointInTime`).
pub fn load_listing_registry_as_of(
    conn: &Connection,
    listing_id: &ListingId,
    decision_time: DateTime<Utc>,
) -> Result<ResolvedMarketProfile, ProfileLookupError> {
    let Some(listing) = load_listing_row(conn, listing_id)? else {
        return Err(ProfileLookupError::ListingNotRegistered {
            listing_id: listing_id.to_string(),
        });
    };
    let profiles = load_payloads(
        conn,
        "SELECT payload_json FROM listing_registry_versions
         WHERE listing_id = ?1 ORDER BY valid_from ASC, profile_version ASC",
        listing_id,
    )?;
    aiges_domain::resolve_profile_at(
        &profiles,
        &[listing],
        listing_id,
        decision_time,
        LookupPolicy::StrictPointInTime,
    )
}

/// Persists a validated bundle idempotently in one transaction.
///
/// Re-importing the identical bundle inserts 0 rows; reusing a version key with different
/// content is rejected explicitly. Overlapping intervals for one listing are rejected by
/// the database trigger.
pub fn persist_registry_profile_bundle(
    conn: &mut Connection,
    bundle: &RegistryProfileBundle,
) -> DomainResult<PersistRegistryOutcome> {
    bundle.validate()?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage_err)?;
    let mut outcome = PersistRegistryOutcome::default();
    for profile in &bundle.profiles {
        let listing_exists: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM listings WHERE listing_id = ?1",
                params![profile.listing_id.as_str()],
                |r| r.get(0),
            )
            .map_err(storage_err)?;
        if listing_exists == 0 {
            return Err(DomainError::ValidationError(format!(
                "listing '{}' is not registered in listings; register identity before persisting a market profile",
                profile.listing_id
            )));
        }
        let payload = serde_json::to_string(profile).map_err(|e| {
            DomainError::ValidationError(format!(
                "cannot serialize market profile '{}': {e}",
                profile.listing_id
            ))
        })?;
        let observed_at = registry_ts_text(&profile.observed_at);
        let recorded_at = registry_ts_text(&profile.recorded_at);
        let valid_from = registry_ts_text(&profile.valid_from);
        let valid_to = profile.valid_to.as_ref().map(registry_ts_text);

        let existing_listing: Option<String> = tx
            .query_row(
                "SELECT payload_json FROM listing_registry_versions
                 WHERE listing_id = ?1 AND profile_version = ?2 AND valid_from = ?3",
                params![
                    profile.listing_id.as_str(),
                    profile.profile_version.as_str(),
                    valid_from.as_str()
                ],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage_err)?;
        if let Some(existing) = &existing_listing {
            if existing != &payload {
                return Err(DomainError::ValidationError(format!(
                    "listing_registry_versions key ({}, {}, {}) already exists with different content",
                    profile.listing_id, profile.profile_version, valid_from
                )));
            }
        }
        let listing_inserted = tx
            .execute(
                "INSERT INTO listing_registry_versions
                 (listing_id, canonical_instrument_id, market_class, venue_id, provider_id,
                  symbol, contract_type, base_currency, quote_currency, price_currency,
                  settlement_currency, profile_version, spec_sha256, source, origin_mode,
                  observed_at, recorded_at, valid_from, valid_to, payload_json)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                        ?16, ?17, ?18, ?19, ?20
                 WHERE NOT EXISTS (
                     SELECT 1 FROM listing_registry_versions
                     WHERE listing_id = ?1 AND profile_version = ?12 AND valid_from = ?18
                 )",
                params![
                    profile.listing_id.as_str(),
                    profile.canonical_instrument_id.as_str(),
                    profile.market_class.as_str(),
                    profile.venue_id.as_str(),
                    profile.provider_id.as_str(),
                    profile.symbol.as_str(),
                    contract_type_text(&profile.contract_type),
                    profile.base_currency.as_str(),
                    profile.quote_currency.as_str(),
                    profile.price_currency.as_str(),
                    profile.settlement_currency.as_str(),
                    profile.profile_version.as_str(),
                    profile.spec_sha256.as_str(),
                    profile.source.as_str(),
                    profile.origin_mode.as_str(),
                    observed_at.as_str(),
                    recorded_at.as_str(),
                    valid_from.as_str(),
                    valid_to.as_deref(),
                    payload.as_str(),
                ],
            )
            .map_err(storage_err)?;
        if listing_inserted == 1 {
            outcome.listing_rows_inserted += 1;
        } else {
            outcome.listing_rows_unchanged += 1;
        }

        let existing_profile: Option<String> = tx
            .query_row(
                "SELECT payload_json FROM market_profile_versions
                 WHERE listing_id = ?1 AND profile_version = ?2 AND valid_from = ?3",
                params![
                    profile.listing_id.as_str(),
                    profile.profile_version.as_str(),
                    valid_from.as_str()
                ],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage_err)?;
        if let Some(existing) = &existing_profile {
            if existing != &payload {
                return Err(DomainError::ValidationError(format!(
                    "market_profile_versions key ({}, {}, {}) already exists with different content",
                    profile.listing_id, profile.profile_version, valid_from
                )));
            }
        }
        let tick_tiers_json = serde_json::to_string(&profile.tick_tiers).map_err(|e| {
            DomainError::ValidationError(format!("cannot serialize tick_tiers: {e}"))
        })?;
        let profile_inserted = tx
            .execute(
                "INSERT INTO market_profile_versions
                 (listing_id, profile_version, contract_size, lot_min, lot_step, lot_max,
                  min_notional, point_digits, tick_tiers_json, session_timezone,
                  calendar_venue_id, daily_price_limit_pct, origin_mode, observed_at,
                  recorded_at, valid_from, valid_to, spec_sha256, payload_json)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                        ?16, ?17, ?18, ?19
                 WHERE NOT EXISTS (
                     SELECT 1 FROM market_profile_versions
                     WHERE listing_id = ?1 AND profile_version = ?2 AND valid_from = ?16
                 )",
                params![
                    profile.listing_id.as_str(),
                    profile.profile_version.as_str(),
                    decimal_to_canonical_text(&profile.contract_size),
                    decimal_to_canonical_text(&profile.lot_min),
                    decimal_to_canonical_text(&profile.lot_step),
                    profile.lot_max.as_ref().map(decimal_to_canonical_text),
                    profile.min_notional.as_ref().map(decimal_to_canonical_text),
                    profile.point_digits.map(i64::from),
                    tick_tiers_json.as_str(),
                    profile.session_timezone.as_str(),
                    profile.calendar_venue_id.as_str(),
                    profile
                        .daily_price_limit_pct
                        .as_ref()
                        .map(decimal_to_canonical_text),
                    profile.origin_mode.as_str(),
                    observed_at.as_str(),
                    recorded_at.as_str(),
                    valid_from.as_str(),
                    valid_to.as_deref(),
                    profile.spec_sha256.as_str(),
                    payload.as_str(),
                ],
            )
            .map_err(storage_err)?;
        if profile_inserted == 1 {
            outcome.profile_rows_inserted += 1;
        } else {
            outcome.profile_rows_unchanged += 1;
        }
    }
    tx.commit().map_err(storage_err)?;
    Ok(outcome)
}

fn contract_type_text(contract_type: &ContractType) -> String {
    match contract_type {
        ContractType::Spot => "spot".to_string(),
        ContractType::Cfd => "cfd".to_string(),
        ContractType::Future => "future".to_string(),
        ContractType::Other(raw) => raw.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SqliteMarketStore;
    use aiges_domain::{
        ProfileOriginMode, TickSizeTier, REGISTRY_PROFILE_BUNDLE_STATUS,
        REGISTRY_PROFILE_BUNDLE_VERSION,
    };
    use rust_decimal_macros::dec;

    fn utc(s: &str) -> DateTime<Utc> {
        aiges_domain::utc_from_text(s).unwrap()
    }

    fn seed_listing(conn: &Connection, listing_id: &str, symbol: &str, canonical: &str) {
        conn.execute(
            "INSERT INTO venues (venue_id) VALUES ('EXNESS_OTC') ON CONFLICT DO NOTHING",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO providers (provider_id) VALUES ('exness') ON CONFLICT DO NOTHING",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO canonical_instruments
             (canonical_instrument_id, market_class, underlying, isin, external_ids_json)
             VALUES (?1, 'forex', NULL, NULL, '[]') ON CONFLICT DO NOTHING",
            params![canonical],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO listings
             (listing_id, canonical_instrument_id, venue_id, provider_id, symbol,
              venue_segment, price_currency, settlement_currency, contract_type,
              valid_from, valid_to, name, isin, source_product)
             VALUES (?1, ?2, 'EXNESS_OTC', 'exness', ?3, 'SPOT', 'USD', 'USD', 'cfd',
                     '2019-01-01', NULL, NULL, NULL, 'exness_forex_h1_bid_ask')",
            params![listing_id, canonical, symbol],
        )
        .unwrap();
    }

    fn sample_profile(listing_id: &str, version: &str) -> ListingMarketProfile {
        ListingMarketProfile {
            listing_id: ListingId::new(listing_id).unwrap(),
            canonical_instrument_id: CanonicalInstrumentId::new("EURUSD").unwrap(),
            market_class: aiges_domain::MarketClass::Forex,
            venue_id: VenueId::new("EXNESS_OTC").unwrap(),
            provider_id: ProviderId::new("exness").unwrap(),
            symbol: Symbol::new("EURUSD").unwrap(),
            contract_type: ContractType::Cfd,
            base_currency: CurrencyCode::new("EUR").unwrap(),
            quote_currency: CurrencyCode::new("USD").unwrap(),
            price_currency: CurrencyCode::new("USD").unwrap(),
            settlement_currency: CurrencyCode::new("USD").unwrap(),
            contract_size: dec!(100000),
            lot_min: dec!(0.01),
            lot_step: dec!(0.01),
            lot_max: Some(dec!(200)),
            min_notional: None,
            point_digits: Some(5),
            tick_tiers: vec![TickSizeTier {
                min_price_inclusive: dec!(0),
                max_price_exclusive: None,
                tick_size: dec!(0.00001),
            }],
            session_timezone: "UTC".to_string(),
            calendar_venue_id: VenueId::new("EXNESS_FX").unwrap(),
            daily_price_limit_pct: None,
            profile_version: version.to_string(),
            spec_sha256: "ab".repeat(32),
            source: "test".to_string(),
            origin_mode: ProfileOriginMode::RetrospectiveStaticAssumption,
            observed_at: utc("2026-12-30T02:05:20Z"),
            recorded_at: utc("2026-12-30T02:06:00Z"),
            valid_from: utc("2019-01-01T00:00:00Z"),
            valid_to: None,
        }
    }

    fn sample_bundle(profile: ListingMarketProfile) -> RegistryProfileBundle {
        RegistryProfileBundle {
            version: REGISTRY_PROFILE_BUNDLE_VERSION.to_string(),
            status: REGISTRY_PROFILE_BUNDLE_STATUS.to_string(),
            source: "test".to_string(),
            sha256: "cd".repeat(32),
            profiles: vec![profile],
        }
    }

    #[test]
    fn poc2_append_only_triggers_reject_replace_update_delete_without_recursive_triggers() {
        let mut store = SqliteMarketStore::open_in_memory().unwrap();
        let listing_id = "exness:EXNESS_OTC:EURUSD:SPOT";
        seed_listing(&store.conn, listing_id, "EURUSD", "EURUSD");
        let bundle = sample_bundle(sample_profile(listing_id, "market-profile-exness-fx-v0.1"));
        persist_registry_profile_bundle(&mut store.conn, &bundle).unwrap();

        let fresh = Connection::open_in_memory().unwrap();
        drop(fresh);
        // Same connection, but explicitly ensure recursive_triggers is off.
        store
            .conn
            .execute_batch("PRAGMA recursive_triggers = OFF;")
            .unwrap();
        let before: (i64, i64) = store
            .conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM listing_registry_versions),
                        (SELECT COUNT(*) FROM market_profile_versions)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(before, (1, 1));
        let err = store
            .conn
            .execute_batch(
                "INSERT OR REPLACE INTO listing_registry_versions
                 (registry_version_id, listing_id, canonical_instrument_id, market_class,
                  venue_id, provider_id, symbol, contract_type, base_currency, quote_currency,
                  price_currency, settlement_currency, profile_version, spec_sha256, source,
                  origin_mode, observed_at, recorded_at, valid_from, valid_to, payload_json)
                 VALUES (1, 'exness:EXNESS_OTC:EURUSD:SPOT', 'EURUSD', 'forex', 'EXNESS_OTC',
                         'exness', 'EURUSD', 'cfd', 'EUR', 'USD', 'USD', 'USD',
                         'market-profile-exness-fx-v0.1', 'tampered', 'tampered',
                         'retrospective_static_assumption', '2026-12-30T02:05:20.000000000Z',
                         '2026-12-30T02:06:00.000000000Z', '2019-01-01T00:00:00.000000000Z', NULL, 'tampered');",
            )
            .unwrap_err();
        assert!(err.to_string().contains("append-only"), "{err}");
        let err = store
            .conn
            .execute_batch(
                "INSERT OR REPLACE INTO market_profile_versions
                 (market_profile_version_id, listing_id, profile_version, contract_size, lot_min,
                  lot_step, lot_max, min_notional, point_digits, tick_tiers_json,
                  session_timezone, calendar_venue_id, daily_price_limit_pct, origin_mode,
                  observed_at, recorded_at, valid_from, valid_to, spec_sha256, payload_json)
                 VALUES (1, 'exness:EXNESS_OTC:EURUSD:SPOT', 'market-profile-exness-fx-v0.1',
                         '1', '0.01', '0.01', '200', NULL, 5, '[]', 'UTC', 'EXNESS_FX', NULL,
                         'retrospective_static_assumption', '2026-12-30T02:05:20.000000000Z',
                         '2026-12-30T02:06:00.000000000Z', '2019-01-01T00:00:00.000000000Z', NULL, 'tampered', 'tampered');",
            )
            .unwrap_err();
        assert!(err.to_string().contains("append-only"), "{err}");
        assert!(store
            .conn
            .execute_batch("UPDATE market_profile_versions SET contract_size = '1';")
            .is_err());
        assert!(store
            .conn
            .execute_batch("DELETE FROM market_profile_versions;")
            .is_err());
        let after: (i64, i64, String) = store
            .conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM listing_registry_versions),
                        (SELECT COUNT(*) FROM market_profile_versions),
                        (SELECT spec_sha256 FROM market_profile_versions LIMIT 1)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(after.0, 1);
        assert_eq!(after.1, 1);
        assert_eq!(after.2, "ab".repeat(32));
    }

    #[test]
    fn poc2_query_plan_uses_listing_valid_from_index() {
        let store = SqliteMarketStore::open_in_memory().unwrap();
        let mut stmt = store
            .conn
            .prepare(
                "EXPLAIN QUERY PLAN
                 SELECT payload_json FROM market_profile_versions
                 WHERE listing_id = ?1 ORDER BY valid_from ASC, profile_version ASC",
            )
            .unwrap();
        let plan: Vec<String> = stmt
            .query_map(params!["exness:EXNESS_OTC:EURUSD:SPOT"], |r| {
                r.get::<_, String>(3)
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let joined = plan.join(" | ");
        assert!(
            joined.contains("idx_market_profile_versions_lookup"),
            "query plan must use the (listing_id, valid_from) index: {joined}"
        );
    }

    #[test]
    fn poc2_v20_with_data_upgrades_to_v21_without_changing_old_rows() {
        let db = temp_db_path("upgrade-v20");
        let before;
        {
            let mut conn = Connection::open(&db).unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            let applied =
                crate::migrations::migrate(&mut conn, &crate::migrations::MIGRATIONS[..20])
                    .unwrap();
            assert_eq!(
                applied,
                vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20]
            );
            conn.execute_batch(
                "INSERT INTO venues (venue_id) VALUES ('EXNESS_OTC');
                 INSERT INTO providers (provider_id) VALUES ('exness');
                 INSERT INTO canonical_instruments
                   (canonical_instrument_id, market_class, underlying, isin, external_ids_json)
                   VALUES ('EURUSD', 'forex', NULL, NULL, '[]');
                 INSERT INTO listings
                   (listing_id, canonical_instrument_id, venue_id, provider_id, symbol,
                    venue_segment, price_currency, settlement_currency, contract_type,
                    valid_from, valid_to, name, isin, source_product)
                   VALUES ('exness:EXNESS_OTC:EURUSD:SPOT', 'EURUSD', 'EXNESS_OTC', 'exness',
                           'EURUSD', 'SPOT', 'USD', 'USD', 'cfd', '2019-01-01', NULL, NULL, NULL,
                           'exness_forex_h1_bid_ask');
                 INSERT INTO market_profiles
                   (profile_version, listing_id, symbol, isin, effective_from, effective_to,
                    lot_size, session_timezone, avg_daily_value_idr, atr_pct,
                    estimated_spread_bps, has_unverified_corporate_action, payload_json)
                   VALUES ('idx-profile-v0.1', 'bei:IDX:BBCA:RG', 'BBCA', NULL, '2021-01-01',
                           NULL, '100', 'Asia/Jakarta', NULL, NULL, '25', 0, '{}');",
            )
            .unwrap();
            before = snapshot(&conn);
        }
        let store = SqliteMarketStore::open(&db).unwrap();
        assert_eq!(store.current_schema_version().unwrap(), 23);
        let has_registry_version: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM schema_migrations
                 WHERE version = 21 AND name = 'versioned_registry_profiles'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(has_registry_version, 1);
        assert_eq!(store.integrity_check().unwrap(), vec!["ok".to_string()]);
        assert!(store.foreign_key_check().unwrap().is_empty());
        let after = snapshot(&store.conn);
        for (table, rows) in &before {
            assert_eq!(
                after.get(table),
                Some(rows),
                "old table '{table}' changed during v20 -> v21 upgrade"
            );
        }
        let new_counts: (i64, i64) = store
            .conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM listing_registry_versions),
                        (SELECT COUNT(*) FROM market_profile_versions)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(new_counts, (0, 0));
        drop(store);
        let reopened = SqliteMarketStore::open(&db).unwrap();
        assert_eq!(reopened.current_schema_version().unwrap(), 23);
        assert_eq!(snapshot(&reopened.conn), after);
    }

    fn temp_db_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("aiges-p0a07-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("upgrade.sqlite")
    }

    fn snapshot(conn: &Connection) -> std::collections::BTreeMap<String, Vec<String>> {
        let tables = [
            "venues",
            "providers",
            "canonical_instruments",
            "listings",
            "market_profiles",
        ];
        let mut out = std::collections::BTreeMap::new();
        for table in tables {
            let mut stmt = conn
                .prepare(&format!("SELECT * FROM {table} ORDER BY rowid"))
                .unwrap();
            let cols = stmt.column_count();
            let rows = stmt
                .query_map([], |r| {
                    let mut cells = Vec::new();
                    for idx in 0..cols {
                        let value: rusqlite::types::Value = r.get(idx)?;
                        cells.push(format!("{value:?}"));
                    }
                    Ok(cells.join("|"))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            out.insert(table.to_string(), rows);
        }
        out
    }
}
