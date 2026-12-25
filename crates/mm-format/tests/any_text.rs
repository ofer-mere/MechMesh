//! The reader gets files from strangers. Whatever is in them, it answers with data or with an error, and never panics.

use mm_format::load;

/// A small generator of random numbers (SplitMix64). The same seed gives the same texts on every PC.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Read a text. If the reader panics, say which text it was.
fn read(text: &str) -> bool {
    let answer = std::panic::catch_unwind(|| match load(text) {
        Ok((data, lines)) => {
            // Also what a caller does with the result.
            let count = text.replace("\r\n", "\n").split(['\n', '\r']).count();
            assert!(lines.iter().all(|(_, line)| (1..=count).contains(&line)), "a line that the file does not have");
            data.show();
            true
        }
        Err(e) => {
            assert!(!e.message.is_empty());
            false
        }
    });
    answer.unwrap_or_else(|_| panic!("the reader panics on {text:?}"))
}

#[test]
fn random_bytes() {
    let mut random = Random(1);
    for _ in 0..4000 {
        let bytes: Vec<u8> = (0..random.below(120)).map(|_| random.next() as u8).collect();
        read(&String::from_utf8_lossy(&bytes));
    }
}

#[test]
fn random_letters_of_all_languages() {
    let mut random = Random(2);
    for _ in 0..4000 {
        // Short codes more often, because the marks of YAML and the control characters are there.
        let text: String = (0..random.below(80))
            .filter_map(|_| {
                let most = [0x80, 0x800, 0x1_0000, 0x11_0000][random.below(4)];
                char::from_u32(random.below(most) as u32)
            })
            .collect();
        read(&text);
    }
}

#[test]
fn random_mixes_of_marks() {
    const PIECES: [&str; 58] = [
        "- ", "-", "[", "]", "{", "}", ": ", ":", "? ", "?", "&", "*", "!", "!!", "|", ">", "|-", ">+2", "|\n", ">\n", "'", "\"", "''", "\\", "\\x", "\t", "\n", "\n", "\n",
        "\r\n", "\r", " ", "  ", "    ", "#", " #", ",", ", ", "%", "@", "`", "~", "---", "...", "---\n", "<<", "a", "b: ", "1", "0x", "1:30", "no", "é", "ש", "中文", "🤖",
        "\u{feff}", "\u{85}",
    ];
    let mut random = Random(3);
    let mut good = 0;
    for _ in 0..30_000 {
        let text: String = (0..1 + random.below(16)).map(|_| PIECES[random.below(PIECES.len())]).collect();
        good += usize::from(read(&text));
    }
    // If nearly all texts are refused at once, the test says little about the rest of the reader.
    assert!(good > 1000, "only {good} texts were read");
}

#[test]
fn normal_files_with_random_damage() {
    const FILE: &str = "# שלום 🤖\nformat: 1\nname: \"Ein Gerät\"\nports:\n  uart: { type: uart, level: 3.3V, baud: [9600, 0x1F, -1.5] }\n  'two words': |\n    text é\n    more\nlist:\n  - a\n  - { b: 1, c: [x, \"y\t\"] }\n  - >\n    long\n    line\n";
    let places: Vec<usize> = FILE.char_indices().map(|(at, _)| at).collect();
    let marks: Vec<char> = "[]{}:,-?&*!|>'\"#%@`\t\n\r \u{feff}\u{2028}é中🤖\0".chars().collect();
    let mut random = Random(4);
    assert!(read(FILE));
    for _ in 0..10_000 {
        let mut text = FILE.to_string();
        for _ in 0..1 + random.below(3) {
            let at = places[random.below(places.len())];
            // The text may be shorter now, or this place may be inside a letter.
            if let Some(c) = text.get(at..).and_then(|rest| rest.chars().next()) {
                match random.below(3) {
                    0 => {
                        text.remove(at);
                    }
                    1 => text.insert(at, marks[random.below(marks.len())]),
                    _ => text.replace_range(at..at + c.len_utf8(), &marks[random.below(marks.len())].to_string()),
                }
            }
        }
        read(&text);
    }
}
