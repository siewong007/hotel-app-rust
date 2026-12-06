use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

const DEFAULT_BM25_K1: f64 = 1.2;
const DEFAULT_BM25_B: f64 = 0.75;

const WEIGHT_TITLE: f64 = 5.0;
const WEIGHT_KEYWORDS: f64 = 4.0;
const WEIGHT_CATEGORY_TAG: f64 = 3.0;
const WEIGHT_SYNONYMS: f64 = 2.5;
const WEIGHT_SUMMARY: f64 = 2.0;
const WEIGHT_BODY: f64 = 1.0;

#[derive(Debug, Clone, Deserialize)]
pub struct SearchDocumentInput {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub role_group: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub synonyms: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SearchQueryInput {
    pub query: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub role_group: Option<String>,
    #[serde(default = "default_limit")]
    pub limit: usize,
}

fn default_limit() -> usize {
    40
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SearchHit {
    pub id: String,
    pub score: f64,
    pub matched_terms: Vec<String>,
}

#[derive(Debug, Clone)]
struct IndexedDoc {
    id: String,
    category: String,
    role_group: String,
    weighted_len: f64,
    tf: HashMap<String, f64>,
    title_lower: String,
}

#[derive(Debug, Clone)]
pub struct BuiltSearchIndex {
    docs: Vec<IndexedDoc>,
    idf: HashMap<String, f64>,
    avg_doc_len: f64,
    vocab: Vec<String>,
}

const BUILTIN_SYNONYMS: &[(&[&str], &[&str])] = &[
    (
        &[
            "invoice", "billing", "folio", "receipt", "resit", "invois", "账单", "发票",
        ],
        &["payment", "charge", "settlement", "folio", "receipt"],
    ),
    (
        &["checkin", "check-in", "daftar", "入住", "登记"],
        &["checkin", "arrival", "walkin", "ekyc", "key"],
    ),
    (
        &["checkout", "check-out", "daftar keluar", "退房", "结账"],
        &["checkout", "departure", "folio", "settlement"],
    ),
    (
        &[
            "ekyc",
            "passport",
            "ic",
            "mykad",
            "identity",
            "身份证",
            "护照",
        ],
        &["ekyc", "verification", "identity", "passport", "guest"],
    ),
    (
        &[
            "housekeeping",
            "cleaning",
            "clean",
            "maid",
            "kemas",
            "保洁",
            "客房",
        ],
        &["housekeeping", "room", "maintenance", "dirty", "inspected"],
    ),
    (
        &[
            "promotion",
            "promo",
            "coupon",
            "discount",
            "voucher",
            "diskaun",
            "促销",
            "优惠",
        ],
        &["promotion", "discount", "coupon", "voucher", "rate"],
    ),
    (
        &["audit", "night", "night-audit", "close", "夜审", "日结"],
        &["night", "audit", "posting", "ledger", "day"],
    ),
    (
        &[
            "ledger",
            "receivable",
            "company",
            "ar",
            "corporate",
            "应收",
            "公司账",
        ],
        &["ledger", "company", "allocation", "invoice", "credit"],
    ),
];

#[inline]
fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2A6DF
    )
}

/// Tokenizes mixed Latin/Malay/English and CJK text into normalized terms plus CJK bigrams.
pub fn tokenize_multilingual(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut ascii_buf = String::new();
    let mut cjk_chars: Vec<char> = Vec::new();

    let flush_ascii = |buf: &mut String, out: &mut Vec<String>| {
        if !buf.is_empty() {
            out.push(std::mem::take(buf));
        }
    };
    let flush_cjk = |chars: &mut Vec<char>, out: &mut Vec<String>| {
        if chars.is_empty() {
            return;
        }
        for &ch in chars.iter() {
            out.push(ch.to_string());
        }
        for pair in chars.windows(2) {
            let mut bigram = String::with_capacity(8);
            bigram.push(pair[0]);
            bigram.push(pair[1]);
            out.push(bigram);
        }
        chars.clear();
    };

    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            flush_cjk(&mut cjk_chars, &mut tokens);
            ascii_buf.push(ch.to_ascii_lowercase());
        } else if is_cjk(ch) {
            flush_ascii(&mut ascii_buf, &mut tokens);
            cjk_chars.push(ch);
        } else if ch.is_alphabetic() || ch.is_numeric() {
            flush_cjk(&mut cjk_chars, &mut tokens);
            for lc in ch.to_lowercase() {
                ascii_buf.push(lc);
            }
        } else {
            flush_ascii(&mut ascii_buf, &mut tokens);
            flush_cjk(&mut cjk_chars, &mut tokens);
        }
    }
    flush_ascii(&mut ascii_buf, &mut tokens);
    flush_cjk(&mut cjk_chars, &mut tokens);
    tokens
}

