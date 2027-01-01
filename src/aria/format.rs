use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

fn group(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start().strip_prefix('{')?;
    let mut level = 1;
    for (i, c) in s.char_indices() {
        match c {
            '{' => level += 1,
            '}' => level -= 1,
            _ => (),
        }
        if level == 0 {
            return Some((&s[..i], &s[i + 1..]));
        }
    }
    None
}
fn argument(s: &str) -> Option<(&str, &str)> {
    if s.starts_with('{') {
        return group(s);
    }
    let n = if let Some(rest) = s.strip_prefix('\\') {
        1 + rest.bytes().take_while(u8::is_ascii_alphabetic).count()
    } else {
        s.chars().next()?.len_utf8()
    };
    Some(s.split_at(n))
}
fn escape(s: &str) -> String {
    gtk::glib::markup_escape_text(s).to_string()
}

// Only renderer-owned tags reach Pango. Preserve unknown commands literally.
fn math(mut s: &str, depth: usize, formula: bool) -> String {
    if depth > 10 {
        return escape(s);
    }
    let mut out = String::new();
    while !s.is_empty() {
        let start = s;
        let c = s.chars().next().unwrap();
        s = &s[c.len_utf8()..];
        if formula
            && matches!(c, '^' | '_')
            && let Some((a, r)) = argument(s)
        {
            let tag = if c == '^' { "sup" } else { "sub" };
            out += &format!("<{tag}>{}</{tag}>", math(a, depth + 1, true));
            s = r;
            continue;
        }
        if c != '\\' {
            match c {
                '=' | '+' if formula && !out.ends_with(' ') && !s.starts_with(' ') => {
                    out += &format!(" {c} ")
                }
                'i' | 'e' if formula => out += &format!("<i>{c}</i>"),
                '<' | '>' | '&' => out += &escape(&start[..1]),
                _ => out.push(c),
            }
            continue;
        }
        let n = s.bytes().take_while(u8::is_ascii_alphabetic).count();
        let cmd = &s[..n];
        s = &s[n..];
        match cmd {
            "frac" | "dfrac" | "tfrac"
                if let Some((a, r)) = group(s)
                    && let Some((b, r)) = group(r) =>
            {
                out += &format!(
                    "({}) ⁄ ({})",
                    math(a, depth + 1, true),
                    math(b, depth + 1, true)
                );
                s = r;
            }
            "sqrt" | "mathrm" | "text" | "operatorname" | "mathbf"
                if let Some((a, r)) = group(s) =>
            {
                let v = math(a, depth + 1, cmd == "sqrt");
                out += &match cmd {
                    "sqrt" => format!("√({v})"),
                    "mathbf" => format!("<b>{v}</b>"),
                    _ => v,
                };
                s = r;
            }
            "left" | "right" if formula => (),
            "" if formula && s.starts_with([',', ';', ' ']) => {
                out.push(' ');
                s = &s[1..];
            }
            _ => {
                out += match cmd {
                    "sin" | "cos" | "tan" | "log" | "ln" | "lim" | "exp" | "sec" | "csc"
                    | "cot" => cmd,
                    "pi" => "π",
                    "phi" => "ϕ",
                    "varphi" => "φ",
                    "Phi" => "Φ",
                    "theta" => "θ",
                    "alpha" => "α",
                    "beta" => "β",
                    "gamma" => "γ",
                    "Delta" => "Δ",
                    "lambda" => "λ",
                    "omega" => "ω",
                    "sigma" => "σ",
                    "tau" => "τ",
                    "infty" => "∞",
                    "sum" => "∑",
                    "int" => "∫",
                    "approx" => " ≈ ",
                    "neq" => "≠",
                    "le" | "leq" => "≤",
                    "ge" | "geq" => "≥",
                    "times" => "×",
                    "cdot" => "·",
                    "pm" => "±",
                    "to" | "rightarrow" => "→",
                    "degree" => "°",
                    "e" => "e",
                    "i" | "imath" => "i",
                    _ => &start[..n + 1],
                }
            }
        }
    }
    out
}

