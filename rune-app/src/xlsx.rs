//! Pure-Rust `.xlsx` / `.xlsm` / `.csv` spreadsheet reader matching `core/src@android/vitapmate/data/Spreadsheet.kt`.
//! Uses `miniz_oxide` (deflate) and `roxmltree` (zero-DTD XML) already in our dependency graph.

use std::collections::{BTreeMap, HashMap};

use vmate_domain::pages::mess_menu::MessTable;

const MAX_ROWS: usize = 500;
const MAX_COLS: usize = 50;
const MAX_ENTRY_BYTES: usize = 16 * 1024 * 1024;

/// Reads an `.xlsx`/`.xlsm` or `.csv` file from bytes into `Vec<MessTable>`.
pub fn read_spreadsheet_bytes(bytes: &[u8], file_name: &str) -> Result<Vec<MessTable>, String> {
    if file_name.to_ascii_lowercase().ends_with(".csv") {
        let text = std::str::from_utf8(bytes).map_err(|_| "CSV file is not valid UTF-8")?;
        let rows: Vec<Vec<String>> = text.lines().take(MAX_ROWS).map(parse_csv_line).collect();
        let name = file_name
            .trim_end_matches(".csv")
            .trim_end_matches(".CSV")
            .to_string();
        return Ok(vec![MessTable { name, rows }]);
    }

    let entries = read_zip_entries(bytes)?;
    let xml_str = |path: &str| -> Option<String> {
        let raw = entries
            .get(path)
            .or_else(|| entries.get(path.trim_start_matches('/')))?;
        String::from_utf8(raw.clone()).ok()
    };

    // 1. Shared strings (`xl/sharedStrings.xml`), excluding `<rPh>` phonetic runs.
    let mut strings: Vec<String> = Vec::new();
    if let Some(sst_xml) = xml_str("xl/sharedStrings.xml")
        && let Ok(doc) = roxmltree::Document::parse(&sst_xml)
    {
        for si in doc.descendants().filter(|n| n.has_tag_name("si")) {
            let mut buf = String::new();
            for t in si.descendants().filter(|n| n.has_tag_name("t")) {
                if t.parent().is_some_and(|p| p.has_tag_name("rPh")) {
                    continue;
                }
                if let Some(txt) = t.text() {
                    buf.push_str(txt);
                }
            }
            strings.push(buf);
        }
    }

    // 2. Workbook relationships (`xl/_rels/workbook.xml.rels`).
    let mut targets: HashMap<String, String> = HashMap::new();
    if let Some(rels_xml) = xml_str("xl/_rels/workbook.xml.rels")
        && let Ok(doc) = roxmltree::Document::parse(&rels_xml)
    {
        for rel in doc.descendants().filter(|n| n.has_tag_name("Relationship")) {
            if let (Some(id), Some(target)) = (rel.attribute("Id"), rel.attribute("Target")) {
                let clean = target
                    .trim_start_matches("/xl/")
                    .trim_start_matches("xl/")
                    .trim_start_matches('/');
                targets.insert(id.to_string(), format!("xl/{clean}"));
            }
        }
    }

    // 3. Sheet list (`xl/workbook.xml`).
    let mut sheets: Vec<(String, String)> = Vec::new();
    if let Some(wb_xml) = xml_str("xl/workbook.xml")
        && let Ok(doc) = roxmltree::Document::parse(&wb_xml)
    {
        for sh in doc.descendants().filter(|n| n.has_tag_name("sheet")) {
            let name = sh.attribute("name").unwrap_or("Sheet").to_string();
            let rid = sh
                .attributes()
                .find(|a| a.name() == "id")
                .map(|a| a.value());
            if let Some(path) = rid.and_then(|id| targets.get(id)) {
                sheets.push((name, path.clone()));
            }
        }
    }
    if sheets.is_empty() {
        return Err("Not an .xlsx spreadsheet.".into());
    }

    // 4. Parse each worksheet (`xl/worksheets/sheetN.xml`).
    let mut out = Vec::with_capacity(sheets.len());
    for (name, path) in sheets {
        let mut cells: BTreeMap<usize, BTreeMap<usize, String>> = BTreeMap::new();
        let mut max_col = 0usize;
        if let Some(sheet_xml) = xml_str(&path)
            && let Ok(doc) = roxmltree::Document::parse(&sheet_xml)
        {
            for (i, row_node) in doc
                .descendants()
                .filter(|n| n.has_tag_name("row"))
                .enumerate()
            {
                let r = row_node
                    .attribute("r")
                    .and_then(|s| s.parse::<usize>().ok())
                    .and_then(|v| v.checked_sub(1))
                    .unwrap_or(i);
                if r >= MAX_ROWS {
                    continue;
                }
                for (j, c) in row_node
                    .children()
                    .filter(|n| n.has_tag_name("c"))
                    .enumerate()
                {
                    let col = c.attribute("r").and_then(column_of).unwrap_or(j);
                    if col >= MAX_COLS {
                        continue;
                    }
                    let raw = c
                        .descendants()
                        .find(|n| n.has_tag_name("v"))
                        .and_then(|n| n.text())
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            c.descendants()
                                .filter(|n| n.has_tag_name("t"))
                                .filter_map(|n| n.text())
                                .collect::<String>()
                        });
                    let cell_type = c.attribute("t").unwrap_or("");
                    let val = match cell_type {
                        "s" => raw
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .and_then(|idx| strings.get(idx))
                            .cloned()
                            .unwrap_or_default(),
                        "b" => {
                            if raw.trim() == "1" {
                                "TRUE".to_string()
                            } else {
                                "FALSE".to_string()
                            }
                        }
                        "inlineStr" | "str" | "e" => raw,
                        _ => raw.strip_suffix(".0").unwrap_or(&raw).to_string(),
                    };
                    if !val.is_empty() {
                        max_col = max_col.max(col + 1);
                        cells.entry(r).or_default().insert(col, val);
                    }
                }
            }
        }
        let rows = if let Some(&last_row) = cells.keys().next_back() {
            (0..=last_row)
                .map(|r| {
                    (0..max_col)
                        .map(|c| {
                            cells
                                .get(&r)
                                .and_then(|rm| rm.get(&c))
                                .cloned()
                                .unwrap_or_default()
                        })
                        .collect()
                })
                .collect()
        } else {
            Vec::new()
        };
        out.push(MessTable { name, rows });
    }
    Ok(out)
}

