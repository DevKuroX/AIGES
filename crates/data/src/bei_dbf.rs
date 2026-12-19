use std::collections::BTreeMap;

use aiges_domain::{Decimal, DomainError, DomainResult};

/// Pure-Rust minimal dBase III/IV (`.DBF`) reader for BEI `SO*.DBF` (`STK_FIRST` Open price)
/// and `CP*.DBF` (`STK_CLOS` Close price).
#[derive(Debug, Clone)]
pub struct DbfField {
    pub name: String,
    pub field_type: char,
    pub length: usize,
}

#[derive(Debug, Clone)]
pub struct DbfTable {
    pub fields: Vec<DbfField>,
    pub rows: Vec<BTreeMap<String, String>>,
}

pub fn parse_dbf(bytes: &[u8], source_name: &str) -> DomainResult<DbfTable> {
    if bytes.len() < 32 {
        return Err(DomainError::ParseError {
            source_name: source_name.to_string(),
            message: "DBF payload shorter than 32-byte header".to_string(),
        });
    }

    let num_records = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let header_len = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
    let record_len = u16::from_le_bytes([bytes[10], bytes[11]]) as usize;

    if header_len < 33 || record_len == 0 || bytes.len() < header_len {
        return Err(DomainError::ParseError {
            source_name: source_name.to_string(),
            message: format!(
                "invalid DBF geometry header_len={header_len} record_len={record_len} total={}",
                bytes.len()
            ),
        });
    }

    let mut fields = Vec::new();
    let mut offset = 32usize;
    while offset + 32 <= header_len {
        if bytes[offset] == 0x0D {
            break;
        }
        let raw_name = &bytes[offset..offset + 11];
        let name_end = raw_name.iter().position(|&b| b == 0).unwrap_or(11);
        let name = String::from_utf8_lossy(&raw_name[..name_end])
            .trim()
            .to_uppercase();
        let field_type = bytes[offset + 11] as char;
        let length = bytes[offset + 16] as usize;
        fields.push(DbfField {
            name,
            field_type,
            length,
        });
        offset += 32;
    }

    let mut rows = Vec::with_capacity(num_records);
    let mut pos = header_len;
    for _ in 0..num_records {
        if pos + record_len > bytes.len() {
            break;
        }
        let rec = &bytes[pos..pos + record_len];
        pos += record_len;
        // Skip deleted records ('*') or EOF marker (0x1A)
        if rec[0] == 0x1A {
            break;
        }
        if rec[0] == b'*' {
            continue;
        }
        let mut map = BTreeMap::new();
        let mut fpos = 1usize;
        for f in &fields {
            if fpos + f.length > rec.len() {
                break;
            }
            let val = String::from_utf8_lossy(&rec[fpos..fpos + f.length])
                .trim()
                .to_string();
            map.insert(f.name.clone(), val);
            fpos += f.length;
        }
        rows.push(map);
    }

    Ok(DbfTable { fields, rows })
}

#[derive(Debug, Clone)]
pub struct SoFirstTradeRow {
    pub trade_date: String,
    pub ticker: String,
    pub name: String,
    pub open_price: Decimal,
}

/// Parses BEI `SO*.DBF` (`Stock First Transaction`), returning `STK_FIRST` as Open price.
pub fn parse_so_dbf(bytes: &[u8], source_name: &str) -> DomainResult<Vec<SoFirstTradeRow>> {
    let table = parse_dbf(bytes, source_name)?;
    let mut out = Vec::new();
    for row in table.rows {
        let Some(code) = row
            .get("STK_CODE")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(first_str) = row
            .get("STK_FIRST")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if let Ok(open_price) = first_str.replace(',', "").parse::<Decimal>() {
            if open_price > Decimal::ZERO {
                out.push(SoFirstTradeRow {
                    trade_date: row.get("STK_CDAT").cloned().unwrap_or_default(),
                    ticker: code.to_uppercase(),
                    name: row.get("STK_NAME").cloned().unwrap_or_default(),
                    open_price,
                });
            }
        }
    }
    Ok(out)
}