pub(super) fn markup(input: &str) -> String {
    let mut out = String::new();
    let mut source = input.to_owned();
    for (l, r, d) in [(r"\(", r"\)", "$"), (r"\[", r"\]", "$$")] {
        if source.contains(l) && source.contains(r) {
            source = source.replace(l, d).replace(r, d);
        }
    }
    let mut code = false;
    for event in Parser::new_ext(
        &source,
        Options::ENABLE_MATH | Options::ENABLE_STRIKETHROUGH,
    ) {
        match event {
            Event::Start(Tag::Strong | Tag::Heading { .. }) => out += "<b>",
            Event::End(TagEnd::Strong) => out += "</b>",
            Event::End(TagEnd::Heading(_)) => out += "</b>\n",
            Event::Start(Tag::Emphasis) => out += "<i>",
            Event::End(TagEnd::Emphasis) => out += "</i>",
            Event::Start(Tag::Strikethrough) => out += "<s>",
            Event::End(TagEnd::Strikethrough) => out += "</s>",
            Event::Start(Tag::Item) => out += "• ",
            Event::Start(Tag::CodeBlock(_)) => {
                code = true;
                out += "<tt>";
            }
            Event::End(TagEnd::CodeBlock) => {
                code = false;
                out += "</tt>\n";
            }
            Event::Code(v) => out += &format!("<tt>{}</tt>", escape(&v)),
            Event::Text(v) if !code => out += &math(&v, 0, false),
            Event::InlineMath(v) | Event::DisplayMath(v) => out += &math(v.trim(), 0, true),
            Event::Text(v) | Event::Html(v) | Event::InlineHtml(v) => out += &escape(&v),
            Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::Paragraph | TagEnd::Item) => {
                if !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            Event::Rule => out += "—\n",
            _ => (),
        }
    }
    out.trim_end().to_owned()
}
pub(super) fn spoken(s: &str) -> String {
    let m = markup(s)
        .replace("<sup>", " to the power of ")
        .replace("<sub>", " sub ")
        .replace("</sup>", " ")
        .replace("</sub>", " ");
    let Ok((_, plain, _)) = gtk::pango::parse_markup(&m, '\0') else {
        return s.into();
    };
    plain
        .replace('π', " pi ")
        .replace(['φ', 'ϕ', 'Φ'], " phi ")
        .replace('θ', " theta ")
        .replace('∞', " infinity ")
        .replace('≈', " approximately ")
        .replace('×', " times ")
        .replace('⁄', " over ")
        .replace('√', " square root of ")
        .replace('\n', " ")
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn equations() {
        let m = markup(r"**Euler** \(e^{i\pi}+1=0\) and $\sin^2\theta+\cos^2\theta=1$, $\tan(x)$");
        assert!(
            m.contains("<b>Euler</b>")
                && m.contains("<sup><i>i</i>π</sup>")
                && m.contains("sin<sup>2</sup>θ")
                && m.contains("cos<sup>2</sup>θ")
                && m.contains("tan(x)"),
            "{m}"
        );
        assert_eq!(
            markup(r"\[\varphi=\frac{1+\sqrt{5}}{2}\]"),
            "φ = (1 + √(5)) ⁄ (2)"
        );
        assert_eq!(spoken(r"**Value** $\pi$"), "Value  pi");
    }
    #[test]
    fn safe_markup() {
        for s in [
            r"<b>fake</b> & $x_{a<b}$",
            r"**unfinished $\frac{1}{",
            r"**bold *nested***",
            r"$\unknown{a}$",
        ] {
            let m = markup(s);
            gtk::pango::parse_markup(&m, '\0').unwrap();
            assert!(!m.contains("<b>fake"));
        }
        assert_eq!(
            markup("Use \x60\\pi\x60 and pie"),
            "Use <tt>\\pi</tt> and pie"
        );
    }
}

#[test]
fn audit_spoken_math() {
    let mut failures = Vec::new();
    for (input, expected) in [(r"$x^2$", "to the power of"), (r"$x_2$", " sub ")] {
        println!("{input} => {} => {}", markup(input), spoken(input));
        if !spoken(input).contains(expected) {
            failures.push(input);
        }
    }
    assert!(failures.is_empty(), "Unconverted formulas: {failures:?}");
}
