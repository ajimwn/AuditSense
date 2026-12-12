use auditsense_shared::{AnalysisMatch, IsoKnowledgeBase, RULES_JSON_EMBEDDED};
use fastembed::{EmbeddingModel, TextEmbedding, TextInitOptions};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

const GENERIC_STOPWORDS: &[&str] = &[
    "information",
    "security",
    "policy",
    "policies",
    "control",
    "controls",
    "management",
    "organization",
    "organizational",
    "system",
    "systems",
    "shall",
    "must",
    "should",
    "appropriate",
    "relevant",
    "established",
    "implemented",
    "defined",
    "maintained",
    "process",
    "processes",
    "procedures",
    "procedure",
    "associated",
    "protection",
    "ensure",
    "based",
    "with",
    "from",
    "into",
    "their",
    "other",
    "using",
    "used",
];

struct RuleEntry {
    id: String,
    title: String,
    description: String,
    theme: String,
    keywords_lower: Vec<String>,
    distinctive_tokens: HashSet<String>,
    suggested_evidence: String,
}

struct MatchCandidate {
    confidence: i32,
    raw_score: f32,
    excerpts: Vec<String>,
    matched_keywords: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct RuleEmbeddingCache {
    rules_hash: u64,
    control_count: usize,
    embeddings: Vec<Vec<f32>>,
}

pub struct SemanticEngine {
    model: TextEmbedding,
    model_key: &'static str,
    is_bge_model: bool,
    rules: Vec<RuleEntry>,
    rule_embeddings: Vec<Vec<f32>>,
    non_ascii_re: Regex,
    horiz_ws_re: Regex,
    clause_ref_re: Regex,
}

fn resolve_embedding_model_from_str(raw: &str) -> (&'static str, EmbeddingModel, bool) {
    match raw.trim().to_ascii_lowercase().as_str() {
        "bge-small" | "bge-small-en-v1.5" => ("bge-small", EmbeddingModel::BGESmallENV15, true),
        "bge-small-q" | "bge-small-en-v1.5-q" => {
            ("bge-small-q", EmbeddingModel::BGESmallENV15Q, true)
        }
        "bge-base" | "bge-base-en-v1.5" => ("bge-base", EmbeddingModel::BGEBaseENV15, true),
        "bge-large" | "bge-large-en-v1.5" => ("bge-large", EmbeddingModel::BGELargeENV15, true),
        _ => ("all-minilm-l6-v2", EmbeddingModel::AllMiniLML6V2, false),
    }
}

fn resolve_embedding_model() -> (&'static str, EmbeddingModel, bool) {
    let raw = std::env::var("AUDITSENSE_EMBEDDING_MODEL").unwrap_or_default();
    resolve_embedding_model_from_str(&raw)
}

fn resolve_fastembed_cache_dir() -> PathBuf {
    match std::env::var("FASTEMBED_CACHE_DIR") {
        Ok(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
        _ => {
            let local = PathBuf::from(".fastembed_cache");
            if local.join("models--Qdrant--all-MiniLM-L6-v2-onnx").exists() {
                return local;
            }
            let workspace_root = PathBuf::from("../../.fastembed_cache");
            if workspace_root.exists() {
                return workspace_root;
            }
            local
        }
    }
}

fn fnv1a_64(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in data {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

impl SemanticEngine {
    pub fn initialize() -> Result<Self, String> {
        let json_str = match std::env::var("ISO_RULES_PATH") {
            Ok(path) if !path.trim().is_empty() => fs::read_to_string(&path)
                .map_err(|e| format!("Failed to read ISO_RULES_PATH ({path}): {e}"))?,
            _ => RULES_JSON_EMBEDDED.to_string(),
        };
        let rules_hash = fnv1a_64(json_str.as_bytes());

        let kb: IsoKnowledgeBase =
            serde_json::from_str(&json_str).map_err(|e| format!("Invalid ISO rules JSON: {e}"))?;

        let stopwords: HashSet<&str> = GENERIC_STOPWORDS.iter().copied().collect();
        let mut rules = Vec::with_capacity(93);
        let mut rule_texts = Vec::with_capacity(93);

        for theme in kb.themes {
            let theme_name = theme.name;
            for control in theme.controls {
                let kw_joined = control.keywords.join(", ");
                let corpus_text = format!(
                    "ISO 27001 Annex A Control {} ({}) - {}: {} Key domain concepts: {}. Expected audit evidence: {}",
                    control.id,
                    theme_name,
                    control.title,
                    control.description,
                    kw_joined,
                    control.suggested_evidence
                );
                rule_texts.push(corpus_text);

                let keywords_lower: Vec<String> = control
                    .keywords
                    .iter()
                    .map(|k| k.to_lowercase())
                    .filter(|k| !k.trim().is_empty())
                    .collect();

                let mut distinctive_tokens = HashSet::new();
                for token in tokenize_words(&control.title) {
                    if token.len() >= 4 && !stopwords.contains(token.as_str()) {
                        distinctive_tokens.insert(token);
                    }
                }
                for kw in &keywords_lower {
                    if !kw.contains(' ') && kw.len() >= 3 && !stopwords.contains(kw.as_str()) {
                        distinctive_tokens.insert(kw.clone());
                    }
                }

                rules.push(RuleEntry {
                    id: control.id,
                    title: control.title,
                    description: control.description,
                    theme: theme_name.clone(),
                    keywords_lower,
                    distinctive_tokens,
                    suggested_evidence: control.suggested_evidence,
                });
            }
        }

        let (model_key, model_variant, is_bge_model) = resolve_embedding_model();
        let cache_dir = resolve_fastembed_cache_dir();
        let _ = fs::create_dir_all(&cache_dir);

        tracing::info!(
            "Initializing local S-BERT/semantic engine (model={model_key}, cache_dir={})...",
            cache_dir.display()
        );
        let mut model = TextEmbedding::try_new(
            TextInitOptions::new(model_variant)
                .with_cache_dir(cache_dir.clone())
                .with_show_download_progress(true),
        )
        .map_err(|e| format!("Failed to initialize embedding model ({model_key}): {e}"))?;

        let emb_cache_path =
            cache_dir.join(format!("iso27001_rule_embeddings_{model_key}.json"));
        let cached_embeddings = fs::read_to_string(&emb_cache_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<RuleEmbeddingCache>(&raw).ok())
            .filter(|c| {
                c.rules_hash == rules_hash
                    && c.control_count == rules.len()
                    && c.embeddings.len() == rules.len()
            })
            .map(|c| c.embeddings);

        let rule_embeddings = if let Some(embeddings) = cached_embeddings {
            tracing::info!(
                "Loaded cached embeddings for {} controls from {}",
                rules.len(),
                emb_cache_path.display()
            );
            embeddings
        } else {
            let raw_rule_embeddings = model
                .embed(rule_texts, Some(32))
                .map_err(|e| format!("Failed to embed ISO 27001 rule corpus: {e}"))?;

            let embeddings: Vec<Vec<f32>> = raw_rule_embeddings
                .into_iter()
                .map(l2_normalize)
                .collect();

            let cache_payload = RuleEmbeddingCache {
                rules_hash,
                control_count: rules.len(),
                embeddings: embeddings.clone(),
            };
            if let Ok(serialized) = serde_json::to_string(&cache_payload) {
                let tmp_path = emb_cache_path.with_extension("json.tmp");
                if fs::write(&tmp_path, serialized).is_ok() {
                    let _ = fs::rename(&tmp_path, &emb_cache_path);
                }
            }
            embeddings
        };

        tracing::info!(
            "AuditSense Local SemanticEngine ({model_key}) ready with {} ISO 27001:2022 controls.",
            rules.len()
        );

        Ok(Self {
            model,
            model_key,
            is_bge_model,
            rules,
            rule_embeddings,
            non_ascii_re: Regex::new(r"[^\x20-\x7E\n\r\t]+").unwrap(),
            horiz_ws_re: Regex::new(r"[ \t]+").unwrap(),
            clause_ref_re: Regex::new(r"(?i)\b(?:A\.)?([5-8]\.(?:[1-9]|[12][0-9]|3[0-7]))\b")
                .unwrap(),
        })
    }

    pub fn model_name(&self) -> &'static str {
        self.model_key
    }

    pub fn analyze_policy(&mut self, user_text: &str) -> Result<Vec<AnalysisMatch>, String> {
        if user_text.trim().is_empty() {
            return Ok(Vec::new());
        }

        let ascii_clean = self.non_ascii_re.replace_all(user_text, " ");
        let segments = build_analysis_segments(&ascii_clean, &self.horiz_ws_re);
        if segments.is_empty() {
            return Ok(Vec::new());
        }

        let queries: Vec<String> = if self.is_bge_model {
            let instruction = "Represent this sentence for searching relevant passages: ";
            segments
                .iter()
                .map(|seg| format!("{instruction}{seg}"))
                .collect()
        } else {
            segments.clone()
        };

        let seg_embeddings = self
            .model
            .embed(queries, Some(32))
            .map_err(|e| format!("Failed to encode policy segments: {e}"))?;

        let mut best_matches: HashMap<String, MatchCandidate> = HashMap::new();

        for (seg_idx, raw_emb) in seg_embeddings.into_iter().enumerate() {
            let query_emb = l2_normalize(raw_emb);
            let seg_text = &segments[seg_idx];
            let seg_lower = seg_text.to_lowercase();
            let seg_tokens: HashSet<String> = tokenize_words(&seg_lower).into_iter().collect();

            let cited_clauses: HashSet<String> = self
                .clause_ref_re
                .captures_iter(seg_text)
                .filter_map(|cap| cap.get(1).map(|m| m.as_str().to_string()))
                .collect();

            let mut scored_rules: Vec<(usize, f32, f32, Vec<String>)> = self
                .rules
                .iter()
                .enumerate()
                .map(|(rule_idx, rule)| {
                    let sem_score = dot_product(&query_emb, &self.rule_embeddings[rule_idx]);
                    let (kw_boost, matched_kws) =
                        compute_lexical_boost(rule, &seg_lower, &seg_tokens);
                    let cite_boost = if cited_clauses.contains(&rule.id) {
                        0.22
                    } else {
                        0.0
                    };
                    let combined = sem_score + kw_boost + cite_boost;
                    (rule_idx, combined, sem_score, matched_kws)
                })
                .collect();

            scored_rules.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

            let top_combined = scored_rules.first().map(|x| x.1).unwrap_or(0.0);

            // Inspect top 3 candidates per segment so multi-topic clauses map accurately
            for (rank, (rule_idx, combined, sem_score, matched_kws)) in
                scored_rules.into_iter().take(3).enumerate()
            {
                let rule = &self.rules[rule_idx];
                let explicitly_cited = cited_clauses.contains(&rule.id);

                // Strict quality gates tuned per embedding model family to eliminate noisy false positives
                if !explicitly_cited {
                    if self.is_bge_model {
                        if sem_score < 0.53 || combined < 0.58 {
                            continue;
                        }
                        if rank > 0 && (combined < 0.63 || top_combined - combined > 0.055) {
                            continue;
                        }
                    } else {
                        if sem_score < 0.36 || combined < 0.42 {
                            continue;
                        }
                        if rank > 0 && (combined < 0.48 || top_combined - combined > 0.06) {
                            continue;
                        }
                    }
                }

                let confidence = calibrate_confidence(
                    combined,
                    sem_score,
                    !matched_kws.is_empty(),
                    self.is_bge_model,
                );

                let entry = best_matches
                    .entry(rule.id.clone())
                    .or_insert_with(|| MatchCandidate {
                        confidence,
                        raw_score: combined,
                        excerpts: Vec::new(),
                        matched_keywords: Vec::new(),
                    });

                if combined > entry.raw_score {
                    entry.raw_score = combined;
                    entry.confidence = confidence;
                } else if confidence > entry.confidence {
                    entry.confidence = confidence;
                }

                if entry.excerpts.len() < 2
                    && !entry
                        .excerpts
                        .iter()
                        .any(|ex| ex.contains(seg_text) || seg_text.contains(ex))
                {
                    entry.excerpts.push(seg_text.clone());
                }

                for kw in matched_kws {
                    if !entry.matched_keywords.contains(&kw) && entry.matched_keywords.len() < 5 {
                        entry.matched_keywords.push(kw);
                    }
                }
            }
        }

        let mut final_results: Vec<AnalysisMatch> = best_matches
            .into_iter()
            .filter_map(|(clause_id, cand)| {
                let rule = self.rules.iter().find(|r| r.id == clause_id)?;
                // Slight multi-evidence reinforcement (+2% when multiple distinct clauses support the control)
                let final_conf = if cand.excerpts.len() > 1 {
                    (cand.confidence + 2).min(98)
                } else {
                    cand.confidence
                };

                let kw_note = if cand.matched_keywords.is_empty() {
                    String::new()
                } else {
                    format!(" Key domain signals: {}.", cand.matched_keywords.join(", "))
                };

                let reasoning = if final_conf >= 80 {
                    format!(
                        "High Alignment ({final_conf}%): Direct semantic and domain-term correlation with ISO 27001:2022 Control {} ({}).{}",
                        rule.id, rule.title, kw_note
                    )
                } else if final_conf >= 55 {
                    format!(
                        "Moderate Alignment ({final_conf}%): Partial policy coverage detected for Control {} ({}); verify operational implementation details.{}",
                        rule.id, rule.title, kw_note
                    )
                } else {
                    format!(
                        "Potential Alignment ({final_conf}%): Topical overlap detected with Control {} ({}); manual auditor verification advised.{}",
                        rule.id, rule.title, kw_note
                    )
                };

                let combined_evidence = cand.excerpts.join(" | ");
                let excerpt_preview: String = combined_evidence.chars().take(180).collect();
                let ellipsis = if combined_evidence.chars().count() > 180 {
                    "..."
                } else {
                    ""
                };

                let justification = format!(
                    "AI policy coverage match ({final_conf}% confidence — operational evidence pending) for ISO 27001:2022 {} — {}. Policy excerpt: \"{}{}\"",
                    rule.id, rule.title, excerpt_preview, ellipsis
                );

                Some(AnalysisMatch {
                    matched_clause: rule.id.clone(),
                    theme: rule.theme.clone(),
                    confidence: final_conf,
                    description: format!("{}: {}", rule.title, rule.description),
                    reasoning,
                    evidence: combined_evidence,
                    justification,
                    suggested_evidence: rule.suggested_evidence.clone(),
                })
            })
            .collect();

        final_results.sort_by(|a, b| {
            b.confidence
                .cmp(&a.confidence)
                .then_with(|| a.matched_clause.cmp(&b.matched_clause))
        });
        Ok(final_results)
    }

    pub fn verify_evidence_for_clause(
        &mut self,
        clause_id: &str,
        evidence_text: &str,
    ) -> Result<(i32, String), String> {
        let rule_idx = self
            .rules
            .iter()
            .position(|r| r.id == clause_id)
            .ok_or_else(|| format!("Unknown ISO 27001 clause: {clause_id}"))?;

        let ascii_clean = self.non_ascii_re.replace_all(evidence_text, " ");
        let segments = build_analysis_segments(&ascii_clean, &self.horiz_ws_re);
        if segments.is_empty() {
            return Ok((
                50,
                "Brief text artifact attached; manual auditor review recommended.".to_string(),
            ));
        }

        let queries: Vec<String> = if self.is_bge_model {
            let instruction = "Represent this sentence for searching relevant passages: ";
            segments
                .iter()
                .take(16)
                .map(|seg| format!("{instruction}{seg}"))
                .collect()
        } else {
            segments.iter().take(16).cloned().collect()
        };

        let embeddings = self
            .model
            .embed(queries, Some(16))
            .map_err(|e| format!("Failed to embed evidence text: {e}"))?;

        let mut best_combined = 0.0f32;
        let mut best_sem = 0.0f32;
        let mut any_kw = false;

        for (i, raw_emb) in embeddings.into_iter().enumerate() {
            let q = l2_normalize(raw_emb);
            let seg_lower = segments[i].to_lowercase();
            let seg_tokens: HashSet<String> = tokenize_words(&seg_lower).into_iter().collect();
            let sem = dot_product(&q, &self.rule_embeddings[rule_idx]);
            let (kw_boost, kws) = compute_lexical_boost(&self.rules[rule_idx], &seg_lower, &seg_tokens);
            let combined = sem + kw_boost;
            if combined > best_combined {
                best_combined = combined;
                best_sem = sem;
                any_kw = !kws.is_empty();
            }
        }

        let conf = calibrate_confidence(best_combined, best_sem, any_kw, self.is_bge_model);
        let rule = &self.rules[rule_idx];
        let feedback = if conf >= 75 {
            format!(
                "Strong evidence alignment ({conf}%) with Control {} ({}).",
                rule.id, rule.title
            )
        } else if conf >= 55 {
            format!(
                "Moderate relevance ({conf}%) to Control {}; consider supplementing with operational logs.",
                rule.id
            )
        } else {
            format!(
                "Low semantic overlap ({conf}%) with Control {}; verify the correct artifact was uploaded.",
                rule.id
            )
        };

        Ok((conf, feedback))
    }
}

fn build_analysis_segments(text: &str, horiz_ws_re: &Regex) -> Vec<String> {
    let mut atomic_sentences: Vec<String> = Vec::new();

    for raw_line in text.lines() {
        let trimmed = horiz_ws_re.replace_all(raw_line.trim(), " ");
        let stripped = trimmed
            .trim_start_matches(|c: char| c == '-' || c == '*' || c == '•')
            .trim();
        if stripped.is_empty() {
            continue;
        }

        let line_sents = split_sentences(stripped);
        for sent in line_sents {
            let word_count = sent.split_whitespace().count();
            if word_count >= 4 {
                // Cap overly long run-on blocks into ~90-word slices
                if word_count > 100 {
                    let words: Vec<&str> = sent.split_whitespace().collect();
                    for chunk in words.chunks(80) {
                        if chunk.len() >= 4 {
                            atomic_sentences.push(chunk.join(" "));
                        }
                    }
                } else {
                    atomic_sentences.push(sent.to_string());
                }
            }
        }
    }

    if atomic_sentences.is_empty() {
        let fallback = horiz_ws_re.replace_all(text.trim(), " ").to_string();
        if fallback.split_whitespace().count() >= 3 {
            return vec![fallback];
        }
        return Vec::new();
    }

    let mut segments = atomic_sentences.clone();

    // Add 2-sentence sliding windows for multi-sentence context (capped at 95 words)
    if atomic_sentences.len() >= 2 && atomic_sentences.len() <= 80 {
        for pair in atomic_sentences.windows(2) {
            let combined = format!("{} {}", pair[0], pair[1]);
            if combined.split_whitespace().count() <= 95 {
                segments.push(combined);
            }
        }
    }

    segments
}

fn compute_lexical_boost(
    rule: &RuleEntry,
    seg_lower: &str,
    seg_tokens: &HashSet<String>,
) -> (f32, Vec<String>) {
    let mut matched = Vec::new();
    let mut score = 0.0f32;

    for kw in &rule.keywords_lower {
        if kw.contains(' ') {
            if seg_lower.contains(kw.as_str()) {
                score += 0.055;
                matched.push(kw.clone());
            }
        } else if seg_tokens.contains(kw.as_str()) {
            score += 0.04;
            matched.push(kw.clone());
        }
    }

    let mut token_hits = 0usize;
    for dt in &rule.distinctive_tokens {
        if seg_tokens.contains(dt.as_str()) {
            token_hits += 1;
        }
    }
    if token_hits > 0 {
        score += (token_hits as f32 * 0.025).min(0.06);
    }

    (score.min(0.14), matched)
}

fn calibrate_confidence(
    combined: f32,
    sem_score: f32,
    has_keyword_hit: bool,
    is_bge_model: bool,
) -> i32 {
    let base = if is_bge_model {
        // BGE cosine scores for strong policy matches typically land in 0.62..0.84;
        // combined (with lexical signal) lands in 0.58..0.95.
        if combined >= 0.76 {
            80.0 + ((combined - 0.76) / 0.18) * 17.0
        } else if combined >= 0.64 {
            62.0 + ((combined - 0.64) / 0.12) * 18.0
        } else if combined >= 0.55 {
            48.0 + ((combined - 0.55) / 0.09) * 14.0
        } else {
            (sem_score * 82.0).max(25.0)
        }
    } else {
        // S-BERT all-MiniLM-L6-v2 cosine scores typically span 0.36..0.78;
        // combined (with lexical signal) lands in 0.40..0.90.
        if combined >= 0.62 {
            80.0 + ((combined - 0.62) / 0.25) * 17.0
        } else if combined >= 0.48 {
            62.0 + ((combined - 0.48) / 0.14) * 18.0
        } else if combined >= 0.38 {
            48.0 + ((combined - 0.38) / 0.10) * 14.0
        } else {
            (sem_score * 105.0).max(25.0)
        }
    };

    let bonus = if has_keyword_hit
        && ((is_bge_model && sem_score >= 0.60) || (!is_bge_model && sem_score >= 0.40))
    {
        3.0
    } else {
        0.0
    };

    (base + bonus).round().clamp(30.0, 98.0) as i32
}

fn tokenize_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .map(|s| s.trim_matches('-').to_string())
        .filter(|s| s.len() >= 2)
        .collect()
}

fn split_sentences(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut sentences = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if (b == b'.' || b == b'!' || b == b'?' || b == b';')
            && i + 1 < bytes.len()
            && bytes[i + 1].is_ascii_whitespace()
        {
            // Avoid splitting inside numeric clause IDs like "5.1" or "8.24" (handled since next char is whitespace, not digit)
            let slice = text[start..=i].trim();
            if !slice.is_empty() {
                sentences.push(slice);
            }
            let mut next = i + 1;
            while next < bytes.len() && bytes[next].is_ascii_whitespace() {
                next += 1;
            }
            start = next;
            i = next;
            continue;
        }
        i += 1;
    }

    if start < text.len() {
        let tail = text[start..].trim();
        if !tail.is_empty() {
            sentences.push(tail);
        }
    }

    sentences
}

fn l2_normalize(v: Vec<f32>) -> Vec<f32> {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        v.into_iter().map(|x| x / norm).collect()
    } else {
        v
    }
}