/// Computes optimal string alignment (restricted Damerau-Levenshtein) distance with fast length exit.
#[inline]
pub fn damerau_levenshtein(a: &str, b: &str) -> usize {
    let ab: Vec<char> = a.chars().collect();
    let bb: Vec<char> = b.chars().collect();
    let n = ab.len();
    let m = bb.len();
    if n.abs_diff(m) > 1 {
        return 2;
    }
    if n == 0 {
        return m;
    }
    if m == 0 {
        return n;
    }

    let stride = m + 1;
    let mut dp = vec![0usize; (n + 1) * stride];
    for i in 0..=n {
        dp[i * stride] = i;
    }
    for (j, cell) in dp.iter_mut().enumerate().take(m + 1) {
        *cell = j;
    }

    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(ab[i - 1] != bb[j - 1]);
            let del = dp[(i - 1) * stride + j] + 1;
            let ins = dp[i * stride + (j - 1)] + 1;
            let sub = dp[(i - 1) * stride + (j - 1)] + cost;
            let mut best = del.min(ins).min(sub);
            if i > 1 && j > 1 && ab[i - 1] == bb[j - 2] && ab[i - 2] == bb[j - 1] {
                let trans = dp[(i - 2) * stride + (j - 2)] + 1;
                best = best.min(trans);
            }
            dp[i * stride + j] = best;
        }
    }
    dp[n * stride + m]
}

fn expand_synonyms(term: &str) -> Vec<&'static str> {
    let mut extras = Vec::new();
    for (triggers, mapped) in BUILTIN_SYNONYMS {
        if triggers.contains(&term) {
            for &candidate in *mapped {
                if candidate != term && !extras.contains(&candidate) {
                    extras.push(candidate);
                }
            }
        }
    }
    extras
}

fn add_weighted_tokens(tf: &mut HashMap<String, f64>, text: &str, weight: f64) -> f64 {
    let toks = tokenize_multilingual(text);
    let mut total = 0.0;
    for tok in toks {
        *tf.entry(tok).or_insert(0.0) += weight;
        total += weight;
    }
    total
}

impl BuiltSearchIndex {
    pub fn build(inputs: &[SearchDocumentInput]) -> Self {
        let mut docs = Vec::with_capacity(inputs.len());
        let mut df: HashMap<String, usize> = HashMap::new();
        let mut vocab_set: HashSet<String> = HashSet::new();
        let mut sum_len = 0.0f64;

        for item in inputs {
            let mut tf: HashMap<String, f64> = HashMap::new();
            let mut w_len = 0.0;
            w_len += add_weighted_tokens(&mut tf, &item.title, WEIGHT_TITLE);
            for kw in &item.keywords {
                w_len += add_weighted_tokens(&mut tf, kw, WEIGHT_KEYWORDS);
            }
            w_len += add_weighted_tokens(&mut tf, &item.category, WEIGHT_CATEGORY_TAG);
            for tag in &item.tags {
                w_len += add_weighted_tokens(&mut tf, tag, WEIGHT_CATEGORY_TAG);
            }
            for syn in &item.synonyms {
                w_len += add_weighted_tokens(&mut tf, syn, WEIGHT_SYNONYMS);
            }
            w_len += add_weighted_tokens(&mut tf, &item.summary, WEIGHT_SUMMARY);
            w_len += add_weighted_tokens(&mut tf, &item.body, WEIGHT_BODY);

            for term in tf.keys() {
                *df.entry(term.clone()).or_insert(0) += 1;
                if term.is_ascii() && term.len() >= 3 {
                    vocab_set.insert(term.clone());
                }
            }

            sum_len += w_len.max(1.0);
            docs.push(IndexedDoc {
                id: item.id.clone(),
                category: item.category.clone(),
                role_group: item.role_group.clone(),
                weighted_len: w_len.max(1.0),
                tf,
                title_lower: item.title.to_lowercase(),
            });
        }

        let n_docs = docs.len().max(1) as f64;
        let avg_doc_len = (sum_len / n_docs).max(1.0);
        let idf = df
            .into_iter()
            .map(|(term, count)| {
                let df_f = count as f64;
                let val = (((n_docs - df_f + 0.5) / (df_f + 0.5)) + 1.0).ln();
                (term, val.max(0.15))
            })
            .collect();

        let mut vocab: Vec<String> = vocab_set.into_iter().collect();
        vocab.sort();

        Self {
            docs,
            idf,
            avg_doc_len,
            vocab,
        }
    }

