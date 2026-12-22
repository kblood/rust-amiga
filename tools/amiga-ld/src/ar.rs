//! Reader for `ar` archives (.a and .rlib), GNU and BSD long names.

pub fn members(data: &[u8]) -> Result<Vec<(String, &[u8])>, String> {
    if !data.starts_with(b"!<arch>\n") {
        return Err("not an archive".into());
    }
    let mut out = vec![];
    let mut names: &[u8] = &[];
    let mut at = 8;
    while at + 60 <= data.len() {
        let h = &data[at..at + 60];
        let field = |a: usize, b: usize| std::str::from_utf8(&h[a..b]).unwrap_or("").trim();
        let size: usize = field(48, 58).parse().map_err(|_| "damaged archive")?;
        let mut body = data.get(at + 60..at + 60 + size).ok_or("archive is cut off")?;
        at += 60 + size + (size & 1);
        let raw = field(0, 16);
        if raw == "//" {
            names = body;
            continue;
        }
        if raw == "/" || raw == "/SYM64/" || raw.starts_with("__.SYMDEF") {
            continue;
        }
        let name = if let Some(off) = raw.strip_prefix('/').and_then(|n| n.parse::<usize>().ok()) {
            let s = names.get(off..).ok_or("damaged name table")?;
            let end = s.iter().position(|c| matches!(c, b'\n' | 0)).unwrap_or(s.len());
            String::from_utf8_lossy(&s[..end]).trim_end_matches('/').to_string()
        } else if let Some(n) = raw.strip_prefix("#1/").and_then(|n| n.parse::<usize>().ok()) {
            let (n, rest) = body.split_at(n.min(body.len()));
            body = rest;
            String::from_utf8_lossy(n).trim_end_matches('\0').to_string()
        } else {
            raw.trim_end_matches('/').to_string()
        };
        out.push((name, body));
    }
    Ok(out)
}
