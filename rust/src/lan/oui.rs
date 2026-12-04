//! Vendor lookup from the IEEE OUI registry (MA-L assignments). The CSV is
//! embedded at compile time so the lookup never needs the network.

use std::collections::HashMap;
use std::sync::LazyLock;

/// The raw registry file from https://standards-oui.iee.org/oui/oui.csv.
const CSV: &str = include_str!("../../assets/oui.csv");

pub struct OuiDb {
    prefixes: HashMap<[u8; 3], u32>,
    names: Vec<String>,
}

impl OuiDb {
    fn parse(csv: &str) -> Self {
        let mut prefixes = HashMap::new();
        let mut names = Vec::new();
        for line in csv.lines() {
            // Registry,Assignment,Organization Name,Organization Address
            let mut fields = csv_fields(line);
            if fields.next() != Some("MA-L".to_owned()) {
                continue;
            }
            let Some(assignment) = fields.next() else {
                continue;
            };
            let Some(raw_name) = fields.next() else {
                continue;
            };
            let assignment = assignment.trim();
            if assignment.len() != 6 {
                continue;
            }
            let mut prefix = [0u8; 3];
            let mut ok = true;
            for (i, slot) in prefix.iter_mut().enumerate() {
                match u8::from_str_radix(&assignment[i * 2..i * 2 + 2], 16) {
                    Ok(v) => *slot = v,
                    Err(_) => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            let name = tidy(&raw_name);
            if name.is_empty() {
                continue;
            }
            // Keep the first assignment on duplicates.
            if let std::collections::hash_map::Entry::Vacant(e) = prefixes.entry(prefix) {
                e.insert(names.len() as u32);
                names.push(name);
            }
        }
        Self { prefixes, names }
    }

    /// Organisation registered for the OUI (first three octets).
    pub fn lookup(&self, mac: [u8; 6]) -> Option<&str> {
        let idx = *self.prefixes.get(&[mac[0], mac[1], mac[2]])?;
        self.names.get(idx as usize).map(String::as_str)
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.prefixes.len()
    }
}

static DB: LazyLock<OuiDb> = LazyLock::new(|| OuiDb::parse(CSV));

/// Vendor for a MAC address, or `None` when the OUI is unregistered (which is
/// always the case for randomised addresses).
pub fn vendor(mac: [u8; 6]) -> Option<&'static str> {
    DB.lookup(mac)
}

/// Number of loaded assignments; lets a test prove the embedded file parsed.
#[cfg(test)]
pub fn len() -> usize {
    DB.len()
}

/// Shortens bureaucratic suffixes: "Apple, Inc." -> "Apple",
/// "TP-LINK TECHNOLOGIES CO.,LTD." -> "TP-LINK TECHNOLOGIES",
/// "Intel Corporate" -> "Intel".
fn tidy(raw: &str) -> String {
    let raw = raw.trim().trim_end_matches('.');
    if let Some((head, tail)) = raw.split_once(',') {
        let tail = tail.trim_start();
        let suffix = tail
            .split([' ', '.', ','])
            .find(|s| !s.is_empty())
            .unwrap_or("")
            .to_ascii_lowercase();
        const CORPORATE: [&str; 14] = [
            "inc",
            "ltd",
            "co",
            "corp",
            "corporation",
            "llc",
            "plc",
            "gmbh",
            "s",
            "n",
            "bv",
            "pty",
            "ag",
            "sa",
        ];
        if CORPORATE.contains(&suffix.as_str()) && !head.trim().is_empty() {
            return strip_corporate(head.trim());
        }
    }
    strip_corporate(raw)
}

/// Drops legal-form words from the end of a name, keeping at least one word.
/// Single letters are too ambiguous to strip here ("N" is in CORPORATE only
/// for the ".,N" form).
fn strip_corporate(name: &str) -> String {
    const LEGAL: [&str; 12] = [
        "inc",
        "ltd",
        "co",
        "corp",
        "corporation",
        "corporate",
        "llc",
        "plc",
        "gmbh",
        "bv",
        "ag",
        "sa",
    ];
    let mut words: Vec<&str> = name.split_whitespace().collect();
    while words.len() > 1 {
        let last = words[words.len() - 1].trim_end_matches('.');
        if !LEGAL.contains(&last.to_ascii_lowercase().as_str()) {
            break;
        }
        let _ = words.pop();
    }
    words.join(" ")
}

/// Splits one CSV record, honouring quotes and doubled quotes inside them.
fn csv_fields(line: &str) -> impl Iterator<Item = String> + '_ {
    let mut rest = line;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let (field, next) = if let Some(after) = rest.strip_prefix('"') {
            let mut out = String::new();
            let mut cursor = after;
            loop {
                match cursor.find('"') {
                    Some(end) if cursor[end + 1..].starts_with('"') => {
                        out.push_str(&cursor[..end + 1]);
                        cursor = &cursor[end + 2..];
                    }
                    Some(end) => {
                        out.push_str(&cursor[..end]);
                        let tail = &cursor[end + 1..];
                        let tail = tail.strip_prefix(',').unwrap_or(tail);
                        break (out, tail);
                    }
                    None => {
                        out.push_str(cursor);
                        break (out, "");
                    }
                }
            }
        } else {
            match rest.split_once(',') {
                Some((f, n)) => (f.to_owned(), n),
                None => (rest.to_owned(), ""),
            }
        };
        rest = next;
        Some(field)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
Registry,Assignment,Organization Name,Organization Address
MA-L,00000C,\"Cisco Systems, Inc\",\"80 West Tasman Drive San Jose CA US 94568 \"
MA-L,001122,\"Radar\"\"s, Inc.\",Somewhere
MA-L,001124,\"Apple, Inc.\",1 Infinite Way
MA-M,0012B8,\"Xiaomi\",-
MA-L,BAD,,Missing name
MA-L,ZZZZZZ,Not hex,-
";

