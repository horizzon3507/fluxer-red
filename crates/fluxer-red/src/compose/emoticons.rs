const EMOTICONS: [(&str, &str); 17] = [
    (":-)", "🙂"),
    (":-(", "🙁"),
    (":-D", "😄"),
    (";-)", "😉"),
    (":-P", "😛"),
    (":-O", "😮"),
    (":-/", "😕"),
    ("</3", "💔"),
    (":'(", "😢"),
    (":)", "🙂"),
    (":(", "🙁"),
    (":D", "😄"),
    (";)", "😉"),
    (":P", "😛"),
    (":O", "😮"),
    (":/", "😕"),
    ("<3", "❤️"),
];

pub(super) fn convert(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut offset = 0;
    while offset < input.len() {
        let rest = &input[offset..];
        let lead = rest.chars().next().unwrap();
        let before = input[..offset].chars().next_back();
        if lead == '\\' {
            let bytes = rest[1..].chars().next().map_or(1, |c| 1 + c.len_utf8());
            output.push_str(&rest[..bytes]);
            offset += bytes;
            continue;
        }
        if let Some(bytes) = code_len(input, offset, lead).or_else(|| url_len(rest, before)) {
            output.push_str(&rest[..bytes]);
            offset += bytes;
            continue;
        }
        if !before.is_some_and(word)
            && let Some((pattern, emoji)) = EMOTICONS.iter().find(|(pattern, _)| {
                rest.strip_prefix(pattern)
                    .is_some_and(|after| !after.starts_with(word))
            })
        {
            output.push_str(emoji);
            offset += pattern.len();
        } else {
            output.push(lead);
            offset += lead.len_utf8();
        }
    }
    output
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn code_len(input: &str, offset: usize, lead: char) -> Option<usize> {
    if !matches!(lead, '`' | '~') {
        return None;
    }
    let rest = &input[offset..];
    let run = rest.bytes().take_while(|&c| c == lead as u8).count();
    let line_start = input[..offset].rsplit('\n').next()?.trim().is_empty();
    let fenced = run >= 3 && line_start;
    if fenced {
        let mut end = run;
        for (i, line) in rest[run..].split_inclusive('\n').enumerate() {
            end += line.len();
            let line = line.trim();
            let ticks = line.bytes().take_while(|&c| c == lead as u8).count();
            if i > 0 && ticks >= run && line[ticks..].is_empty() {
                return Some(end);
            }
        }
        return Some(rest.len());
    }
    if lead == '~' {
        return None;
    }
    let mut end = run;
    while let Some(next) = rest[end..].find(lead) {
        let start = end + next;
        let ticks = rest[start..]
            .bytes()
            .take_while(|&c| c == lead as u8)
            .count();
        end = start + ticks;
        if ticks == run {
            return Some(end);
        }
    }
    Some(run)
}

fn url_len(rest: &str, before: Option<char>) -> Option<usize> {
    if before.is_some_and(char::is_alphanumeric) {
        return None;
    }
    ["https://", "http://", "ftp://", "www."]
        .into_iter()
        .find(|prefix| {
            rest.get(..prefix.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        })?;
    Some(
        rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '`'))
            .unwrap_or(rest.len()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_emoticons_convert_on_word_boundaries() {
        for (from, to) in EMOTICONS {
            assert_eq!(convert(&format!("Oi {from}!")), format!("Oi {to}!"));
        }
        assert_eq!(convert("a:D :Dano _:) :)é (:)"), "a:D :Dano _:) :)é (🙂");
        assert_eq!(convert(""), "");
    }

    #[test]
    fn code_links_and_escapes_are_preserved() {
        let input = "`:) ` `` `:D` `` https://site/;) www.example/a/:( \\:)\n```rs\n:)\n```\n~~~\n:D\n~~~\n:)";
        assert_eq!(
            convert(input),
            input.strip_suffix(":)").unwrap().to_owned() + "🙂"
        );
        assert_eq!(convert("```rs\n:)"), "```rs\n:)");
        assert_eq!(convert("` sem fechar :D"), "` sem fechar 😄");
    }

    #[test]
    fn markdown_delimiters_can_precede_a_url() {
        assert_eq!(
            convert(
                "_https://example.com/:)_ **https://example.com/:D** <https://example.com/:(> (https://example.com/:P) :)"
            ),
            "_https://example.com/:)_ **https://example.com/:D** <https://example.com/:(> (https://example.com/:P) 🙂"
        );
        assert_eq!(
            convert("xhttps://example.com/:)"),
            "xhttps://example.com/🙂"
        );
    }
}
