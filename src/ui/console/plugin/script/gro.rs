//! Scans the fixed-width coordinate rows without spending a Starlark tick per field.

type Issue = (usize, &'static str, (usize, usize));
pub(super) type Scan = (usize, usize, Vec<Issue>);

pub(super) fn check(source: &str, limit: usize) -> Scan {
    let mut lines = source.lines().enumerate();
    let mut frames = 0;
    let mut errors = 0;
    let mut issues = Vec::new();
    let mut issue = |row, code, first, end| {
        errors += 1;
        if issues.len() < limit {
            issues.push((row + 1, code, (first, end)));
        }
    };

    'frame: while let Some((title_row, title)) = lines.next() {
        let Some((count_row, count)) = lines.next() else {
            if !title.trim().is_empty() {
                issue(title_row, "missing_count", 0, 0);
            }
            break;
        };
        let count = match count.trim().parse::<usize>() {
            Ok(count) => count,
            Err(_) if title.trim().is_empty() && count.trim().is_empty() => {
                if lines.all(|(_, line)| line.trim().is_empty()) {
                    break;
                }
                issue(count_row, "bad_count", 0, 0);
                break;
            }
            Err(_) => {
                issue(count_row, "bad_count", 0, 0);
                break;
            }
        };
        for _ in 0..count {
            let Some((row, atom)) = lines.next() else {
                issue(count_row, "short_frame", 0, 0);
                break 'frame;
            };
            if let Some((code, first, end)) = atom_error(atom.trim_end()) {
                issue(row, code, first, end);
            }
        }
        let Some((row, cell)) = lines.next() else {
            issue(count_row, "missing_box", 0, 0);
            break;
        };
        let mut count = 0;
        let mut valid = true;
        for field in cell.split_ascii_whitespace() {
            count += 1;
            valid &= real(field);
        }
        if !valid || !matches!(count, 3 | 9) {
            issue(row, "bad_box", 0, 0);
        }
        frames += 1;
    }
    if frames == 0 && errors == 0 {
        errors = 1;
        if limit != 0 {
            issues.push((0, "empty", (0, 0)));
        }
    }
    (frames, errors, issues)
}

fn atom_error(row: &str) -> Option<(&'static str, usize, usize)> {
    if !row.is_ascii() || row.len() < 20 {
        return Some(("short_atom", 0, 0));
    }
    for (start, code) in [(0, "bad_residue"), (15, "bad_serial")] {
        if row[start..start + 5].trim().parse::<i32>().is_err() {
            return Some((code, start + 1, start + 6));
        }
    }
    for (start, code) in [(5, "missing_resname"), (10, "missing_atomname")] {
        if row[start..start + 5].trim().is_empty() {
            return Some((code, start + 1, start + 6));
        }
    }
    let fields = &row[20..];
    // GRO coordinates have n decimals within n + 5 columns. The first
    // decimal point in each coordinate is therefore at offset four.
    let width = fields
        .as_bytes()
        .get(5..)
        .and_then(|rest| rest.iter().position(|&byte| byte == b'.'))
        .and_then(|offset| offset.checked_add(1));
    let Some(width) = width.filter(|width| *width > 5 && fields.as_bytes()[4] == b'.') else {
        return Some(("bad_coordinates", 21, row.len() + 1));
    };
    if fields.len() != 3 * width && fields.len() != 6 * width {
        return Some(("bad_coordinates", 21, row.len() + 1));
    }
    for index in 0..fields.len() / width {
        let start = 20 + index * width;
        let field = &row[start..start + width];
        let velocity = index >= 3;
        let dot = if velocity { 3 } else { 4 };
        if field.as_bytes()[dot] != b'.'
            || !field.as_bytes()[dot + 1..].iter().all(u8::is_ascii_digit)
            || !real(field.trim_start())
        {
            let code = if velocity {
                "bad_velocity"
            } else {
                "bad_coordinates"
            };
            return Some((code, start + 1, start + width + 1));
        }
    }
    None
}

fn real(value: &str) -> bool {
    value.parse::<f64>().is_ok_and(f64::is_finite)
}