    #[test]
    fn parses_quoted_names_and_skips_other_registries() {
        let db = OuiDb::parse(SAMPLE);
        assert_eq!(
            db.lookup([0x00, 0x00, 0x0C, 1, 2, 3]),
            Some("Cisco Systems")
        );
        assert_eq!(db.lookup([0x00, 0x11, 0x22, 0, 0, 0]), Some("Radar\"s"));
        assert_eq!(db.lookup([0x00, 0x11, 0x24, 0, 0, 0]), Some("Apple"));
        assert_eq!(
            db.lookup([0x00, 0x12, 0xB8, 0, 0, 0]),
            None,
            "MA-M is not loaded"
        );
        assert_eq!(db.lookup([0xBA, 0xDD, 0x00, 0, 0, 0]), None, "missing name");
        assert_eq!(db.lookup([0xDE, 0xAD, 0xBE, 0xEF, 0, 0]), None);
    }

    #[test]
    fn embedded_registry_is_loaded() {
        assert!(
            len() > 30_000,
            "expected the full MA-L registry, got {}",
            len()
        );
        let cisco = [0x00, 0x00, 0x0C, 0x01, 0x02, 0x03];
        let found = vendor(cisco).unwrap_or_default();
        assert!(found.starts_with("Cisco"), "{found}");
    }

    #[test]
    fn tidy_keeps_meaningful_names() {
        assert_eq!(tidy("Intel Corporate"), "Intel");
        assert_eq!(
            tidy("TP-LINK TECHNOLOGIES CO.,LTD."),
            "TP-LINK TECHNOLOGIES"
        );
        assert_eq!(tidy("Huawei Technologies Co., Ltd"), "Huawei Technologies");
        assert_eq!(tidy("CIMSYS Inc"), "CIMSYS");
        assert_eq!(tidy("Micro-Star INTL CO"), "Micro-Star INTL");
        assert_eq!(tidy("Inc"), "Inc", "a lone word is never stripped");
        assert_eq!(tidy("Radar\"s"), "Radar\"s");
        assert_eq!(tidy("  Trimmed  "), "Trimmed");
    }
}
