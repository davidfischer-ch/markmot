//! The columns of a table: one whose aligned rows fit in the line width, no column past
//! `MAX_COLUMN`, has every column padded to its widest cell; any other keeps its rows, its
//! separator padded to the header. A width is the cell's display width, an emoji counting two
//! columns.

use std::collections::HashMap;

use unicode_width::UnicodeWidthStr;

use crate::settings::LineWidth;
use crate::wrap;

/// The width past which a column is not aligned, whatever the line width: one long cell would pad
/// every row of its table to it.
const MAX_COLUMN: usize = 200;
/// The times its length as typed a table takes at most once aligned, `PADDING_ALLOWANCE` bytes
/// aside.
const MAX_PADDING: usize = 4;
/// The bytes a table takes once aligned whatever its length as typed.
const PADDING_ALLOWANCE: usize = 4 << 10;

/// Return the table `rows` formatted within `width`, or the rows trimmed when they do not form one
/// table: a header, a separator and rows of the header's cell count. A table with a row above its
/// last one ending on two spaces, which CommonMark reads as a line break, keeps its rows as
/// written.
pub(crate) fn format(rows: &[&str], width: LineWidth) -> Vec<String> {
    let owned = |rows: &[&str]| rows.iter().map(|row| (*row).to_owned()).collect();
    let (_, above) = rows.split_last().expect("a table opens on a row");
    if above.iter().any(|row| row.ends_with("  ")) {
        return owned(rows);
    }
    let trimmed: Vec<&str> = rows
        .iter()
        .map(|row| row.trim_end_matches(wrap::is_break_space))
        .collect();
    let cells: Vec<Vec<&str>> = trimmed.iter().map(|row| split_cells(row)).collect();
    // CommonMark, which reads no table, reads a code span across a `|` or a line: padding would
    // change its text.
    let crossing = wrap::code_spans(&trimmed.join("\n"))
        .iter()
        .any(|span| span.contains(['|', '\n']));
    // Python-Markdown reads no table whose header and separator disagree on their outer pipes.
    let pipes = |row: &str| (row.trim_start().starts_with('|'), row.ends_with('|'));
    let agreeing = trimmed.len() < 2 || pipes(trimmed[0]) == pipes(trimmed[1]);
    if !is_well_formed(&cells) || crossing || !agreeing {
        return owned(&trimmed);
    }
    let columns = cells[0].len();
    // A separator written `| --- |` keeps its spaces; one written `|---|` fills them with dashes.
    let spaced = trimmed[1].trim_start().starts_with("| ");
    let widths: Vec<usize> = (0..columns)
        .map(|column| {
            cells
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != 1)
                .map(|(_, row)| row[column].width())
                .max()
                .unwrap_or(0)
                .max(if spaced {
                    colons(cells[1][column]) + 1
                } else {
                    1
                })
        })
        .collect();
    let aligned = widths.iter().sum::<usize>() + 3 * columns + 1;
    let typed: usize = rows.iter().map(|row| row.len()).sum();
    if widths.iter().all(|&width| width <= MAX_COLUMN)
        && width.columns().is_none_or(|width| aligned <= width)
        && aligned.saturating_mul(rows.len()) <= MAX_PADDING * typed + PADDING_ALLOWANCE
    {
        return cells
            .iter()
            .enumerate()
            .map(|(index, row)| {
                if index == 1 {
                    separator(row, &widths, spaced)
                } else {
                    let padded = row.iter().zip(&widths).map(|(cell, &width)| {
                        format!(" {cell}{} ", " ".repeat(width - cell.width()))
                    });
                    format!("|{}|", padded.collect::<Vec<_>>().join("|"))
                }
            })
            .collect();
    }
    if pipes(trimmed[0]) == (false, false) {
        // The separator takes outer pipes, which the header has not.
        return owned(&trimmed);
    }
    // Each header cell as written, its padding included, fixes its column's separator.
    let header_widths: Vec<usize> = raw_cells(trimmed[0])
        .iter()
        .map(|cell| cell.width().saturating_sub(2).max(1))
        .collect();
    let mut formatted: Vec<String> = owned(&trimmed);
    formatted[1] = separator(&cells[1], &header_widths, spaced);
    formatted
}

/// Return whether `rows` form one table of two columns or more, which Python-Markdown reads as a
/// table whether or not a row opens on a pipe. A one-column table needs a pipe on every row.
pub(crate) fn is_table(rows: &[&str]) -> bool {
    let cells: Vec<Vec<&str>> = rows.iter().map(|row| split_cells(row)).collect();
    is_well_formed(&cells) && cells[0].len() >= 2
}

/// The pipes that split a row into cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pipes {
    /// All of them, one in a code span included, as GitHub and GitLab read a row.
    All,
    /// Those outside the code spans, as Python-Markdown reads it.
    OutsideCode,
}

/// Return the count of cells of `row`, split at each of `pipes` that is not escaped.
pub(crate) fn cell_count(row: &str, pipes: Pipes) -> usize {
    match pipes {
        Pipes::All => raw_cells(&row.replace('`', "'")).len(),
        Pipes::OutsideCode => raw_cells(row).len(),
    }
}

/// Return whether `cells` form one table: a header, a separator and rows of the header's cell
/// count.
fn is_well_formed(cells: &[Vec<&str>]) -> bool {
    cells.len() >= 2
        && cells.iter().all(|row| row.len() == cells[0].len())
        && cells[1].iter().all(|cell| is_separator_cell(cell))
}

