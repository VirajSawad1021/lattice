//! The cells selected in a sheet in front, with their values.
//!
//! The sheet's page reports its selection (`activeSheetId`, `activeRange`,
//! `activeCell` in its view state) as the writer moves, and the window keeps
//! the document's text; this reads the values of the selected range from that
//! text, the way the page's own file holds them
//! (`{ "format": "lattice-spreadsheet", "workbook": { "sheets": … } }`).

use serde_json::{Map, Value, json};

/// The most cells one answer carries. A column selected whole is a million
/// rows; the agent reads the file itself for the rest.
const MAX_CELLS: usize = 400;

/// A cell reference as the sheet writes it (`B2`), zero-based.
fn cell(reference: &str) -> Option<(usize, usize)> {
    let reference = reference.trim().replace('$', "");
    let split = reference.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = reference.split_at(split);
    if letters.is_empty() || !letters.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let column = letters.to_ascii_uppercase().bytes().try_fold(0usize, |total, letter| {
        total.checked_mul(26)?.checked_add(usize::from(letter - b'A') + 1)
    })? - 1;
    let row = digits.parse::<usize>().ok()?.checked_sub(1)?;
    Some((row, column))
}

/// The label a zero-based cell goes by (`B2`).
fn label(row: usize, column: usize) -> String {
    let mut letters = Vec::new();
    let mut number = column + 1;
    while number > 0 {
        number -= 1;
        letters.push(b'A' + (number % 26) as u8);
        number /= 26;
    }
    letters.reverse();
    format!("{}{}", String::from_utf8_lossy(&letters), row + 1)
}

/// A selected range as `(first, last)` cells, in order.
fn range(reference: &str) -> Option<((usize, usize), (usize, usize))> {
    let (from, to) = reference.split_once(':').unwrap_or((reference, reference));
    let (from, to) = (cell(from)?, cell(to)?);
    Some(((from.0.min(to.0), from.1.min(to.1)), (from.0.max(to.0), from.1.max(to.1))))
}

/// What is selected in the sheet whose file text is `source`, from the page's
/// last `view` state. `None` when the page has reported no selection or the
/// text is not a sheet.
pub fn selection(source: &str, view: &Value) -> Option<Value> {
    let active = view.get("activeSheetId")?.as_str()?;
    let reference = view
        .get("activeRange")
        .and_then(Value::as_str)
        .or_else(|| view.get("activeCell").and_then(Value::as_str))?;
    let ((top, left), (bottom, right)) = range(reference)?;
    let file: Value = serde_json::from_str(source).ok()?;
    let sheet = file.get("workbook")?.get("sheets")?.get(active)?;
    let cells = sheet.get("cellData");
    let at = |row: usize, column: usize| {
        cells
            .and_then(|cells| cells.get(row.to_string()))
            .and_then(|row| row.get(column.to_string()))
    };
    let width = right - left + 1;
    let height = bottom - top + 1;
    let shown_rows = (MAX_CELLS / width).clamp(1, height);
    let mut values = Vec::new();
    let mut formulas = Map::new();
    for row in top..top + shown_rows {
        values.push(
            (left..=right)
                .map(|column| {
                    let data = at(row, column);
                    if let Some(formula) = data
                        .and_then(|data| data.get("f"))
                        .and_then(Value::as_str)
                        .filter(|formula| !formula.is_empty())
                    {
                        formulas.insert(label(row, column), json!(formula));
                    }
                    data.and_then(|data| data.get("v")).cloned().unwrap_or(Value::Null)
                })
                .collect::<Vec<_>>(),
        );
    }
    Some(json!({
        "sheet": sheet.get("name").cloned().unwrap_or(Value::Null),
        "activeCell": view.get("activeCell").cloned().unwrap_or(Value::Null),
        "range": format!("{}:{}", label(top, left), label(bottom, right)),
        "values": values,
        "formulas": formulas,
        "truncated": shown_rows < height,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The file's shape is the sheet page's own (`spreadsheet-yjs.ts`), and
    // its view state is `workbookViewState` in `spreadsheet-editor.tsx`.
    fn file() -> String {
        json!({
            "format": "lattice-spreadsheet",
            "version": 1,
            "workbook": {
                "sheetOrder": ["s1"],
                "sheets": { "s1": {
                    "name": "Budget",
                    "cellData": {
                        "0": { "0": { "v": "Item" }, "1": { "v": "Cost" } },
                        "1": { "0": { "v": "Paper" }, "1": { "v": 12, "f": "=6*2" } },
                        "2": { "0": { "v": "Ink" }, "1": { "v": 3.5 } },
                    },
                } },
            },
        })
        .to_string()
    }

    #[test]
    fn the_selected_cells_are_read_with_their_values_and_formulas() {
        let view = json!({ "activeSheetId": "s1", "activeRange": "A2:B3", "activeCell": "A2" });
        let selected = selection(&file(), &view).unwrap();
        assert_eq!(selected["sheet"], "Budget");
        assert_eq!(selected["range"], "A2:B3");
        assert_eq!(selected["activeCell"], "A2");
        assert_eq!(selected["values"], json!([["Paper", 12], ["Ink", 3.5]]));
        assert_eq!(selected["formulas"], json!({ "B2": "=6*2" }));
        assert_eq!(selected["truncated"], false);
    }

    #[test]
    fn an_empty_cell_is_null_and_a_reversed_range_is_put_in_order() {
        let view = json!({ "activeSheetId": "s1", "activeRange": "C4:B3" });
        let selected = selection(&file(), &view).unwrap();
        assert_eq!(selected["range"], "B3:C4");
        assert_eq!(selected["values"], json!([[3.5, null], [null, null]]));
    }

    #[test]
    fn a_whole_column_is_cut_to_what_one_answer_carries() {
        let view = json!({ "activeSheetId": "s1", "activeRange": "A1:A1048576" });
        let selected = selection(&file(), &view).unwrap();
        assert_eq!(selected["values"].as_array().unwrap().len(), MAX_CELLS);
        assert_eq!(selected["truncated"], true);
    }

    #[test]
    fn no_selection_or_no_sheet_is_nothing() {
        assert!(selection(&file(), &json!({})).is_none());
        assert!(
            selection(&file(), &json!({ "activeSheetId": "gone", "activeCell": "A1" })).is_none()
        );
        assert!(
            selection("not json", &json!({ "activeSheetId": "s1", "activeCell": "A1" })).is_none()
        );
        assert!(
            selection(&file(), &json!({ "activeSheetId": "s1", "activeCell": "??" })).is_none()
        );
    }

    #[test]
    fn columns_past_z_are_lettered_as_the_sheet_does() {
        assert_eq!(cell("AA10"), Some((9, 26)));
        assert_eq!(label(9, 26), "AA10");
        assert_eq!(label(0, 701), "ZZ1");
        assert_eq!(cell("$B$2"), Some((1, 1)));
    }
}
