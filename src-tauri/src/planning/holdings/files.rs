//! Turns the file formats issuers use into plain tables of text.
//!
//! Files come from anywhere, and a few kilobytes can claim to hold gigabytes. So everything is counted while it is read.

use std::io::{
    self,
    Cursor,
    Read as _,
};

use calamine::{
    Data,
    DataRef,
    Reader as _,
    Xlsx,
};
use quick_xml::{
    events::{
        BytesStart,
        Event,
    },
    Reader,
};
use zip::ZipArchive;

use crate::planning::store::{
    text,
    Result,
};

/// Bytes of a file. The list of a fund with 17,000 bonds has about 25 MB in the XML format of iShares.
pub const MAX_FILE: usize = 50_000_000;
/// Bytes of an XLSX file, which is a zip archive, when unpacked
const MAX_UNPACKED: u64 = 100_000_000;
/// Bytes of all cells in memory
const MAX_TABLES: usize = 100_000_000;
/// Cells further to the right are left out: they are strays, and the rows would have to be filled up to them
const MAX_COLUMNS: usize = 200;
/// A file may name the same sheet any number of times
const MAX_SHEETS: usize = 50;

#[derive(Debug, Default)]
pub struct Table {
    /// Name of the sheet
    pub name: String,
    /// Without empty rows, and without empty cells at the end
    pub rows: Vec<Vec<String>>,
}

pub fn read(path: &str) -> Result<Vec<u8>> {
    let failed = |error: io::Error| format!("{path}: {error}");
    let file = std::fs::metadata(path).map_err(failed)?;
    if !file.is_file() {
        return Err(format!("{path} is not a file"));
    }
    if file.len() > MAX_FILE as u64 {
        return Err(too_large());
    }
    std::fs::read(path).map_err(failed)
}

fn too_large() -> String {
    "the file is too large".to_string()
}

/// Every table the file may hold. Only the content counts, because names lie: iShares calls its XML files ".xls".
pub fn tables(content: &[u8]) -> Result<Vec<Table>> {
    if content.len() > MAX_FILE {
        return Err(too_large());
    }
    let mut tables = Tables::default();
    if content.starts_with(b"PK") {
        workbook(content, &mut tables)?;
        return Ok(tables.all);
    }
    if content.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        return Err("this is an old or a password-protected Excel file, open it and save it as .xlsx without a password"
            .to_string());
    }
    let content = decode(content);
    if !content.trim_start().starts_with('<') {
        // the header will tell which separator is the right one
        for separator in [b',', b';', b'\t'] {
            separated(&content, separator, &mut tables)?;
        }
    } else if content.contains("urn:schemas-microsoft-com:office:spreadsheet") {
        xml_workbook(&content, &mut tables)?;
    } else {
        return Err("this is a web page, not a file with holdings".to_string());
    }
    Ok(tables.all)
}

/// Tables while they are filled, within `MAX_TABLES`.
#[derive(Default)]
struct Tables {
    all: Vec<Table>,
    size: usize,
}

impl Tables {
    fn add(&mut self, name: String) {
        self.all.push(Table { name, rows: Vec::new() });
    }

    fn add_row(&mut self) -> Result<()> {
        if let Some(table) = self.all.last_mut() {
            if table.rows.last().is_none_or(|row| !row.is_empty()) {
                table.rows.push(Vec::new());
            }
        }
        self.count(size_of::<Vec<String>>())
    }

    /// Put a text into a column of the current row, counted from 0.
    fn set(&mut self, column: usize, text: &str) -> Result<()> {
        let text = clean(text);
        let Some(row) = self.all.last_mut().and_then(|table| table.rows.last_mut()) else { return Ok(()) };
        let mut size = size_of::<String>();
        if !text.is_empty() && column < MAX_COLUMNS {
            size *= (column + 1).saturating_sub(row.len()).max(1);
            size += text.len();
            row.resize(row.len().max(column + 1), String::new());
            row[column] = text;
        }
        self.count(size)
    }

    fn count(&mut self, size: usize) -> Result<()> {
        self.size += size;
        if self.size > MAX_TABLES {
            return Err("the file has too many cells to be a list of holdings".to_string());
        }
        Ok(())
    }
}

fn clean(cell: &str) -> String {
    cell.replace(['\u{a0}', '\u{202f}'], " ").trim().to_string()
}