fn dot_product(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_sentences_preserving_punctuation() {
        let input = "First policy sentence here. Second sentence! Third one? Tail";
        let sents = split_sentences(input);
        assert_eq!(
            sents,
            vec![
                "First policy sentence here.",
                "Second sentence!",
                "Third one?",
                "Tail"
            ]
        );
    }

    #[test]
    fn builds_granular_segments_from_bullets_and_paragraphs() {
        let re = Regex::new(r"[ \t]+").unwrap();
        let text = "- All users must enable MFA for remote login.\n- Sensitive data is encrypted with AES-256.";
        let segs = build_analysis_segments(text, &re);
        assert!(segs.len() >= 2);
        assert!(segs[0].contains("MFA"));
        assert!(segs[1].contains("AES-256"));
    }

    #[test]
    fn normalizes_vectors_and_computes_cosine() {
        let a = l2_normalize(vec![3.0, 4.0]);
        let b = l2_normalize(vec![3.0, 4.0]);
        assert!((dot_product(&a, &b) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn model_resolution_defaults_to_all_minilm_l6_v2() {
        let (key, variant, is_bge) = resolve_embedding_model_from_str("");
        assert_eq!(key, "all-minilm-l6-v2");
        assert!(matches!(variant, EmbeddingModel::AllMiniLML6V2));
        assert!(!is_bge);

        let (bge_key, _, bge_flag) = resolve_embedding_model_from_str("bge-small");
        assert_eq!(bge_key, "bge-small");
        assert!(bge_flag);
    }

    #[test]
    fn calibrate_confidence_scales_sbert_scores() {
        let low = calibrate_confidence(0.40, 0.38, false, false);
        let high = calibrate_confidence(0.75, 0.65, true, false);
        assert!(low >= 48 && low < 65);
        assert!(high >= 88 && high <= 98);
    }
}
