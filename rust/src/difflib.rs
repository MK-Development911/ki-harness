//! `SequenceMatcher(None, a, b).ratio()` aus Pythons difflib, Zeichen für Zeichen nachgebaut
//! (inklusive "autojunk" ab 200 Zeichen), damit die "ähnlichste Stelle" dieselbe ist.
use std::collections::{HashMap, HashSet};

pub fn ratio(a: &[char], b: &[char]) -> f64 {
    let t = a.len() + b.len();
    if t == 0 {
        return 1.0;
    }
    2.0 * treffer(a, b) as f64 / t as f64
}

fn treffer(a: &[char], b: &[char]) -> usize {
    let n = b.len();
    let mut b2j: HashMap<char, Vec<usize>> = HashMap::new();
    for (j, c) in b.iter().enumerate() {
        b2j.entry(*c).or_default().push(j);
    }
    if n >= 200 {
        let ntest = n / 100 + 1;
        let beliebt: HashSet<char> = b2j.iter().filter(|(_, v)| v.len() > ntest).map(|(k, _)| *k).collect();
        for c in beliebt {
            b2j.remove(&c);
        }
    }
    let mut summe = 0;
    let mut queue = vec![(0usize, a.len(), 0usize, b.len())];
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = laengste(a, b, &b2j, alo, ahi, blo, bhi);
        if k > 0 {
            summe += k;
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    summe
}

fn laengste(
    a: &[char],
    b: &[char],
    b2j: &HashMap<char, Vec<usize>>,
    alo: usize,
    ahi: usize,
    blo: usize,
    bhi: usize,
) -> (usize, usize, usize) {
    let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0usize);
    let mut j2len: HashMap<usize, usize> = HashMap::new();
    for i in alo..ahi {
        let mut neu: HashMap<usize, usize> = HashMap::new();
        if let Some(js) = b2j.get(&a[i]) {
            for &j in js {
                if j < blo {
                    continue;
                }
                if j >= bhi {
                    break;
                }
                let k = if j > 0 { j2len.get(&(j - 1)).copied().unwrap_or(0) } else { 0 } + 1;
                neu.insert(j, k);
                if k > bestsize {
                    besti = i + 1 - k;
                    bestj = j + 1 - k;
                    bestsize = k;
                }
            }
        }
        j2len = neu;
    }
    // Ohne isjunk-Funktion ist bjunk leer: Erweiterung über "beliebte" Zeichen wie in Python
    while besti > alo && bestj > blo && a[besti - 1] == b[bestj - 1] {
        besti -= 1;
        bestj -= 1;
        bestsize += 1;
    }
    while besti + bestsize < ahi && bestj + bestsize < bhi && a[besti + bestsize] == b[bestj + bestsize] {
        bestsize += 1;
    }
    (besti, bestj, bestsize)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(a: &str, b: &str) -> f64 {
        ratio(&a.chars().collect::<Vec<_>>(), &b.chars().collect::<Vec<_>>())
    }
    #[test]
    fn werte_wie_python() {
        // Python: SequenceMatcher(None, "abcd", "bcde").ratio() == 0.75
        assert!((r("abcd", "bcde") - 0.75).abs() < 1e-9);
        // SequenceMatcher(None, "Auftragsspitzen im Herbst", "Barzahlungen im Herbst").ratio()
        assert!((r("Auftragsspitzen im Herbst", "Barzahlungen im Herbst") - 0.5957446808510638).abs() < 1e-9);
    }
}
