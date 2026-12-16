//! Small markdown parser for the agent transcript: turns one message into lines of
//! styled characters. Every displayed character keeps its index in the source text,
//! so selection / copy / hit-testing can stay in source coordinates while showing
//! rendered text (markers are not displayed and not copied).

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RunKind {
    Text,
    Bold,
    Italic,
    BoldItalic,
    Code,
    CodeBlock,
    H1,
    H2,
    H3,
    Quote,
    Link,
    Bullet,
    Small,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Normal,
    CodeBlock,
    Quote,
    Rule,
}

#[derive(Clone, Copy)]
pub struct SChar {
    pub ch: char,
    pub raw: usize, // char index in the block's source text
    pub kind: RunKind,
}

#[derive(Clone)]
pub struct MdLine {
    pub chars: Vec<SChar>,
    pub kind: LineKind,
    pub src_pos: usize, // raw index of the line start, used for empty lines
}

#[derive(Clone, Copy)]
struct InlineCtx {
    bold: bool,
    italic: bool,
    link: bool,
    heading: u8,
    quote: bool,
}

fn kind_of(ctx: &InlineCtx) -> RunKind {
    if ctx.heading > 0 {
        return if ctx.heading == 1 { RunKind::H1 } else if ctx.heading == 2 { RunKind::H2 } else { RunKind::H3 };
    }
    if ctx.quote { return RunKind::Quote; }
    if ctx.link { return RunKind::Link; }
    if ctx.bold && ctx.italic { return RunKind::BoldItalic; }
    if ctx.bold { return RunKind::Bold; }
    if ctx.italic { return RunKind::Italic; }
    RunKind::Text
}

fn parse_inline(chars: &[char], start: usize, end: usize, ctx: InlineCtx, out: &mut Vec<SChar>) {
    let mut i = start;
    while i < end {
        let c = chars[i];
        if c == '`' {
            if let Some(j) = (i + 1..end).find(|&k| chars[k] == '`') {
                for k in i + 1..j {
                    out.push(SChar { ch: chars[k], raw: k, kind: RunKind::Code });
                }
                i = j + 1;
                continue;
            }
        }
        if c == '*' || c == '_' {
            let marker = c;
            let mut mlen = 1usize;
            while mlen < 3 && i + mlen < end && chars[i + mlen] == marker { mlen += 1; }
            let prev_word = i > start && chars[i - 1].is_alphanumeric();
            let next_word = i + mlen < end && chars[i + mlen].is_alphanumeric();
            if marker == '_' && mlen == 1 && (prev_word || next_word) {
                out.push(SChar { ch: c, raw: i, kind: kind_of(&ctx) });
                i += 1;
                continue;
            }
            let mut close = None;
            let mut k = i + mlen;
            while k + mlen <= end {
                if chars[k..k + mlen].iter().all(|&x| x == marker) {
                    let before_ok = k == 0 || chars[k - 1] != marker;
                    let after_ok = k + mlen >= end || chars[k + mlen] != marker;
                    if before_ok && after_ok { close = Some(k); break; }
                }
                k += 1;
            }
            if let Some(cl) = close {
                let mut inner = ctx;
                match mlen {
                    1 => inner.italic = !inner.italic,
                    2 => inner.bold = !inner.bold,
                    _ => { inner.bold = !inner.bold; inner.italic = !inner.italic; }
                }
                parse_inline(chars, i + mlen, cl, inner, out);
                i = cl + mlen;
                continue;
            }
            for _ in 0..mlen {
                out.push(SChar { ch: marker, raw: i, kind: kind_of(&ctx) });
                i += 1;
            }
            continue;
        }
        if c == '[' {
            if let Some(rb) = (i + 1..end).find(|&k| chars[k] == ']') {
                if rb + 1 < end && chars[rb + 1] == '(' {
                    if let Some(rp) = (rb + 2..end).find(|&k| chars[k] == ')') {
                        let mut inner = ctx;
                        inner.link = true;
                        parse_inline(chars, i + 1, rb, inner, out);
                        i = rp + 1;
                        continue;
                    }
                }
            }
        }
        if c == '\\' && i + 1 < end && !chars[i + 1].is_alphanumeric() && chars[i + 1] != ' ' {
            out.push(SChar { ch: chars[i + 1], raw: i + 1, kind: kind_of(&ctx) });
            i += 2;
            continue;
        }
        out.push(SChar { ch: c, raw: i, kind: kind_of(&ctx) });
        i += 1;
    }
}

fn split_lines(chars: &[char]) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    let mut pos = 0usize;
    while pos <= chars.len() {
        if pos == chars.len() {
            if lines.is_empty() { lines.push((pos, pos)); }
            break;
        }
        let start = pos;
        let mut end = pos;
        while end < chars.len() && chars[end] != '\n' { end += 1; }
        let mut e = end;
        if e > start && chars[e - 1] == '\r' { e -= 1; }
        lines.push((start, e));
        if end >= chars.len() { break; }
        pos = end + 1;
    }
    lines
}

