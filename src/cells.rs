//! Tables in mail, as rows and columns a spreadsheet takes.

/// The biggest table in a page that holds figures or words in columns. Most tables in mail only hold
/// the design together, so one with others inside it, or with nothing to line up, isn't it.
pub fn biggest(html: &str) -> Option<Vec<Vec<String>>> {
    // Lowercase letters take the same room only in ASCII, which is all a tag's name is.
    let low = html.to_ascii_lowercase();
    let mut best: Option<Vec<Vec<String>>> = None;
    let mut from = 0;
    while let Some(at) = low[from..].find("<table").map(|i| i + from) {
        from = at + 6;
        let Some(end) = low[from..].find("</table").map(|i| i + from) else { break };
        // The innermost ones only.
        if low[from..end].contains("<table") {
            continue;
        }
        let rows = rows(&html[at..end], &low[at..end]);
        if is_columns(&rows) && best.as_ref().is_none_or(|b| rows.len() * rows[0].len() > b.len() * b[0].len()) {
            best = Some(rows);
        }
    }
    best
}

/// Starts of `<name` where the tag is exactly that.
fn starts(low: &str, name: &str) -> Vec<usize> {
    low.match_indices(name).map(|(i, _)| i).filter(|i| low[i + name.len()..].starts_with(|c: char| c == '>' || c.is_ascii_whitespace())).collect()
}

fn rows(html: &str, low: &str) -> Vec<Vec<String>> {
    let trs = starts(low, "<tr");
    let mut out: Vec<Vec<String>> = Vec::new();
    for (i, at) in trs.iter().enumerate() {
        let end = trs.get(i + 1).copied().unwrap_or(low.len());
        let mut cells: Vec<usize> = starts(&low[*at..end], "<td");
        cells.extend(starts(&low[*at..end], "<th"));
        cells.sort_unstable();
        let row = cells.iter().enumerate().map(|(k, c)| {
            let stop = cells.get(k + 1).map_or(end, |n| at + n);
            crate::message::from_html(&html[at + c..stop]).split_whitespace().collect::<Vec<_>>().join(" ")
        }).collect::<Vec<_>>();
        if row.iter().any(|c| !c.is_empty()) {
            out.push(row);
        }
    }
    out
}

/// Whether rows line up as columns with something in them.
fn is_columns(rows: &[Vec<String>]) -> bool {
    let Some(first) = rows.first() else { return false };
    let full = rows.iter().filter(|r| r.len() == first.len() && r.iter().filter(|c| !c.is_empty()).count() >= 2).count();
    rows.len() >= 2 && first.len() >= 2 && full * 3 >= rows.len() * 2 && rows.iter().flatten().all(|c| c.chars().count() < 300)
}

/// Rows with a tab between cells, which is what spreadsheets paste.
pub fn tabbed(rows: &[Vec<String>]) -> String {
    // A cell that starts like a formula would run as one, so it's marked as words.
    let cell = |c: &String| if c.starts_with(['=', '@']) || (c.starts_with(['+', '-']) && c[1..].starts_with(|x: char| !x.is_ascii_digit() && x != '.' && x != '$')) { format!("'{c}") } else { c.clone() };
    rows.iter().map(|r| r.iter().map(cell).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_of_figures_is_found_inside_the_design() {
        let html = "<table><tr><td><table><tr><td>Logo</td></tr></table></td></tr><tr><td><TABLE border=1><thead><tr><th>Item</th><th>Price</th></tr></thead><tr><td>Tea &amp; milk</td><td align=right>$4.50</td></tr><tr><td>=HYPERLINK(1)</td><td>-3</td></tr></TABLE></td></tr></table>";
        let rows = biggest(html).unwrap();
        assert_eq!(rows[1], ["Tea & milk", "$4.50"]);
        assert_eq!(tabbed(&rows), "Item\tPrice\nTea & milk\t$4.50\n'=HYPERLINK(1)\t-3");
    }

    #[test]
    fn a_page_held_together_by_tables_has_none() {
        assert!(biggest("<table><tr><td>Hello there</td></tr><tr><td>Bye</td></tr></table>").is_none());
        assert!(biggest("<table><tr><td>é").is_none());
        assert!(biggest("").is_none());
    }
}