    pub fn search(&self, input: &SearchQueryInput) -> Vec<SearchHit> {
        let cat_filter = input
            .category
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all");
        let role_filter = input
            .role_group
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all");

        let query_trimmed = input.query.trim();
        let limit = input.limit.clamp(1, 250);
        if query_trimmed.is_empty() {
            return self
                .docs
                .iter()
                .filter(|doc| {
                    cat_filter.is_none_or(|c| doc.category.eq_ignore_ascii_case(c))
                        && role_filter.is_none_or(|r| {
                            doc.role_group.is_empty()
                                || doc.role_group.eq_ignore_ascii_case("all")
                                || doc.role_group.eq_ignore_ascii_case(r)
                        })
                })
                .take(limit)
                .map(|doc| SearchHit {
                    id: doc.id.clone(),
                    score: 1.0,
                    matched_terms: Vec::new(),
                })
                .collect();
        }

        let raw_tokens = tokenize_multilingual(query_trimmed);
        if raw_tokens.is_empty() {
            return Vec::new();
        }

        // Expand each query token with (term, boost_factor) for exact, synonym, prefix, and edit<=1 fuzzy
        let mut query_expansions: Vec<(String, f64)> = Vec::new();
        let mut seen_terms: HashSet<String> = HashSet::new();

        for tok in &raw_tokens {
            if seen_terms.insert(tok.clone()) {
                query_expansions.push((tok.clone(), 1.0));
            }
            for syn in expand_synonyms(tok) {
                let s = syn.to_string();
                if seen_terms.insert(s.clone()) {
                    query_expansions.push((s, 0.75));
                }
            }
            if tok.is_ascii() && tok.len() >= 3 {
                for vocab_term in &self.vocab {
                    if vocab_term == tok {
                        continue;
                    }
                    if vocab_term.starts_with(tok) && seen_terms.insert(vocab_term.clone()) {
                        query_expansions.push((vocab_term.clone(), 0.85));
                    } else if tok.len() >= 4
                        && vocab_term.len() >= 4
                        && tok.len().abs_diff(vocab_term.len()) <= 1
                        && damerau_levenshtein(tok, vocab_term) <= 1
                        && seen_terms.insert(vocab_term.clone())
                    {
                        query_expansions.push((vocab_term.clone(), 0.65));
                    }
                }
            }
        }

        let query_lower = query_trimmed.to_lowercase();
        let mut hits = Vec::new();

        for doc in &self.docs {
            if cat_filter.is_some_and(|c| !doc.category.eq_ignore_ascii_case(c)) {
                continue;
            }
            if role_filter.is_some_and(|r| {
                !doc.role_group.is_empty()
                    && !doc.role_group.eq_ignore_ascii_case("all")
                    && !doc.role_group.eq_ignore_ascii_case(r)
            }) {
                continue;
            }

            let mut score = 0.0f64;
            let mut matched = Vec::new();
            let norm =
                1.0 - DEFAULT_BM25_B + DEFAULT_BM25_B * (doc.weighted_len / self.avg_doc_len);

            for (term, boost) in &query_expansions {
                let Some(&tf) = doc.tf.get(term) else {
                    continue;
                };
                let idf = self.idf.get(term).copied().unwrap_or(0.5);
                let bm25 = idf * (tf * (DEFAULT_BM25_K1 + 1.0)) / (tf + DEFAULT_BM25_K1 * norm);
                score += bm25 * boost;
                if !matched.contains(term) && matched.len() < 6 {
                    matched.push(term.clone());
                }
            }

            if doc.title_lower.contains(&query_lower) {
                score += 6.0;
            }

            if score > 0.0 {
                hits.push(SearchHit {
                    id: doc.id.clone(),
                    score: (score * 1000.0).round() / 1000.0,
                    matched_terms: matched,
                });
            }
        }

        hits.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
        hits.truncate(limit);
        hits
    }
}

