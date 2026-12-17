//! CPA package files (#98): a workbook (.xlsx) and a printable PDF, written by
//! hand so the canister needs no extra crates. Both are deterministic: the same
//! frozen version always gives the same bytes (fixed zip timestamps, no clock).
//!
//! The workbook is a zip in "stored" mode (no compression) holding the minimal
//! Office Open XML parts, one worksheet per table, numbers as numbers. The PDF
//! is text only, Helvetica, US Letter, one table after another.

/// A table in the package: a sheet in the workbook, a section in the PDF.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub title: String,
    pub header: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Text(String),
    /// Dollars from cents, shown with two decimals.
    Money(i64),
}

impl Cell {
    fn text(&self) -> String {
        match self {
            Cell::Text(t) => t.clone(),
            Cell::Money(c) => money(*c),
        }
    }
}

/// `-1234567` → `-12,345.67`.
pub fn money(cents: i64) -> String {
    let neg = cents < 0;
    let abs = cents.unsigned_abs();
    let dollars = (abs / 100).to_string();
    let mut grouped = String::new();
    for (i, ch) in dollars.chars().enumerate() {
        if i > 0 && (dollars.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}{grouped}.{:02}", if neg { "-" } else { "" }, abs % 100)
}

// ---- workbook ----

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML 1.0 forbids most control characters.
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Sheet names: at most 31 characters, none of `[]:*?/\`.
fn sheet_name(title: &str) -> String {
    let clean: String = title
        .chars()
        .map(|c| if "[]:*?/\\".contains(c) { ' ' } else { c })
        .collect();
    clean.chars().take(31).collect()
}

fn column(i: usize) -> String {
    let mut n = i + 1;
    let mut s = Vec::new();
    while n > 0 {
        let r = (n - 1) % 26;
        s.push(b'A' + r as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).expect("ascii")
}

fn sheet_xml(t: &Table) -> String {
    let mut x = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
<cols><col min=\"1\" max=\"1\" width=\"14\" customWidth=\"1\"/>\
<col min=\"2\" max=\"2\" width=\"44\" customWidth=\"1\"/>\
<col min=\"3\" max=\"8\" width=\"16\" customWidth=\"1\"/></cols><sheetData>",
    );
    let write_row = |r: usize, cells: Vec<(bool, String, Option<i64>)>, x: &mut String| {
        x.push_str(&format!("<row r=\"{}\">", r + 1));
        for (c, (bold, text, cents)) in cells.into_iter().enumerate() {
            let at = format!("{}{}", column(c), r + 1);
            match cents {
                Some(v) => {
                    let sign = if v < 0 { "-" } else { "" };
                    let a = v.unsigned_abs();
                    x.push_str(&format!(
                        "<c r=\"{at}\" s=\"2\"><v>{sign}{}.{:02}</v></c>",
                        a / 100,
                        a % 100
                    ));
                }
                None => x.push_str(&format!(
                    "<c r=\"{at}\" t=\"inlineStr\"{}><is><t>{}</t></is></c>",
                    if bold { " s=\"1\"" } else { "" },
                    xml_escape(&text)
                )),
            }
        }
        x.push_str("</row>");
    };
    write_row(0, vec![(true, t.title.clone(), None)], &mut x);
    write_row(
        1,
        t.header.iter().map(|h| (true, h.clone(), None)).collect(),
        &mut x,
    );
    for (i, row) in t.rows.iter().enumerate() {
        let cells = row
            .iter()
            .map(|c| match c {
                Cell::Text(s) => (false, s.clone(), None),
                Cell::Money(v) => (false, String::new(), Some(*v)),
            })
            .collect();
        write_row(i + 2, cells, &mut x);
    }
    x.push_str("</sheetData></worksheet>");
    x
}

/// The workbook as .xlsx bytes.
pub fn xlsx(tables: &[Table]) -> Vec<u8> {
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut types = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>",
    );
    let mut sheets = String::new();
    let mut rels = String::new();
    let mut used = Vec::<String>::new();
    for (i, t) in tables.iter().enumerate() {
        let n = i + 1;
        types.push_str(&format!(
            "<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"
        ));
        let mut name = sheet_name(&t.title);
        if used.contains(&name) {
            name = format!("{} {n}", name.chars().take(28).collect::<String>());
        }
        used.push(name.clone());
        sheets.push_str(&format!(
            "<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>",
            xml_escape(&name)
        ));
        rels.push_str(&format!(
            "<Relationship Id=\"rId{n}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"
        ));
        parts.push((
            format!("xl/worksheets/sheet{n}.xml"),
            sheet_xml(t).into_bytes(),
        ));
    }
    let styles_id = tables.len() + 1;
    rels.push_str(&format!(
        "<Relationship Id=\"rId{styles_id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>"
    ));
    types.push_str("</Types>");
    let mut all = vec![
        ("[Content_Types].xml".to_string(), types.into_bytes()),
        (
            "_rels/.rels".into(),
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
</Relationships>"
                .into(),
        ),
        (
            "xl/workbook.xml".into(),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheets>{sheets}</sheets></workbook>"
            )
            .into_bytes(),
        ),
        (
            "xl/_rels/workbook.xml.rels".into(),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}</Relationships>"
            )
            .into_bytes(),
        ),
        (
            "xl/styles.xml".into(),
            // Style 0: plain; 1: bold text; 2: #,##0.00 numbers.
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
<fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font>\
<font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
<fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills>\
<borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
<cellXfs count=\"3\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
<xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/>\
<xf numFmtId=\"4\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/></cellXfs>\
</styleSheet>"
                .into(),
        ),
    ];
    all.extend(parts);
    zip_stored(&all)
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// A zip with every entry stored uncompressed, dated 1 January 2000.
fn zip_stored(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    const DOS_TIME: u16 = 0;
    const DOS_DATE: u16 = (20 << 9) | (1 << 5) | 1;
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        let n = name.as_bytes();
        let mut local = Vec::new();
        local.extend(0x0403_4b50u32.to_le_bytes());
        local.extend(20u16.to_le_bytes()); // version needed
        local.extend(0u16.to_le_bytes()); // flags
        local.extend(0u16.to_le_bytes()); // stored
        local.extend(DOS_TIME.to_le_bytes());
        local.extend(DOS_DATE.to_le_bytes());
        local.extend(crc.to_le_bytes());
        local.extend(size.to_le_bytes());
        local.extend(size.to_le_bytes());
        local.extend((n.len() as u16).to_le_bytes());
        local.extend(0u16.to_le_bytes());
        local.extend(n);
        out.extend(local);
        out.extend(data);
        central.extend(0x0201_4b50u32.to_le_bytes());
        central.extend(20u16.to_le_bytes()); // made by
        central.extend(20u16.to_le_bytes()); // needed
        central.extend(0u16.to_le_bytes());
        central.extend(0u16.to_le_bytes());
        central.extend(DOS_TIME.to_le_bytes());
        central.extend(DOS_DATE.to_le_bytes());
        central.extend(crc.to_le_bytes());
        central.extend(size.to_le_bytes());
        central.extend(size.to_le_bytes());
        central.extend((n.len() as u16).to_le_bytes());
        central.extend(0u16.to_le_bytes()); // extra
        central.extend(0u16.to_le_bytes()); // comment
        central.extend(0u16.to_le_bytes()); // disk
        central.extend(0u16.to_le_bytes()); // internal attrs
        central.extend(0u32.to_le_bytes()); // external attrs
        central.extend(offset.to_le_bytes());
        central.extend(n);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend(central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend(cd_size.to_le_bytes());
    out.extend(cd_offset.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

// ---- PDF ----

const PAGE_W: f32 = 612.0;
const PAGE_H: f32 = 792.0;
const MARGIN: f32 = 50.0;
const LEADING: f32 = 13.0;

/// Text for a PDF string: Latin-1 (WinAnsi) only, with `\ ( )` escaped.
fn pdf_text(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        match ch {
            '\\' | '(' | ')' => {
                out.push('\\');
                out.push(ch);
            }
            c if (c as u32) < 0x20 => out.push(' '),
            c if (c as u32) < 0x7F => out.push(c),
            c if (0xA0..=0xFF).contains(&(c as u32)) => {
                out.push_str(&format!("\\{:03o}", c as u32));
            }
            '\u{2013}' | '\u{2014}' => out.push('-'),
            '\u{2018}' | '\u{2019}' => out.push('\''),
            '\u{201C}' | '\u{201D}' => out.push('"'),
            _ => out.push('?'),
        }
    }
    out
}

/// Cuts text to about `width` points of 9 pt Helvetica (a 5 pt average).
fn fit(s: &str, width: f32) -> String {
    let max = (width / 5.0) as usize;
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max.saturating_sub(3)).collect();
        t.push_str("...");
        t
    }
}

enum Op {
    Text {
        x: f32,
        bold: bool,
        size: f32,
        s: String,
    },
    /// Right-aligned, ending at `x`, 9 pt.
    Right { x: f32, s: String },
}

/// The package as PDF bytes: a heading block, then every table.
pub fn pdf(heading: &[String], tables: &[Table]) -> Vec<u8> {
    let mut pages: Vec<Vec<(f32, Op)>> = vec![Vec::new()];
    let mut y = PAGE_H - MARGIN;
    let new_page = |pages: &mut Vec<Vec<(f32, Op)>>, y: &mut f32| {
        pages.push(Vec::new());
        *y = PAGE_H - MARGIN;
    };
    for (i, h) in heading.iter().enumerate() {
        let (size, bold) = if i == 0 { (16.0, true) } else { (10.0, false) };
        // A long heading (a signed document's text, #588) runs onto more pages.
        if y < MARGIN {
            new_page(&mut pages, &mut y);
        }
        pages.last_mut().expect("page").push((
            y,
            Op::Text {
                x: MARGIN,
                bold,
                size,
                s: h.clone(),
            },
        ));
        y -= if i == 0 { 22.0 } else { LEADING };
    }
    for t in tables {
        if y < MARGIN + 4.0 * LEADING {
            new_page(&mut pages, &mut y);
        } else {
            y -= LEADING;
        }
        let cols = t.header.len().max(1);
        // First column (code or state) narrow, second wide, the rest amounts.
        let usable = PAGE_W - 2.0 * MARGIN;
        let rest = cols.saturating_sub(2) as f32;
        let money_w = if rest > 0.0 {
            (usable * 0.45) / rest
        } else {
            0.0
        };
        let first_w = usable * 0.15;
        let second_w = usable - first_w - money_w * rest;
        let x_of = |c: usize| -> (f32, bool) {
            match c {
                0 => (MARGIN, false),
                1 => (MARGIN + first_w, false),
                // Amount columns give their right edge.
                _ => (
                    MARGIN + first_w + second_w + money_w * (c - 1) as f32 - 4.0,
                    true,
                ),
            }
        };
        let width_of = |c: usize| match c {
            0 => first_w - 4.0,
            1 => second_w - 4.0,
            _ => money_w - 4.0,
        };
        let header = |pages: &mut Vec<Vec<(f32, Op)>>, y: &mut f32, cont: bool| {
            let title = if cont {
                format!("{} (continued)", t.title)
            } else {
                t.title.clone()
            };
            let page = pages.last_mut().expect("page");
            page.push((
                *y,
                Op::Text {
                    x: MARGIN,
                    bold: true,
                    size: 12.0,
                    s: title,
                },
            ));
            *y -= 16.0;
            for (c, h) in t.header.iter().enumerate() {
                let (x, right) = x_of(c);
                page.push((
                    *y,
                    if right {
                        Op::Right { x, s: h.clone() }
                    } else {
                        Op::Text {
                            x,
                            bold: true,
                            size: 9.0,
                            s: h.clone(),
                        }
                    },
                ));
            }
            *y -= LEADING;
        };
        header(&mut pages, &mut y, false);
        for row in &t.rows {
            if y < MARGIN {
                new_page(&mut pages, &mut y);
                header(&mut pages, &mut y, true);
            }
            let page = pages.last_mut().expect("page");
            for (c, cell) in row.iter().enumerate() {
                let (x, right) = x_of(c);
                let s = fit(&cell.text(), width_of(c));
                page.push((
                    y,
                    if right || matches!(cell, Cell::Money(_)) {
                        Op::Right { x, s }
                    } else {
                        Op::Text {
                            x,
                            bold: false,
                            size: 9.0,
                            s,
                        }
                    },
                ));
            }
            y -= LEADING;
        }
    }
    let total = pages.len();
    let streams: Vec<String> = pages
        .iter()
        .enumerate()
        .map(|(i, ops)| {
            let mut s = String::new();
            for (y, op) in ops {
                match op {
                    Op::Text {
                        x,
                        bold,
                        size,
                        s: t,
                    } => s.push_str(&format!(
                        "BT /{} {size} Tf {x:.1} {y:.1} Td ({}) Tj ET\n",
                        if *bold { "F2" } else { "F1" },
                        pdf_text(t)
                    )),
                    Op::Right { x, s: t } => {
                        // `x` is the right edge; Helvetica digits are 5 pt wide at 9 pt.
                        let w = t.chars().count() as f32 * 5.0;
                        s.push_str(&format!(
                            "BT /F1 9 Tf {:.1} {y:.1} Td ({}) Tj ET\n",
                            x - w,
                            pdf_text(t)
                        ));
                    }
                }
            }
            s.push_str(&format!(
                "BT /F1 8 Tf {:.1} 30 Td (Page {} of {total}) Tj ET\n",
                PAGE_W - MARGIN - 50.0,
                i + 1
            ));
            s
        })
        .collect();
    // Objects: 1 catalog, 2 pages, 3 F1, 4 F2, then a page and its content each.
    let mut objects: Vec<String> = Vec::new();
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".into());
    let kids: Vec<String> = (0..total).map(|i| format!("{} 0 R", 5 + 2 * i)).collect();
    objects.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {total} >>",
        kids.join(" ")
    ));
    objects.push(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
    );
    objects.push(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .into(),
    );
    for (i, s) in streams.iter().enumerate() {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] \
/Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
            6 + 2 * i
        ));
        objects.push(format!("<< /Length {} >>\nstream\n{s}endstream", s.len()));
    }
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for o in offsets {
        out.extend(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Table {
        Table {
            title: "P&L <November>".into(),
            header: vec!["Code".into(), "Account".into(), "Amount".into()],
            rows: vec![
                vec![
                    Cell::Text("4000".into()),
                    Cell::Text("Sales & services".into()),
                    Cell::Money(1_234_567),
                ],
                vec![
                    Cell::Text(String::new()),
                    Cell::Text("Net income".into()),
                    Cell::Money(-5),
                ],
            ],
        }
    }

    #[test]
    fn money_groups_and_signs() {
        assert_eq!(money(1_234_567), "12,345.67");
        assert_eq!(money(-5), "-0.05");
        assert_eq!(money(100_000_000), "1,000,000.00");
        assert_eq!(money(0), "0.00");
    }

    #[test]
    fn crc_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn workbook_is_a_zip_with_escaped_sheets() {
        let b = xlsx(&[table()]);
        assert_eq!(&b[..4], b"PK\x03\x04");
        // End of central directory: four entries plus... five fixed parts + one sheet.
        let eocd = &b[b.len() - 22..];
        assert_eq!(&eocd[..4], &0x0605_4b50u32.to_le_bytes());
        assert_eq!(u16::from_le_bytes([eocd[10], eocd[11]]), 6);
        let text = String::from_utf8_lossy(&b);
        assert!(text.contains("P&amp;L &lt;November&gt;"));
        assert!(text.contains("<v>12345.67</v>"));
        assert!(text.contains("<v>-0.05</v>"));
        // Deterministic.
        assert_eq!(b, xlsx(&[table()]));
    }

    #[test]
    fn pdf_has_a_valid_cross_reference_and_pages() {
        let mut long = table();
        long.rows = (0..120)
            .map(|i| {
                vec![
                    Cell::Text(format!("{i}")),
                    Cell::Text("Café (main)".into()),
                    Cell::Money(i),
                ]
            })
            .collect();
        let b = pdf(&["CPA package".into(), "Company A".into()], &[long]);
        let text = String::from_utf8_lossy(&b);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.ends_with("%%EOF\n"));
        assert!(text.contains("/Count 3"), "120 rows take three pages");
        assert!(text.contains("Caf\\351 \\(main\\)"));
        // startxref points at the xref table.
        let at: usize = text
            .rsplit("startxref\n")
            .next()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(&b[at..at + 4], b"xref");
        // Every object offset points at its "N 0 obj".
        let xref = &text[at..];
        for (n, line) in xref
            .lines()
            .skip(3)
            .take_while(|l| l.ends_with(" n "))
            .enumerate()
        {
            let off: usize = line[..10].parse().unwrap();
            assert!(text[off..].starts_with(&format!("{} 0 obj", n + 1)));
        }
    }
}
