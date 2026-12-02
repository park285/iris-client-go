use super::Store;

const SENTINEL: char = '\u{e000}';

fn replaced(store: &Store, text: &str) -> String {
    let tokens: Vec<String> = (0..store.values.len())
        .map(|index| store.token(index))
        .collect();
    let mut output = String::new();
    let mut rest = text;
    'scan: while let Some(ch) = rest.chars().next() {
        for (token, value) in tokens.iter().zip(&store.values) {
            if let Some(after) = rest.strip_prefix(token.as_str()) {
                output.push_str(value);
                rest = after;
                continue 'scan;
            }
        }
        output.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    output
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % u64::try_from(limit).expect("limit")).expect("index")
    }

    fn join(&mut self, fragments: &[String], limit: usize) -> String {
        (0..self.below(limit))
            .map(|_| fragments[self.below(fragments.len())].as_str())
            .collect()
    }
}

#[test]
fn restore_matches_token_replacement() {
    let fragments: Vec<String> = [
        "\u{e000}",
        "\u{e000}",
        "CODE",
        "NEUTRALIZED",
        "0",
        "1",
        "10",
        "00",
        "+",
        "x",
        "한",
        "\u{e000}CODE0\u{e000}",
        "\u{e000}CODE1\u{e000}",
        "\u{e000}CODE10\u{e000}",
        "\u{e000}NEUTRALIZED0\u{e000}",
        "\u{e000}CODE99999999999999999999999\u{e000}",
    ]
    .map(str::to_owned)
    .into();
    let mut random = Random(20_261_103);
    for _ in 0..2000 {
        let kind = ["CODE", "NEUTRALIZED"][random.below(2)];
        let mut store = Store::new(SENTINEL, kind);
        let values: Vec<String> = (0..=random.below(3))
            .map(|_| random.join(&fragments, 3))
            .collect();
        for index in 0..[0, 1, 2, 3, 11, 12][random.below(6)] {
            store.put(values[index % values.len()].clone());
        }
        let text = random.join(&fragments, 16);
        assert_eq!(
            store.restore(&text),
            replaced(&store, &text),
            "{kind:?} {text:?} {:?}",
            store.values
        );
    }
}