pub fn parse_markdown(text: &str) -> Vec<MdLine> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<MdLine> = Vec::new();
    let mut fence: Option<char> = None;
    for (line_start, end) in split_lines(&chars) {
        let mut ts = line_start;
        while ts < end && (chars[ts] == ' ' || chars[ts] == '\t') { ts += 1; }
        let is_fence = ts + 3 <= end
            && (chars[ts] == '`' || chars[ts] == '~')
            && (ts..ts + 3).all(|k| chars[k] == chars[ts]);
        if let Some(f) = fence {
            if is_fence && chars[ts] == f {
                fence = None;
            } else {
                let row = (line_start..end).map(|k| SChar { ch: chars[k], raw: k, kind: RunKind::CodeBlock }).collect();
                out.push(MdLine { chars: row, kind: LineKind::CodeBlock, src_pos: line_start });
            }
            continue;
        }
        if is_fence {
            fence = Some(chars[ts]);
            continue;
        }
        // horizontal rule: --- / *** / ___ (3+, spaces allowed)
        let is_rule = end.saturating_sub(ts) >= 3 && {
            let first = chars[ts];
            (first == '-' || first == '*' || first == '_')
                && (ts..end).all(|k| chars[k] == first || chars[k] == ' ')
        };
        if is_rule {
            out.push(MdLine { chars: Vec::new(), kind: LineKind::Rule, src_pos: line_start });
            continue;
        }
        // heading
        let mut hashes = 0usize;
        while ts + hashes < end && chars[ts + hashes] == '#' && hashes < 6 { hashes += 1; }
        if hashes >= 1 && (ts + hashes == end || chars[ts + hashes] == ' ') {
            let mut cs = ts + hashes;
            while cs < end && chars[cs] == ' ' { cs += 1; }
            let ctx = InlineCtx { bold: false, italic: false, link: false, heading: hashes as u8, quote: false };
            let mut row = Vec::new();
            parse_inline(&chars, cs, end, ctx, &mut row);
            out.push(MdLine { chars: row, kind: LineKind::Normal, src_pos: cs });
            continue;
        }
        // blockquote
        if ts < end && chars[ts] == '>' {
            let mut cs = ts + 1;
            if cs < end && chars[cs] == ' ' { cs += 1; }
            let ctx = InlineCtx { bold: false, italic: false, link: false, heading: 0, quote: true };
            let mut row = Vec::new();
            parse_inline(&chars, cs, end, ctx, &mut row);
            out.push(MdLine { chars: row, kind: LineKind::Quote, src_pos: cs });
            continue;
        }
        // lists
        let normal_ctx = InlineCtx { bold: false, italic: false, link: false, heading: 0, quote: false };
        if ts + 1 < end && matches!(chars[ts], '-' | '*' | '+') && chars[ts + 1] == ' ' {
            let mut row = Vec::new();
            for k in line_start..ts { row.push(SChar { ch: chars[k], raw: k, kind: RunKind::Bullet }); }
            row.push(SChar { ch: '•', raw: ts, kind: RunKind::Bullet });
            row.push(SChar { ch: ' ', raw: ts + 1, kind: RunKind::Bullet });
            parse_inline(&chars, ts + 2, end, normal_ctx, &mut row);
            out.push(MdLine { chars: row, kind: LineKind::Normal, src_pos: line_start });
            continue;
        }
        let mut d = ts;
        while d < end && chars[d].is_ascii_digit() { d += 1; }
        if d > ts && d + 1 < end && chars[d] == '.' && chars[d + 1] == ' ' {
            let mut row = Vec::new();
            for k in line_start..ts { row.push(SChar { ch: chars[k], raw: k, kind: RunKind::Bullet }); }
            for k in ts..=d { row.push(SChar { ch: chars[k], raw: k, kind: RunKind::Bullet }); }
            row.push(SChar { ch: ' ', raw: d + 1, kind: RunKind::Bullet });
            parse_inline(&chars, d + 2, end, normal_ctx, &mut row);
            out.push(MdLine { chars: row, kind: LineKind::Normal, src_pos: line_start });
            continue;
        }
        // ordinary paragraph line
        let mut row = Vec::new();
        parse_inline(&chars, line_start, end, normal_ctx, &mut row);
        out.push(MdLine { chars: row, kind: LineKind::Normal, src_pos: line_start });
    }
    if out.is_empty() {
        out.push(MdLine { chars: Vec::new(), kind: LineKind::Normal, src_pos: 0 });
    }
    out
}

// plain text (tool output etc.): one char per source char, no markdown interpretation
pub fn parse_plain(text: &str, kind: RunKind, line_kind: LineKind) -> Vec<MdLine> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    for (start, end) in split_lines(&chars) {
        let row = (start..end).map(|k| SChar { ch: chars[k], raw: k, kind }).collect();
        out.push(MdLine { chars: row, kind: line_kind, src_pos: start });
    }
    if out.is_empty() {
        out.push(MdLine { chars: Vec::new(), kind: line_kind, src_pos: 0 });
    }
    out
}
