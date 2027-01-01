use dioxus::prelude::*;

#[derive(Clone, Debug, PartialEq)]
enum Block {
    Heading { level: u8, text: String },
    Code { lang: String, code: String },
    Quote(String),
    ListItem { ordered: bool, text: String },
    Paragraph(String),
}

fn parse_blocks(input: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lines = input.lines().peekable();
    let mut paragraph = Vec::new();

    let flush = |para: &mut Vec<&str>, out: &mut Vec<Block>| {
        if !para.is_empty() {
            out.push(Block::Paragraph(para.join(" ")));
            para.clear();
        }
    };

    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("```") {
            flush(&mut paragraph, &mut blocks);
            let lang = rest.trim().to_owned();
            let mut code_lines = Vec::new();
            for next in lines.by_ref() {
                if next.trim().starts_with("```") {
                    break;
                }
                code_lines.push(next);
            }
            blocks.push(Block::Code {
                lang,
                code: code_lines.join("\n"),
            });
            continue;
        }
        if trimmed.is_empty() {
            flush(&mut paragraph, &mut blocks);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Heading {
                level: 3,
                text: rest.to_owned(),
            });
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Heading {
                level: 2,
                text: rest.to_owned(),
            });
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Heading {
                level: 1,
                text: rest.to_owned(),
            });
        } else if let Some(rest) = trimmed.strip_prefix("> ") {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Quote(rest.to_owned()));
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::ListItem {
                ordered: false,
                text: rest.to_owned(),
            });
        } else if let Some((prefix, rest)) = trimmed.split_once(". ") {
            if !prefix.is_empty() && prefix.chars().all(|c| c.is_ascii_digit()) {
                flush(&mut paragraph, &mut blocks);
                blocks.push(Block::ListItem {
                    ordered: true,
                    text: rest.to_owned(),
                });
            } else {
                paragraph.push(trimmed);
            }
        } else {
            paragraph.push(trimmed);
        }
    }
    flush(&mut paragraph, &mut blocks);
    blocks
}

#[derive(Clone, Debug, PartialEq)]
enum Inline {
    Text(String),
    Code(String),
    Bold(String),
    Italic(String),
}

fn parse_inline(text: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut plain = String::new();

    let flush_plain = |buf: &mut String, out: &mut Vec<Inline>| {
        if !buf.is_empty() {
            out.push(Inline::Text(std::mem::take(buf)));
        }
    };

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                flush_plain(&mut plain, &mut out);
                out.push(Inline::Code(after[..end].to_owned()));
                rest = &after[end + 1..];
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = after.find("**") {
                flush_plain(&mut plain, &mut out);
                out.push(Inline::Bold(after[..end].to_owned()));
                rest = &after[end + 2..];
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix('*') {
            if let Some(end) = after.find('*') {
                flush_plain(&mut plain, &mut out);
                out.push(Inline::Italic(after[..end].to_owned()));
                rest = &after[end + 1..];
                continue;
            }
        }
        let mut chars = rest.chars();
        if let Some(ch) = chars.next() {
            plain.push(ch);
            rest = chars.as_str();
        }
    }
    flush_plain(&mut plain, &mut out);
    out
}

#[derive(Clone, Copy, PartialEq)]
enum TokenKind {
    Plain,
    Keyword,
    String,
    Comment,
    Number,
}

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "fn" | "let"
            | "mut"
            | "pub"
            | "struct"
            | "enum"
            | "impl"
            | "match"
            | "if"
            | "else"
            | "for"
            | "while"
            | "loop"
            | "return"
            | "use"
            | "mod"
            | "async"
            | "await"
            | "const"
            | "static"
            | "true"
            | "false"
            | "None"
            | "Some"
            | "Ok"
            | "Err"
            | "SELECT"
            | "FROM"
            | "WHERE"
            | "INSERT"
            | "UPDATE"
            | "DELETE"
            | "CREATE"
            | "TABLE"
            | "INDEX"
            | "def"
            | "class"
            | "import"
            | "function"
            | "export"
            | "null"
    )
}

