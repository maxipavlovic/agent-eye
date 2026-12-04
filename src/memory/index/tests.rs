use super::*;
use crate::memory::testing::LIMIT;

/// `n` entries of `width` bytes each, line end included: `- [Note 7](f7.md) — xxxx`.
fn entries(n: usize, width: usize) -> String {
    (1..=n)
        .map(|i| {
            let head = format!("- [Note {i}](f{i}.md) — ");
            format!("{head}{}\n", "x".repeat(width - head.len() - 1))
        })
        .collect()
}

fn cut(idx: &Index) -> Vec<&str> {
    idx.cut().map(|e| e.file.as_str()).collect()
}

#[test]
fn an_index_of_199_lines_loads_in_full() {
    let idx = parse(&entries(199, 40), Some(LIMIT));
    assert_eq!((idx.lines, idx.loaded_lines), (199, 199));
    assert!(cut(&idx).is_empty());
}

#[test]
fn an_index_of_200_lines_loads_in_full() {
    let idx = parse(&entries(200, 40), Some(LIMIT));
    assert_eq!((idx.lines, idx.loaded_lines), (200, 200));
    assert!(cut(&idx).is_empty());
}

#[test]
fn an_index_of_201_lines_drops_exactly_the_last_entry() {
    let idx = parse(&entries(201, 40), Some(LIMIT));
    assert_eq!((idx.lines, idx.loaded_lines), (201, 200));
    assert_eq!(cut(&idx), ["f201.md"]);
}

#[test]
fn an_index_of_24_kb_loads_in_full() {
    // 96 lines of 250 bytes
    let idx = parse(&entries(96, 250), Some(LIMIT));
    assert_eq!((idx.bytes, idx.loaded_bytes), (24_000, 24_000));
    assert!(cut(&idx).is_empty());
}

#[test]
fn an_index_of_26_kb_drops_the_entries_past_25_000_bytes() {
    // 104 lines of 250 bytes: 100 fit in 25,000
    let idx = parse(&entries(104, 250), Some(LIMIT));
    assert_eq!((idx.bytes, idx.loaded_bytes), (26_000, 25_000));
    assert_eq!(idx.loaded_lines, 100);
    assert_eq!(cut(&idx), ["f101.md", "f102.md", "f103.md", "f104.md"]);
}

#[test]
fn a_line_that_crosses_the_byte_limit_is_not_loaded_in_part() {
    // 240-byte lines: 104 fit in 24,960 bytes, and the 105th would end at 25,200
    let idx = parse(&entries(105, 240), Some(LIMIT));
    assert_eq!((idx.loaded_lines, idx.loaded_bytes), (104, 24_960));
    assert_eq!(cut(&idx), ["f105.md"]);
}

#[test]
fn the_nearer_limit_decides() {
    // 150 short lines are under the byte limit and over nothing; 210 are over the line limit
    let short = parse(&entries(210, 40), Some(LIMIT));
    assert_eq!(short.loaded_lines, 200);
    let long = parse(&entries(150, 250), Some(LIMIT));
    assert_eq!(long.loaded_lines, 100);
}

#[test]
fn front_matter_and_block_comments_do_not_count() {
    let text = format!(
        "---\nname: index\n---\n<!--\na note for whoever edits this\n-->\n{}<!-- one line -->\n",
        entries(200, 40)
    );
    let idx = parse(&text, Some(LIMIT));
    assert_eq!(idx.lines, 200);
    assert_eq!(idx.loaded_lines, 200);
    assert!(cut(&idx).is_empty());
    assert_eq!(idx.entries[0].line, 1);
}

#[test]
fn a_comment_inside_a_line_is_part_of_the_line() {
    let text = "- [A](a.md) — hook <!-- kept -->\n";
    let idx = parse(text, Some(LIMIT));
    assert_eq!(idx.lines, 1);
    assert_eq!(idx.bytes, text.len() as i64);
}

#[test]
fn a_front_matter_fence_that_never_closes_is_no_front_matter() {
    let idx = parse("---\n- [A](a.md)\n- [B](b.md)\n", Some(LIMIT));
    assert_eq!(idx.lines, 3);
    assert_eq!(idx.entries.len(), 2);
}

#[test]
fn without_a_limit_everything_loads() {
    let idx = parse(&entries(300, 40), None);
    assert_eq!(idx.loaded_lines, 300);
    assert!(cut(&idx).is_empty());
}

#[test]
fn an_empty_file_has_no_lines() {
    let idx = parse("", Some(LIMIT));
    assert_eq!(idx, Index::default());
}

#[test]
fn a_last_line_without_a_line_end_counts() {
    let idx = parse("- [A](a.md)\n- [B](b.md)", Some(LIMIT));
    assert_eq!((idx.lines, idx.bytes), (2, 23));
}

#[test]
fn windows_line_ends_count_their_bytes() {
    let idx = parse("- [A](a.md)\r\n- [B](b.md)\r\n", Some(LIMIT));
    assert_eq!((idx.lines, idx.bytes), (2, 26));
    assert_eq!(idx.entries.len(), 2);
}

#[test]
fn an_entry_is_a_list_line_that_starts_with_a_link_to_a_file_of_the_folder() {
    let text = "\
## A section
- [A](a.md) — hook
* [B](./b.md)
1. [C](sub/c.md)
- [D](e.md#part)
- [[wiki-link]] — allowed, and no entry
- [F](https://example.test/f.md)
- [G](#a-section)
- [H](../h.md)
- [I](/abs/i.md)
- text before [J](j.md)
[K](k.md) without a bullet
Plain prose with no link.
";
    let idx = parse(text, Some(LIMIT));
    let files: Vec<&str> = idx.entries.iter().map(|e| e.file.as_str()).collect();
    assert_eq!(files, ["a.md", "b.md", "sub/c.md", "e.md"]);
    assert_eq!(idx.entries[0].line, 2);
}