/// Text in the encodings that banks and fund companies use.
pub fn decode(content: &[u8]) -> String {
    let utf16 = |unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = content[2..].chunks_exact(2).map(|pair| unit([pair[0], pair[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match content {
        [0xff, 0xfe, ..] => utf16(u16::from_le_bytes),
        [0xfe, 0xff, ..] => utf16(u16::from_be_bytes),
        _ => match std::str::from_utf8(content) {
            Ok(content) => content.trim_start_matches('\u{feff}').to_string(),
            // Latin-1: every byte is the character of the same number
            Err(_) => content.iter().map(|byte| char::from(*byte)).collect(),
        },
    }
}

fn separated(content: &str, separator: u8, tables: &mut Tables) -> Result<()> {
    tables.add(String::new());
    let mut lines = csv::ReaderBuilder::new()
        .delimiter(separator)
        .has_headers(false)
        .flexible(true)
        .from_reader(content.as_bytes())
        .into_records();
    while let Some(Ok(line)) = lines.next() {
        tables.add_row()?;
        for (column, cell) in line.iter().enumerate() {
            tables.set(column, cell)?;
        }
    }
    Ok(())
}

/// XLSX
fn workbook(content: &[u8], tables: &mut Tables) -> Result<()> {
    check_unpacked_size(content)?;
    let mut workbook = Xlsx::new(Cursor::new(content)).map_err(text)?;
    for name in workbook.sheet_names().into_iter().take(MAX_SHEETS) {
        // a diagram can be a sheet as well, but has no cells
        let Ok(mut cells) = workbook.worksheet_cells_reader(&name) else { continue };
        tables.add(name);
        let mut current = None;
        while let Some(cell) = cells.next_cell().map_err(text)? {
            let (row, column) = cell.get_position();
            if current != Some(row) {
                tables.add_row()?;
                current = Some(row);
            }
            let value = match cell.get_value() {
                DataRef::SharedString(text) => text.to_string(),
                DataRef::DateTime(date) => date.as_datetime().map(|date| date.date().to_string()).unwrap_or_default(),
                other => Data::from(other.clone()).to_string(),
            };
            tables.set(column as usize, &value)?;
        }
    }
    Ok(())
}

/// Unpacks everything once without keeping it, because what an archive says about its size may be wrong.
fn check_unpacked_size(content: &[u8]) -> Result<()> {
    let mut archive = ZipArchive::new(Cursor::new(content)).map_err(text)?;
    let mut left = MAX_UNPACKED;
    for index in 0..archive.len() {
        let part = archive.by_index(index).map_err(text)?;
        let size = io::copy(&mut part.take(left + 1), &mut io::sink()).map_err(text)?;
        left = left.checked_sub(size).ok_or_else(too_large)?;
    }
    Ok(())
}

/// SpreadsheetML 2003.
fn xml_workbook(content: &str, tables: &mut Tables) -> Result<()> {
    let mut reader = Reader::from_str(content);
    reader.config_mut().allow_dangling_amp = true; // iShares does not escape "S&P"
    reader.config_mut().expand_empty_elements = true;

    let mut value = None;
    // the number of the current cell, from 1
    let mut column = 0_usize;
    loop {
        match reader.read_event().map_err(text)? {
            Event::Start(tag) => match tag.local_name().as_ref() {
                "Worksheet" => tables.add(attribute(&tag, "Name").unwrap_or_default()),
                "Row" => {
                    tables.add_row()?;
                    column = 0;
                }
                "Cell" => {
                    // empty cells may be left out, then the next one says where it belongs
                    let index = attribute(&tag, "Index").and_then(|index| index.parse().ok()).unwrap_or(0);
                    column = index.max(column.saturating_add(1));
                }
                "Data" => value = Some(String::new()),
                _ => {}
            },
            Event::End(tag) if tag.local_name().as_ref() == "Data" => {
                if let Some(value) = value.take() {
                    tables.set(column.saturating_sub(1), &value)?;
                }
            }
            Event::Text(part) => {
                if let Some(value) = &mut value {
                    value.push_str(&part);
                }
            }
            Event::GeneralRef(reference) => {
                if let Some(value) = &mut value {
                    match reference.resolve_char_ref().map_err(text)? {
                        Some(character) => value.push(character),
                        None => value.push_str(quick_xml::escape::resolve_xml_entity(&reference).unwrap_or_default()),
                    }
                }
            }
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

fn attribute(tag: &BytesStart, name: &str) -> Option<String> {
    let found = tag.attributes().flatten().find(|attribute| attribute.key.local_name().as_ref() == name)?;
    Some(found.value.to_string())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use rstest::rstest;
    use zip::{
        write::SimpleFileOptions,
        ZipWriter,
    };

    use super::*;

    /// A workbook with one sheet and one shared text.
    fn xlsx(sheet: &str, shared: &str) -> Vec<u8> {
        const OFFICE: &str = "http://schemas.openxmlformats.org";
        let relation = |kind: &str, target: &str| {
            format!(
                r#"<Relationships xmlns="{OFFICE}/package/2006/relationships"><Relationship Id="a" Type="{OFFICE}/officeDocument/2006/relationships/{kind}" Target="{target}"/></Relationships>"#
            )
        };
        let workbook = format!(
            r#"<workbook xmlns="{OFFICE}/spreadsheetml/2006/main" xmlns:r="{OFFICE}/officeDocument/2006/relationships"><sheets><sheet name="Holdings" sheetId="1" r:id="a"/></sheets></workbook>"#
        );
        let sheet = format!(
            r#"<worksheet xmlns="{OFFICE}/spreadsheetml/2006/main"><sheetData>{sheet}</sheetData></worksheet>"#
        );
        let shared = format!(r#"<sst xmlns="{OFFICE}/spreadsheetml/2006/main"><si><t>{shared}</t></si></sst>"#);
        let mut file = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in [
            ("_rels/.rels", relation("officeDocument", "xl/workbook.xml")),
            ("xl/_rels/workbook.xml.rels", relation("worksheet", "worksheets/1.xml")),
            ("xl/workbook.xml", workbook),
            ("xl/sharedStrings.xml", shared),
            ("xl/worksheets/1.xml", sheet),
        ] {
            file.start_file(name, SimpleFileOptions::default()).unwrap();
            file.write_all(content.as_bytes()).unwrap();
        }
        file.finish().unwrap().into_inner()
    }

    fn cell(position: &str, text: &str) -> String {
        format!(r#"<c r="{position}" t="inlineStr"><is><t>{text}</t></is></c>"#)
    }

    /// Memory the tables take
    fn cells(tables: &[Table]) -> usize {
        tables.iter().flat_map(|table| &table.rows).map(|row| row.len() + 1).sum()
    }

    #[test]
    fn a_cell_far_away_costs_nothing() {
        let sheet = format!(
            "<row r=\"2\">{}{}</row><row r=\"1048576\">{}</row>",
            cell("B2", "Name"),
            cell("XFD2", "stray"),
            cell("XFD1048576", "stray"),
        );
        let tables = tables(&xlsx(&sheet, "")).unwrap();
        assert_eq!(tables[0].name, "Holdings");
        assert_eq!(tables[0].rows[0], ["", "Name"]);
        assert!(cells(&tables) < 1_000, "{}", cells(&tables));
    }

    #[test]
    fn a_jump_in_an_xml_workbook_costs_nothing() {
        let row = r#"<Row><Cell ss:Index="2"><Data>Name</Data></Cell><Cell ss:Index="4294967295"><Data>stray</Data></Cell></Row>"#;
        let content = format!(
            r#"<Workbook xmlns:ss="urn:schemas-microsoft-com:office:spreadsheet"><Worksheet ss:Name="A">{}</Worksheet></Workbook>"#,
            row.repeat(100)
        );
        let tables = tables(content.as_bytes()).unwrap();
        assert_eq!(tables[0].rows[99], ["", "Name"]);
        assert!(cells(&tables) < 1_000, "{}", cells(&tables));
    }

    #[test]
    fn a_file_that_unpacks_to_gigabytes_is_refused() {
        let mut content = xlsx(&" ".repeat(MAX_UNPACKED as usize), "");
        assert!(content.len() < 1_000_000);
        assert!(tables(&content).unwrap_err().contains("too large"));

        // also if the archive claims to be small
        let size = ZipArchive::new(Cursor::new(&content)).unwrap().by_name("xl/worksheets/1.xml").unwrap().size();
        let claims = (size as u32).to_le_bytes();
        while let Some(at) = content.windows(4).position(|bytes| bytes == claims) {
            content[at..at + 4].copy_from_slice(&1_000_u32.to_le_bytes());
        }
        assert!(tables(&content).is_err());
    }

    #[rstest]
    // the same long text in many cells: small in the file, large in memory
    #[case::xlsx(xlsx(
        &format!("<row r=\"1\">{}</row>", "<c r=\"A1\" t=\"s\"><v>0</v></c>".repeat(MAX_TABLES / 10_000)),
        &"x".repeat(10_000)
    ))]
    #[case::xml(format!(
        "<Workbook xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\"><Worksheet>{}</Worksheet></Workbook>",
        "<Row><Cell ss:Index=\"200\"><Data>1</Data></Cell></Row>".repeat(MAX_TABLES / 200 / 24)
    ).into_bytes())]
    #[case::csv(",,,,,,,,,1\n".repeat(MAX_TABLES / 200).into_bytes())]
    fn more_cells_than_any_list_of_holdings_has_are_refused(#[case] content: Vec<u8>) {
        assert!(content.len() < MAX_FILE);
        let error = tables(&content).unwrap_err();
        assert!(error.contains("too many cells"), "{error}");
    }

    #[test]
    fn says_what_to_do_with_an_old_excel_file() {
        let error = tables(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]).unwrap_err();
        assert!(error.contains("save it as .xlsx"), "{error}");
    }
}