fn column_of(cell_ref: &str) -> Option<usize> {
    let letters: String = cell_ref
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    if letters.is_empty() || letters.len() > 4 {
        return None;
    }
    let mut n = 0usize;
    for ch in letters.chars() {
        let up = ch.to_ascii_uppercase();
        if !up.is_ascii_uppercase() {
            return None;
        }
        n = n * 26 + (up as usize - 'A' as usize + 1);
    }
    n.checked_sub(1)
}

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut cols = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            cols.push(std::mem::take(&mut cur));
            if cols.len() >= MAX_COLS {
                break;
            }
        } else {
            cur.push(c);
        }
    }
    if cols.len() < MAX_COLS {
        cols.push(cur);
    }
    cols
}

/// Minimal ZIP Central Directory reader (supports Stored=0 and Deflate=8 via `miniz_oxide`).
fn read_zip_entries(data: &[u8]) -> Result<HashMap<String, Vec<u8>>, String> {
    if data.len() < 22 {
        return Err("File is too small to be an .xlsx archive".into());
    }
    // Locate End of Central Directory record (PK\x05\x06).
    let min_eocd = data.len().saturating_sub(65_557);
    let mut eocd_pos = None;
    for i in (min_eocd..=data.len() - 22).rev() {
        if &data[i..i + 4] == b"PK\x05\x06" {
            eocd_pos = Some(i);
            break;
        }
    }
    let eocd = eocd_pos.ok_or_else(|| "Not a valid .xlsx zip archive".to_string())?;
    let total_entries = u16::from_le_bytes([data[eocd + 10], data[eocd + 11]]) as usize;
    let cd_offset = u32::from_le_bytes([
        data[eocd + 16],
        data[eocd + 17],
        data[eocd + 18],
        data[eocd + 19],
    ]) as usize;

    let mut out = HashMap::new();
    let mut pos = cd_offset;
    for _ in 0..total_entries {
        if pos + 46 > data.len() || &data[pos..pos + 4] != b"PK\x01\x02" {
            break;
        }
        let method = u16::from_le_bytes([data[pos + 10], data[pos + 11]]);
        let comp_size = u32::from_le_bytes([
            data[pos + 20],
            data[pos + 21],
            data[pos + 22],
            data[pos + 23],
        ]) as usize;
        let name_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 30], data[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([data[pos + 32], data[pos + 33]]) as usize;
        let local_offset = u32::from_le_bytes([
            data[pos + 42],
            data[pos + 43],
            data[pos + 44],
            data[pos + 45],
        ]) as usize;

        if pos + 46 + name_len > data.len() {
            break;
        }
        let name = String::from_utf8_lossy(&data[pos + 46..pos + 46 + name_len]).into_owned();
        pos += 46 + name_len + extra_len + comment_len;

        if !name.ends_with(".xml") && !name.ends_with(".rels") {
            continue;
        }
        if local_offset + 30 > data.len() || &data[local_offset..local_offset + 4] != b"PK\x03\x04"
        {
            continue;
        }
        let l_name_len =
            u16::from_le_bytes([data[local_offset + 26], data[local_offset + 27]]) as usize;
        let l_extra_len =
            u16::from_le_bytes([data[local_offset + 28], data[local_offset + 29]]) as usize;
        let data_start = local_offset + 30 + l_name_len + l_extra_len;
        let Some(data_end) = data_start.checked_add(comp_size) else {
            continue;
        };
        if data_end > data.len() {
            continue;
        }
        let slice = &data[data_start..data_end];
        let decoded = match method {
            0 => slice.to_vec(),
            8 => match miniz_oxide::inflate::decompress_to_vec_with_limit(slice, MAX_ENTRY_BYTES) {
                Ok(v) => v,
                Err(_) => continue,
            },
            _ => continue,
        };
        out.insert(name, decoded);
    }
    Ok(out)
}
