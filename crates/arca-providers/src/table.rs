//! Fixed-width console tables.
//!
//! WinGet and Scoop pad cells by terminal display width, so boundaries are
//! computed in display columns and mapped back to character boundaries. CJK
//! text stays aligned and no character is split. Header labels are matched as
//! an ordered subsequence because both tools add optional columns.

use unicode_width::UnicodeWidthChar;

type CellSpan = (usize, Option<usize>);

/// Parses every table whose header contains `expected`, in output order.
pub(crate) fn parse_tables<'a>(text: &'a str, expected: &[&str]) -> Vec<Vec<Vec<&'a str>>> {
    let lines: Vec<&str> = text
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .collect();

    let mut tables = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let Some(columns) = header_spans(lines[index], expected) else {
            index += 1;
            continue;
        };
        index += 1;
        let mut rows = Vec::new();
        while index < lines.len() && !lines[index].trim().is_empty() {
            let line = lines[index];
            index += 1;
            if line.trim_start().starts_with('-') {
                continue;
            }
            let mut cells = Vec::with_capacity(columns.len());
            for (start, end) in &columns {
                let end = end.unwrap_or_else(|| display_width(line));
                cells.push(slice_columns(line, *start, end).trim());
            }
            if cells.iter().any(|cell| !cell.is_empty()) {
                rows.push(cells);
            }
        }
        tables.push(rows);
    }
    tables
}

/// Parses the first table whose header contains `expected`.
pub(crate) fn parse_table<'a>(text: &'a str, expected: &[&str]) -> Option<Vec<Vec<&'a str>>> {
    parse_tables(text, expected).into_iter().next()
}

fn header_spans(line: &str, expected: &[&str]) -> Option<Vec<CellSpan>> {
    let tokens = token_positions(line);
    let mut cursor = 0;
    let mut spans = Vec::with_capacity(expected.len());
    for label in expected {
        let position = tokens[cursor..]
            .iter()
            .position(|(_, token)| token == label)?;
        let token_index = cursor + position;
        let start = display_width(&line[..tokens[token_index].0]);
        // A cell ends where the *next header column* starts, so an extra
        // column (Match, Source) never bleeds into the last requested cell.
        // With no following header, the cell runs to the end of each row.
        let end = tokens
            .get(token_index + 1)
            .map(|(next, _)| display_width(&line[..*next]));
        spans.push((start, end));
        cursor = token_index + 1;
    }
    Some(spans)
}

pub(crate) fn display_width(text: &str) -> usize {
    text.chars()
        .map(|character| UnicodeWidthChar::width(character).unwrap_or(0))
        .sum()
}

/// Returns the text occupying display columns `start..end`.
fn slice_columns(line: &str, start: usize, end: usize) -> &str {
    let mut column = 0;
    let mut begin = None;
    for (index, character) in line.char_indices() {
        if begin.is_none() && column >= start {
            begin = Some(index);
        }
        if column >= end {
            return &line[begin.unwrap_or(index)..index];
        }
        column += UnicodeWidthChar::width(character).unwrap_or(0);
    }
    match begin {
        Some(begin) => &line[begin..],
        None => "",
    }
}

fn token_positions(line: &str) -> Vec<(usize, &str)> {
    let mut tokens = Vec::new();
    let mut start = None;
    for (index, character) in line.char_indices() {
        if character.is_whitespace() {
            if let Some(begin) = start.take() {
                tokens.push((begin, &line[begin..index]));
            }
        } else if start.is_none() {
            start = Some(index);
        }
    }
    if let Some(begin) = start {
        tokens.push((begin, &line[begin..]));
    }
    tokens
}

/// Removes ANSI CSI/OSC sequences so colored console output parses as text.
pub(crate) fn strip_ansi(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '\u{1b}' {
            output.push(character);
            continue;
        }
        match chars.next() {
            // CSI: ESC [ ... final byte in @..~
            Some('[') => {
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            // OSC: ESC ] ... BEL or ST
            Some(']') => {
                while let Some(next) = chars.next() {
                    if next == '\u{7}' {
                        break;
                    }
                    if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            // Single-character escape.
            Some(_) => {}
            None => break,
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multiple_tables_and_skips_separators() {
        let text =
            "Name  Version\n----  -------\na     1.0\n\nName  Version\n----  -------\nb     2.0\n";
        let tables = parse_tables(text, &["Name", "Version"]);
        assert_eq!(tables.len(), 2);
        assert_eq!(tables[0], vec![vec!["a", "1.0"]]);
        assert_eq!(tables[1], vec![vec!["b", "2.0"]]);
    }

    #[test]
    fn strips_color_sequences() {
        assert_eq!(strip_ansi("\u{1b}[32mok\u{1b}[0m plain"), "ok plain");
        assert_eq!(strip_ansi("\u{1b}]0;title\u{7}text"), "text");
    }
}
