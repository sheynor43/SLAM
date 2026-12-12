//! Guard the type scale (ADR-0214) at the point where screens specify their text.

use std::path::Path;

fn literal(s: &str) -> bool {
    s.trim_start().starts_with(|c: char| c.is_ascii_digit())
}

fn local_type_literal(line: &str, in_face: bool) -> bool {
    let line = line.trim();
    if let Some(decl) = line
        .strip_prefix("const ")
        .or_else(|| line.strip_prefix("pub const "))
        && let Some((name, rhs)) = decl.split_once('=')
    {
        let name = name.split(':').next().unwrap().trim();
        if name.ends_with("WEIGHT")
            || name.ends_with("_FONT")
            || name.ends_with("_TEXT_SIZE")
            || matches!(
                name,
                "BOLD"
                    | "TITLE_SIZE"
                    | "INFO_SIZE"
                    | "SCORE_SIZE"
                    | "COMBO_SIZE"
                    | "ACCURACY_SIZE"
                    | "COUNTER_SIZE"
                    | "FULL_SIZE"
                    | "COMPACT_SIZE"
                    | "LABEL_SIZE"
            )
        {
            return literal(rhs);
        }
    }
    if in_face
        && (line.strip_prefix("weight:").is_some_and(literal)
            || line.strip_prefix("size:").is_some_and(literal))
    {
        return true;
    }
    if let Some((_, args)) = line.split_once("TextStyle::new(") {
        return args.split(',').skip(1).any(literal);
    }
    [
        "heading_face(",
        "regular_face(",
        "semibold_face(",
        "note_face(",
        "caption_face(",
        "value_face(",
    ]
    .iter()
    .any(|call| {
        line.split_once(call).is_some_and(|(_, args)| {
            literal(args)
                || args
                    .split(')')
                    .next()
                    .unwrap()
                    .split('*')
                    .skip(1)
                    .any(literal)
        })
    })
}

fn check_dir(dir: &Path) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check_dir(&path);
        } else if path.extension().is_some_and(|ext| ext == "rs")
            && !path
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .starts_with("tests")
        {
            let source = std::fs::read_to_string(&path).unwrap();
            let mut in_face = false;
            for (index, line) in source.lines().enumerate() {
                if line.trim_start().starts_with("mod tests {") {
                    break;
                }
                let line = line.split("//").next().unwrap();
                in_face |= line.contains("Face {");
                assert!(
                    !local_type_literal(line, in_face),
                    "{}:{}: use a theme type token for {}",
                    path.display(),
                    index + 1,
                    line.trim()
                );
                in_face &= !line.contains('}');
            }
        }
    }
}

#[test]
fn screens_and_overlays_take_font_sizes_and_weights_from_the_theme() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    check_dir(&crates.join("slam-ui/src"));
    check_dir(&crates.join("slam-play/src"));
}

#[test]
fn catches_inline_sizes_and_weights_and_allows_scaled_tokens() {
    assert!(local_type_literal("size: 1.75 * cell,", true));
    assert!(local_type_literal("weight: 600,", true));
    assert!(local_type_literal(
        "let a = theme.heading_face(size * 1.25);",
        true
    ));
    assert!(local_type_literal(
        "let s = TextStyle::new(family, WEIGHT, 12.0);",
        true
    ));
    assert!(!local_type_literal(
        "let a = theme.heading_face(theme.section_text_size * scale);",
        true
    ));
}