/// Return the separator row: each column's dashes filling its width, and both spaces unless
/// `spaced`, its alignment colons kept.
fn separator(cells: &[&str], widths: &[usize], spaced: bool) -> String {
    let columns = cells.iter().zip(widths).map(|(cell, &width)| {
        let left = cell.starts_with(':');
        let right = cell.len() > 1 && cell.ends_with(':');
        let span = if spaced { width } else { width + 2 };
        let dashes = span.saturating_sub(colons(cell)).max(1);
        let column = format!(
            "{}{}{}",
            if left { ":" } else { "" },
            "-".repeat(dashes),
            if right { ":" } else { "" }
        );
        if spaced {
            format!(" {column} ")
        } else {
            column
        }
    });
    format!("|{}|", columns.collect::<Vec<_>>().join("|"))
}

/// Return the number of alignment colons in the separator cell `cell`.
fn colons(cell: &str) -> usize {
    usize::from(cell.starts_with(':')) + usize::from(cell.len() > 1 && cell.ends_with(':'))
}

/// Return whether `cell` is a cell of a separator row: dashes, with an optional colon at each end.
pub(crate) fn is_separator_cell(cell: &str) -> bool {
    let inner = cell.strip_prefix(':').unwrap_or(cell);
    let inner = inner.strip_suffix(':').unwrap_or(inner);
    !inner.is_empty() && inner.chars().all(|character| character == '-')
}

/// Split a row into its trimmed cells at each `|` neither escaped nor inside a code span.
pub(crate) fn split_cells(row: &str) -> Vec<&str> {
    raw_cells(row)
        .into_iter()
        .map(|cell| cell.trim_matches(wrap::is_break_space))
        .collect()
}

/// Split a row into its cells as written, padding included, at each `|` neither escaped nor inside
/// a code span.
fn raw_cells(row: &str) -> Vec<&str> {
    let row = row.trim_matches(wrap::is_break_space);
    let row = row.strip_prefix('|').unwrap_or(row);
    let escapes = row
        .strip_suffix('|')
        .map(|rest| rest.len() - rest.trim_end_matches('\\').len());
    let row = match escapes {
        Some(count) if count % 2 == 0 => &row[..row.len() - 1],
        _ => row,
    };
    let mut cells = Vec::new();
    let mut from = 0;
    for pipe in cell_pipes(row) {
        cells.push(&row[from..pipe]);
        from = pipe + 1;
    }
    cells.push(&row[from..]);
    cells
}

/// A run of backticks in a table row.
struct Run {
    /// Its first byte, its backslash when one escapes it.
    start: usize,
    /// Its last byte.
    end: usize,
    /// Its count of backticks.
    length: usize,
    /// The backticks a span it opens needs to close.
    opens: usize,
}

/// Return the byte offsets of the pipes that split `row` into cells, as Python-Markdown's tables
/// extension reads them: a backslash escapes a `|`, a backslash or the first backtick of a run, and
/// a pipe between a backtick run and the next run as long as what it opens splits nothing. Inside a
/// code span a backslash escapes nothing; a run with no closing run is a plain character.
fn cell_pipes(row: &str) -> Vec<usize> {
    let bytes = row.as_bytes();
    let mut pipes = Vec::new();
    let mut runs: Vec<Run> = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let start = index;
        let escaped = bytes[index] == b'\\';
        if escaped {
            match bytes.get(index + 1) {
                Some(b'`') => index += 1,
                Some(b'\\' | b'|') => {
                    index += 2;
                    continue;
                }
                _ => {
                    index += 1;
                    continue;
                }
            }
        }
        match bytes[index] {
            b'`' => {
                let length = bytes[index..]
                    .iter()
                    .take_while(|&&byte| byte == b'`')
                    .count();
                index += length;
                runs.push(Run {
                    start,
                    end: index - 1,
                    length,
                    opens: length - usize::from(escaped),
                });
            }
            b'|' => {
                pipes.push(index);
                index += 1;
            }
            _ => index += 1,
        }
    }
    // For each run, the next one as long as what it opens, read from the last run back.
    let mut next_of_length: HashMap<usize, usize> = HashMap::new();
    let mut closings = vec![None; runs.len()];
    for (position, run) in runs.iter().enumerate().rev() {
        closings[position] = next_of_length.get(&run.opens).copied();
        next_of_length.insert(run.length, position);
    }
    let mut spans = Vec::new();
    let mut position = 0;
    while position < runs.len() {
        match closings[position] {
            Some(closing) => {
                spans.push(runs[position].start..=runs[closing].end);
                position = closing + 1;
            }
            None => position += 1,
        }
    }
    // The spans are in order and apart: a pipe is in the last one opening before it, or in none.
    pipes.retain(|pipe| {
        let opened = spans.partition_point(|span| span.start() < pipe);
        !spans[..opened]
            .last()
            .is_some_and(|span| span.contains(pipe))
    });
    pipes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_aligned_only_up_to_a_few_times_its_length() {
        let table = |rows: usize| {
            let mut table = vec![
                "| a |",
                "|---|",
                "| a long cell, the one that sets the width |",
            ];
            table.extend(vec!["| b |"; rows]);
            table
        };
        let length = |rows: &[String]| rows.iter().map(String::len).sum::<usize>();
        let few = format(&table(50), LineWidth::OFF);
        assert!(few.iter().all(|row| row.len() == few[0].len()));
        let many = table(5_000);
        let formatted = format(&many, LineWidth::OFF);
        assert_eq!(
            length(&formatted),
            many.iter().map(|row| row.len()).sum::<usize>()
        );
    }

    #[test]
    fn a_pipe_in_a_code_span_or_escaped_splits_nothing() {
        let row = r"| `a|b` | c\|d |";
        assert_eq!(split_cells(row), ["`a|b`", r"c\|d"]);
        assert_eq!(cell_count(row, Pipes::OutsideCode), 2);
        assert_eq!(cell_count(row, Pipes::All), 3);
    }
}
