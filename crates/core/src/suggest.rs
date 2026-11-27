//! Did-you-mean: the edit-distance rule every "unknown X" message suggests by, and the one
//! spelling of its hint. The suggestion itself travels as data on
//! [`Warning::suggestion`](crate::render::Warning::suggestion), which `--format json` reports
//! and the editor's quick fix applies.

use crate::render::Warning;

/// The largest edit distance at which a name is a plausible typo rather than a different
/// name.
const MAX_DISTANCE: usize = 2;

/// The candidate within edit distance 2 of `key` (a "did you mean"), or `None`.
/// Shared by the front-matter linter, the project-config validator, and the CLI's
/// unknown-command suggestion (re-exported as `crate::closest`).
pub fn closest(key: &str, candidates: &[&'static str]) -> Option<&'static str> {
    closest_of(key, candidates.iter().copied())
}

/// [`closest`] over borrowed candidates whose lifetime is not `'static`: a directory
/// listing, say, where the names are owned `String`s read at runtime. Same distance rule,
/// deliberately: a "did you mean" that is stricter in one place than another teaches the
/// reader a threshold that is not real. `closest` is the `&'static` convenience over this.
/// Ties break on the candidate's own spelling, not on iteration order. `min_by_key` keeps
/// the FIRST minimum, so ordering the key by distance alone let whichever candidate the
/// iterator happened to yield first win, and two of the three callers feed it a set: a
/// `HashSet` of reactive define names (randomly seeded per process) and a `read_dir`
/// listing (filesystem order). Measured across 20 identical runs of one document, the same
/// typo suggested `ax` 13 times and `bx` 7, and `--format json`'s machine-readable
/// `suggestion.replacement` flipped with it, so an editor's quick fix rewrote the author's
/// buffer to a different name depending on the run.
pub fn closest_of<'a>(key: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    closest_of_min_len(key, candidates, 0)
}

/// [`closest_of`] that also declines a `key` or candidate shorter than `min_len` characters,
/// where a distance-2 edit rewrites most of the name. The citation and cross-reference
/// checks use it, so `fig-a` does not "suggest" `fig-b`.
pub(crate) fn closest_of_min_len<'a>(
    key: &str,
    candidates: impl IntoIterator<Item = &'a str>,
    min_len: usize,
) -> Option<&'a str> {
    if key.chars().count() < min_len {
        return None;
    }
    candidates
        .into_iter()
        .filter(|c| c.chars().count() >= min_len)
        .map(|c| (levenshtein(key, c), c))
        .filter(|&(d, _)| d > 0 && d <= MAX_DISTANCE)
        .min_by_key(|&(d, c)| (d, c))
        .map(|(_, c)| c)
}

/// The hint a did-you-mean message carries: ` (did you mean `s`?)`, leading space included.
pub fn hint(s: &str) -> String {
    format!(" (did you mean `{s}`?)")
}

/// An "unknown <what> `<key>`" warning, with the hint and its suggestion when a candidate is
/// within edit distance 2. The one sentence the front-matter, cell-option, callout,
/// input-type, author and config validators speak.
pub(crate) fn unknown_key(what: &str, key: &str, candidates: &[&'static str]) -> Warning {
    Warning::new(format!("unknown {what} `{key}`")).did_you_mean(closest(key, candidates))
}

/// Plain Levenshtein edit distance (two-row DP).
fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}
