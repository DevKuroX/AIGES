use aiges_domain::{
    CorporateActionEvent, CorporateActionType, DataQuality, DomainError, DomainResult,
    QuarantineReason, QuarantineRecord, QuarantineSeverity, TimestampSet,
};
use chrono::NaiveDate;
use quick_xml::events::Event;
use quick_xml::Reader;

/// Parses an IDX Data Reference `E0X3` XML disclosure file (e.g., `20250206_idx-data-reference-sample_e0x3.txt`).
/// Preserves `dataVersion`, `submitDateTime`, `correctionFrom`, and flags post-ex-date revisions.
/// Never fabricates an `ISIN` (absent in E0X3 XML).
pub fn parse_e0x3_xml(
    xml: &str,
    source_product: &str,
    source_file: &str,
    received_at: chrono::DateTime<chrono::Utc>,
) -> DomainResult<(Vec<CorporateActionEvent>, Vec<QuarantineRecord>)> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut path: Vec<String> = Vec::new();
    let mut form_code = String::new();
    let mut form_name = String::new();
    let mut data_id: Option<String> = None;
    let mut data_version: i64 = 1;
    let mut correction_from: Option<String> = None;
    let mut kode_emiten = String::new();
    let mut nama_emiten: Option<String> = None;
    let mut status_emiten: Option<String> = None;
    let mut nomor_surat: Option<String> = None;
    let mut perihal: Option<String> = None;
    let mut submit_datetime: Option<String> = None;
    let mut effective_date: Option<NaiveDate> = None;
    let mut jenis_form = String::new();
    let mut tgl_cum: Option<NaiveDate> = None;
    let mut tgl_ex: Option<NaiveDate> = None;
    let mut tgl_dps: Option<String> = None;
    let mut tgl_pembayaran: Option<NaiveDate> = None;
    let mut rasio1: Option<String> = None;
    let mut rasio2: Option<String> = None;

    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                path.push(tag);
            }
            Ok(Event::End(_)) => {
                path.pop();
            }
            Ok(Event::Text(e)) => {
                let text = e
                    .unescape()
                    .map_err(|err| DomainError::ParseError {
                        source_name: source_file.to_string(),
                        message: err.to_string(),
                    })?
                    .trim()
                    .to_string();
                if text.is_empty() {
                    continue;
                }
                let current = path.last().map(String::as_str).unwrap_or("");
                let in_form_header =
                    path.iter().any(|p| p == "formData") && path.iter().any(|p| p == "header");
                let in_korp_dividen = path.iter().any(|p| p == "korpDividen");

                if in_form_header {
                    match current {
                        "formCode" => form_code = text,
                        "formName" => form_name = text,
                        "dataId" => data_id = Some(text),
                        "dataVersion" => {
                            if let Ok(v) = text.parse::<i64>() {
                                data_version = v;
                            }
                        }
                        "correctionFrom" => correction_from = Some(text),
                        "kodeEmiten" => kode_emiten = text,
                        "namaEmiten" => nama_emiten = Some(text),
                        "statusEmiten" => status_emiten = Some(text),
                        "nomorSurat" => nomor_surat = Some(text),
                        "perihal" => perihal = Some(text),
                        "submitDateTime" => submit_datetime = Some(text),
                        "effectiveDate" => effective_date = parse_iso_date_prefix(&text),
                        _ => {}
                    }
                } else if current == "jenisForm" && jenis_form.is_empty() {
                    jenis_form = text;
                } else if in_korp_dividen {
                    match current {
                        "tglCum" => tgl_cum = parse_iso_date_prefix(&text),
                        "tglExRegulerDanNegosiasi" => tgl_ex = parse_iso_date_prefix(&text),
                        "tglDPS" => tgl_dps = Some(text),
                        "tglPembayaran" => tgl_pembayaran = parse_iso_date_prefix(&text),
                        "rasio1" => rasio1 = Some(text),
                        "rasio2" => rasio2 = Some(text),
                        _ => {}
                    }
                } else if current == "tglPembayaran" && tgl_pembayaran.is_none() {
                    tgl_pembayaran = parse_iso_date_prefix(&text);
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => {
                return Err(DomainError::ParseError {
                    source_name: source_file.to_string(),
                    message: format!("XML parse error: {err}"),
                });
            }
            _ => {}
        }
        buf.clear();
    }

    let mut quarantine = Vec::new();
    let ticker = match crate::bei_identity::bei_symbol(&kode_emiten) {
        Ok(t) => t,
        Err(err) => {
            quarantine.push(QuarantineRecord {
                source_product: source_product.to_string(),
                source_file: source_file.to_string(),
                record_locator: "mwData/req/raw/formData/header/kodeEmiten".to_string(),
                symbol: Some(kode_emiten),
                severity: QuarantineSeverity::Rejected,
                data_quality: DataQuality::Quarantined,
                reason: QuarantineReason::InvalidSymbol,
                detail: err.to_string(),
                raw_excerpt: form_code,
            });
            return Ok((Vec::new(), quarantine));
        }
    };

    let submit_date = submit_datetime.as_deref().and_then(parse_iso_date_prefix);
    let reference_date = tgl_ex.or(tgl_cum);
    let is_post_ex_revision = match (submit_date, reference_date) {
        (Some(sub), Some(ref_d)) => sub > ref_d,
        _ => false,
    };

    if is_post_ex_revision {
        quarantine.push(QuarantineRecord {
            source_product: source_product.to_string(),
            source_file: source_file.to_string(),
            record_locator: format!("formCode={form_code};dataVersion={data_version}"),
            symbol: Some(ticker.as_str().to_string()),
            severity: QuarantineSeverity::Warning,
            data_quality: DataQuality::Quarantined,
            reason: QuarantineReason::PostExDateCorporateActionRevision,
            detail: format!(
                "submitDateTime ({}) arrived AFTER ex/cum date ({}) on dataVersion={}; must NOT treat ex_date as available_at",
                submit_datetime.as_deref().unwrap_or("unknown"),
                reference_date.map(|d| d.to_string()).unwrap_or_default(),
                data_version
            ),
            raw_excerpt: perihal.clone().unwrap_or_default(),
        });
    }

    let action_type = CorporateActionType::from_jenis_form(&jenis_form);
    let event = CorporateActionEvent {
        form_code,
        form_name,
        data_id,
        data_version,
        correction_from,
        canonical_instrument_id: crate::bei_identity::equity_canonical_id(&ticker)?,
        symbol: ticker,
        isin: None, // Explicitly absent in E0X3 XML; never fabricated.
        issuer_name: nama_emiten,
        issuer_status: status_emiten,
        action_type,
        raw_jenis_form: jenis_form,
        letter_number: nomor_surat,
        subject: perihal,
        submit_datetime: submit_datetime.clone(),
        effective_date,
        cum_date: tgl_cum,
        ex_date: tgl_ex,
        dps_datetime: tgl_dps,
        payment_date: tgl_pembayaran,
        ratio_numerator: rasio1,
        ratio_denominator: rasio2,
        is_post_ex_revision,
        source_product: source_product.to_string(),
        source_file: source_file.to_string(),
        // Ex/cum/payment dates are dates, kept on the event. `submitDateTime` is used as
        // publication and availability time only when it carries an explicit offset;
        // otherwise the text is kept raw and availability stays unverified.
        timestamps: {
            let published = submit_datetime
                .as_deref()
                .and_then(|t| aiges_domain::utc_from_text(t).ok());
            TimestampSet {
                source_published_at: published,
                source_time_raw: if published.is_none() {
                    submit_datetime.clone()
                } else {
                    None
                },
                available_at: published,
                ..TimestampSet::received(received_at)
            }
        },
    };

    Ok((vec![event], quarantine))
}

fn parse_iso_date_prefix(raw: &str) -> Option<NaiveDate> {
    let trimmed = raw.trim();
    if trimmed.len() >= 10 {
        NaiveDate::parse_from_str(&trimmed[..10], "%Y-%m-%d").ok()
    } else {
        None
    }
}