pub fn search_help_documents(
    docs: &[SearchDocumentInput],
    query: &SearchQueryInput,
) -> Vec<SearchHit> {
    BuiltSearchIndex::build(docs).search(query)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_docs() -> Vec<SearchDocumentInput> {
        vec![
            SearchDocumentInput {
                id: "checkin-walkin".to_string(),
                title: "Walk-In Check-In & eKYC Verification".to_string(),
                summary: "Verify guest passport or MyKad during arrival.".to_string(),
                category: "front-desk".to_string(),
                role_group: "staff".to_string(),
                tags: vec!["arrival".to_string(), "ekyc".to_string()],
                keywords: vec!["checkin".to_string(), "passport".to_string()],
                body:
                    "Capture guest ID card cleanly without flash glare before assigning room keys."
                        .to_string(),
                synonyms: vec![],
            },
            SearchDocumentInput {
                id: "night-audit-close".to_string(),
                title: "Night Audit Posting & Ledger Close".to_string(),
                summary: "Close daily room revenue, folios, and AR ledger transfers.".to_string(),
                category: "finance".to_string(),
                role_group: "manager".to_string(),
                tags: vec!["audit".to_string(), "folio".to_string()],
                keywords: vec!["night-audit".to_string(), "settlement".to_string()],
                body: "Verify pending checkouts before running daily close.".to_string(),
                synonyms: vec!["日结".to_string()],
            },
            SearchDocumentInput {
                id: "zh-folio-guide".to_string(),
                title: "退房结账与发票打印指南".to_string(),
                summary: "为离店客人生成带二维码的官方电子账单。".to_string(),
                category: "finance".to_string(),
                role_group: "staff".to_string(),
                tags: vec!["退房".to_string(), "发票".to_string()],
                keywords: vec!["账单".to_string()],
                body: "在结账页面点击下载账单PDF，即可生成向量二维码回执。".to_string(),
                synonyms: vec![],
            },
        ]
    }

    #[test]
    fn handles_typos_with_damerau_levenshtein() {
        let index = BuiltSearchIndex::build(&sample_docs());
        // Transposition + typo: "pasport" -> matches "passport", "chcekin" -> "checkin"
        let hits = index.search(&SearchQueryInput {
            query: "pasport".to_string(),
            category: None,
            role_group: None,
            limit: 10,
        });
        assert_eq!(hits.first().map(|h| h.id.as_str()), Some("checkin-walkin"));
    }

    #[test]
    fn expands_cross_lingual_synonyms() {
        let index = BuiltSearchIndex::build(&sample_docs());
        let hits = index.search(&SearchQueryInput {
            query: "resit".to_string(),
            category: None,
            role_group: None,
            limit: 10,
        });
        assert_eq!(
            hits.first().map(|h| h.id.as_str()),
            Some("night-audit-close")
        );
    }

    #[test]
    fn tokenizes_and_ranks_cjk_bigrams() {
        let index = BuiltSearchIndex::build(&sample_docs());
        let hits = index.search(&SearchQueryInput {
            query: "发票打印".to_string(),
            category: None,
            role_group: None,
            limit: 10,
        });
        assert_eq!(hits.first().map(|h| h.id.as_str()), Some("zh-folio-guide"));
    }

    #[test]
    fn filters_by_category_and_role_group() {
        let index = BuiltSearchIndex::build(&sample_docs());
        let hits = index.search(&SearchQueryInput {
            query: "audit".to_string(),
            category: Some("front-desk".to_string()),
            role_group: None,
            limit: 10,
        });
        assert!(hits.is_empty());

        let empty_query = index.search(&SearchQueryInput {
            query: "   ".to_string(),
            category: Some("finance".to_string()),
            role_group: Some("staff".to_string()),
            limit: 10,
        });
        assert_eq!(empty_query.len(), 1);
        assert_eq!(empty_query[0].id, "zh-folio-guide");
    }
}