fn tokenize_line(line: &str) -> Vec<(TokenKind, String)> {
    let mut tokens = Vec::new();
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with("--") {
        tokens.push((TokenKind::Comment, line.to_owned()));
        return tokens;
    }

    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = line[i..].chars().next().unwrap();
        if ch == '"' || ch == '\'' {
            let quote = ch;
            let start = i;
            i += ch.len_utf8();
            while i < bytes.len() {
                let c = line[i..].chars().next().unwrap();
                i += c.len_utf8();
                if c == '\\' && i < bytes.len() {
                    let esc = line[i..].chars().next().unwrap();
                    i += esc.len_utf8();
                } else if c == quote {
                    break;
                }
            }
            tokens.push((TokenKind::String, line[start..i].to_owned()));
        } else if ch.is_ascii_digit() {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_digit() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            tokens.push((TokenKind::Number, line[start..i].to_owned()));
        } else if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if is_keyword(word) {
                TokenKind::Keyword
            } else {
                TokenKind::Plain
            };
            tokens.push((kind, word.to_owned()));
        } else {
            let start = i;
            i += ch.len_utf8();
            tokens.push((TokenKind::Plain, line[start..i].to_owned()));
        }
    }
    tokens
}

#[component]
fn InlineText(text: String) -> Element {
    let parts = parse_inline(&text);
    rsx! {
        for (idx, part) in parts.into_iter().enumerate() {
            match part {
                Inline::Text(s) => rsx! { span { key: "{idx}", "{s}" } },
                Inline::Code(s) => rsx! { code { key: "{idx}", class: "md-inline-code", "{s}" } },
                Inline::Bold(s) => rsx! { strong { key: "{idx}", "{s}" } },
                Inline::Italic(s) => rsx! { em { key: "{idx}", "{s}" } },
            }
        }
    }
}

#[component]
fn CodeBlock(lang: String, code: String) -> Element {
    let mut copied = use_signal(|| false);
    let copy_code = code.clone();

    rsx! {
        div { class: "md-code-block",
            div { class: "md-code-header",
                span { class: "md-code-lang", if lang.is_empty() { "text" } else { "{lang}" } }
                button {
                    class: "md-copy-btn",
                    r#type: "button",
                    aria_label: if copied() { "Copied code" } else { "Copy code" },
                    onclick: move |_| {
                        let text = copy_code.clone();
                        let action = document::eval(
                            "const text = await dioxus.recv();
                             try { await navigator.clipboard.writeText(text); } catch {}",
                        );
                        let _ = action.send(text);
                        copied.set(true);
                        spawn(async move {
                            tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
                            copied.set(false);
                        });
                    },
                    if copied() { "Copied" } else { "Copy" }
                }
            }
            pre { class: "md-code-pre",
                code {
                    for (line_idx, line) in code.lines().enumerate() {
                        span { key: "{line_idx}", class: "md-code-line",
                            for (tok_idx, (kind, tok)) in tokenize_line(line).into_iter().enumerate() {
                                match kind {
                                    TokenKind::Keyword => rsx! { span { key: "{tok_idx}", class: "tok-kw", "{tok}" } },
                                    TokenKind::String => rsx! { span { key: "{tok_idx}", class: "tok-str", "{tok}" } },
                                    TokenKind::Comment => rsx! { span { key: "{tok_idx}", class: "tok-com", "{tok}" } },
                                    TokenKind::Number => rsx! { span { key: "{tok_idx}", class: "tok-num", "{tok}" } },
                                    TokenKind::Plain => rsx! { span { key: "{tok_idx}", "{tok}" } },
                                }
                            }
                            "\n"
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn MarkdownView(content: String) -> Element {
    let blocks = parse_blocks(&content);
    rsx! {
        div { class: "md-body",
            for (idx, block) in blocks.into_iter().enumerate() {
                match block {
                    Block::Heading { level: 1, text } => rsx! { h1 { key: "{idx}", class: "md-h1", InlineText { text } } },
                    Block::Heading { level: 2, text } => rsx! { h2 { key: "{idx}", class: "md-h2", InlineText { text } } },
                    Block::Heading { text, .. } => rsx! { h3 { key: "{idx}", class: "md-h3", InlineText { text } } },
                    Block::Code { lang, code } => rsx! { CodeBlock { key: "{idx}", lang, code } },
                    Block::Quote(text) => rsx! { blockquote { key: "{idx}", class: "md-quote", InlineText { text } } },
                    Block::ListItem { ordered: true, text } => rsx! { div { key: "{idx}", class: "md-list-item md-list-ordered", InlineText { text } } },
                    Block::ListItem { ordered: false, text } => rsx! { div { key: "{idx}", class: "md-list-item", "• " InlineText { text } } },
                    Block::Paragraph(text) => rsx! { p { key: "{idx}", class: "md-p", InlineText { text } } },
                }
            }
        }
    }
}
