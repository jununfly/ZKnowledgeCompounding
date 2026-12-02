//! sB2 (ADR-0022 §四): full Rust port of `LexicalRouter` (`src/zkc/routing.py:169-300`) —
//! signal B for the production capture front door. 拍板 D3 = 全量移植（tokenize 复用既有原语
//! 语义 + idf + 质心 + gate corpus-derived 中点校准 + min_examples_per_class=3 冷启动），
//! 因为生产 capture 的 lexical-only / dual-agree / abstain-disagree 分支依赖真实 fit，
//! 出参化假数据在生产面没有意义。
//!
//! Byte-parity notes（录制纪律）：
//!   * `idf` 的存储顺序无关（Python 侧 `set(toks)` 迭代序是 hash 随机的，但 idf 仅按 token
//!     查找）→ Rust 用 BTreeMap。
//!   * tfidf 向量 / 质心保持「首次出现序」（Python dict 插入序），两侧 norm 求和顺序一致。
//!   * cosine 的公共 token 集取**排序**后求 dot（先例 zkc-routing-tfidf-rs port::cosine）；
//!     Python 侧是 set 迭代序——仅当公共 token ≥3 时两者可能差末位 ulp。口径：ulps 只影响
//!     gate 值（不出契约）与极端边界分支；录制语料设计为公共 token ≤2 的可判定形态。
//!   * gate 值本身**从不穿 stdout 契约**（RoutingResult 只有 track/confidence），calibration
//!     的 ulp 噪声被契约面天然吸收。

use std::collections::BTreeMap;

use serde_json::Value;

pub(crate) const SEED_GATE: f64 = 0.5; // tuning.ROUTING_LEXICAL_CONF_GATE（PLACEHOLDER 冻结值）
pub(crate) const CALIB_MIDPOINT: f64 = 0.5; // tuning.ROUTING_LEXICAL_CALIB_MIDPOINT
const MIN_EXAMPLES_PER_CLASS: usize = 3; // routing.py:191 默认

/// `(text, label)` 语料行；label ∈ {static,dynamic,vague}（vague 仅作负例）。
pub(crate) struct Lexical {
    pub(crate) gate: f64,
    pub(crate) gate_source: &'static str, // "seed" | "corpus-derived"（web_face 摘要用）
    pub(crate) fitted: bool,
    present: bool, // examples 非空 = production lexical_router 非 None
    idf: BTreeMap<String, f64>,
    centroids: Vec<(String, Vec<(String, f64)>)>, // 首次出现序（同 Python dict）
    class_tokens: Vec<(String, Vec<Vec<String>>)>,
}

/// `_tokenize`（routing.py:147/150）：`[a-z0-9]+ | 单个 CJK`，输入先 lower。
/// 语义与 `zkc-routing-tfidf-rs port::tokenize` 一致（该原语已过 replay 钉）。
pub(crate) fn tokenize(text: &str) -> Vec<String> {
    const CJK_LO: char = '\u{4e00}';
    const CJK_HI: char = '\u{9fff}';
    let lowered: String = text.chars().flat_map(char::to_lowercase).collect();
    let mut out = Vec::new();
    let mut run = String::new();
    for ch in lowered.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            run.push(ch);
            continue;
        }
        if !run.is_empty() {
            out.push(std::mem::take(&mut run));
        }
        if (CJK_LO..=CJK_HI).contains(&ch) {
            out.push(ch.to_string());
        }
    }
    if !run.is_empty() {
        out.push(run);
    }
    out
}

/// `_tfidf_vector`（routing.py:154-160）：tf = count/n（n=len(tokens) or 1），乘 idf（缺 0.0）。
/// 返回 (token, value) 首次出现序。
fn tfidf_vector(tokens: &[String], idf: &BTreeMap<String, f64>) -> Vec<(String, f64)> {
    let mut order: Vec<String> = Vec::new();
    let mut counts: BTreeMap<&str, f64> = BTreeMap::new();
    for t in tokens {
        if !counts.contains_key(t.as_str()) {
            order.push(t.clone());
        }
        *counts.entry(t.as_str()).or_insert(0.0) += 1.0;
    }
    let n = if tokens.is_empty() { 1.0 } else { tokens.len() as f64 };
    order
        .into_iter()
        .map(|t| {
            let c = counts[t.as_str()];
            let w = idf.get(&t).copied().unwrap_or(0.0);
            (t, (c / n) * w)
        })
        .collect()
}

/// `_cosine`（routing.py:162-171）。公共 token 排序求 dot（见模块头 parity note）。
fn cosine(a: &[(String, f64)], b: &[(String, f64)]) -> f64 {
    let bmap: BTreeMap<&str, f64> = b.iter().map(|(t, v)| (t.as_str(), *v)).collect();
    let mut common: Vec<&str> = a
        .iter()
        .map(|(t, _)| t.as_str())
        .filter(|t| bmap.contains_key(t))
        .collect();
    if common.is_empty() {
        return 0.0;
    }
    common.sort();
    let amap: BTreeMap<&str, f64> = a.iter().map(|(t, v)| (t.as_str(), *v)).collect();
    let dot: f64 = common.iter().map(|t| amap[*t] * bmap[*t]).sum();
    let na: f64 = a.iter().map(|(_, v)| v * v).sum::<f64>().sqrt();
    let nb: f64 = b.iter().map(|(_, v)| v * v).sum::<f64>().sqrt();
    if na == 0.0 || nb == 0.0 {
        return 0.0;
    }
    dot / (na * nb)
}

impl Lexical {
    /// `LexicalRouter()`（routing.py:191-201）：seed gate、未 fit。
    pub(crate) fn new() -> Self {
        Lexical {
            gate: SEED_GATE,
            gate_source: "seed",
            fitted: false,
            present: false,
            idf: BTreeMap::new(),
            centroids: Vec::new(),
            class_tokens: Vec::new(),
        }
    }

    /// `fit`（routing.py:203-240）。examples: [(text, label)]；vague 仅作负例不参与质心。
    pub(crate) fn fit(mut self, examples: &[(String, String)]) -> Self {
        self.present = !examples.is_empty();
        let mut docs: Vec<Vec<String>> = Vec::new();
        for (text, label) in examples {
            let toks = tokenize(text);
            if toks.is_empty() {
                continue;
            }
            docs.push(toks.clone());
            if label == "static" || label == "dynamic" {
                match self.class_tokens.iter_mut().find(|(l, _)| l == label) {
                    Some((_, group)) => group.push(toks),
                    None => self.class_tokens.push((label.clone(), vec![toks])),
                }
            }
        }

        // df → idf：idf = log((n+1)/(c+1)) + 1.0（routing.py:220-221）。
        let mut df: BTreeMap<&str, i64> = BTreeMap::new();
        for toks in &docs {
            for t in toks.iter().collect::<std::collections::BTreeSet<_>>() {
                *df.entry(t.as_str()).or_insert(0) += 1;
            }
        }
        let n_docs = docs.len() as f64;
        self.idf = df
            .into_iter()
            .map(|(t, c)| (t.to_string(), ((n_docs + 1.0) / (c as f64 + 1.0)).ln() + 1.0))
            .collect();

        // 质心：每类 token 向量求和 / k（routing.py:223-232）。
        self.centroids = Vec::new();
        for (label, group) in &self.class_tokens {
            if group.len() < MIN_EXAMPLES_PER_CLASS {
                continue;
            }
            let mut summed: Vec<(String, f64)> = Vec::new();
            for toks in group {
                for (term, val) in tfidf_vector(toks, &self.idf) {
                    match summed.iter_mut().find(|(t, _)| *t == term) {
                        Some((_, v)) => *v += val,
                        None => summed.push((term, val)),
                    }
                }
            }
            let k = group.len() as f64;
            self.centroids
                .push((label.clone(), summed.into_iter().map(|(t, v)| (t, v / k)).collect()));
        }

        // 自动校准 gate（routing.py:234-238）：仅当语料可分。
        if !self.centroids.is_empty() {
            if let Some(cal) = self.calibrate_gate() {
                self.gate = cal;
                self.gate_source = "corpus-derived";
            }
        }
        self.fitted = !self.centroids.is_empty();
        self
    }

    /// `_calibrate_gate`（routing.py:242-273）：类内/类间相似度中点；类不可分（或单类）→ None
    /// 回退 seed gate。
    fn calibrate_gate(&self) -> Option<f64> {
        let fitted: Vec<&(String, Vec<Vec<String>>)> = self
            .class_tokens
            .iter()
            .filter(|(_, g)| g.len() >= MIN_EXAMPLES_PER_CLASS)
            .collect();
        if fitted.len() < 2 {
            return None;
        }
        let mut in_sims: Vec<f64> = Vec::new();
        let mut out_sims: Vec<f64> = Vec::new();
        for (label, group) in &fitted {
            let centroid = &self.centroids.iter().find(|(l, _)| l == label).unwrap().1;
            for toks in group {
                let vec = tfidf_vector(toks, &self.idf);
                let sim_in = cosine(&vec, centroid);
                let best_out = fitted
                    .iter()
                    .filter(|(other, _)| other != label)
                    .map(|(other, _)| {
                        let oc = &self.centroids.iter().find(|(l, _)| l == other).unwrap().1;
                        cosine(&vec, oc)
                    })
                    .fold(0.0f64, f64::max);
                in_sims.push(sim_in);
                out_sims.push(best_out);
            }
        }
        if in_sims.is_empty() {
            return None;
        }
        let mean_in = in_sims.iter().sum::<f64>() / in_sims.len() as f64;
        let mean_out = out_sims.iter().sum::<f64>() / out_sims.len() as f64;
        if mean_in <= mean_out {
            return None; // 类不可分 → 不强行降门槛，回退 seed
        }
        Some(mean_out + CALIB_MIDPOINT * (mean_in - mean_out))
    }

    /// `predict`（routing.py:279-289）：最佳质心余弦 < gate（或未 fit）→ (None, best_sim)。
    pub(crate) fn predict(&self, text: &str) -> (Option<String>, f64) {
        if !self.fitted {
            return (None, 0.0);
        }
        let vec = tfidf_vector(&tokenize(text), &self.idf);
        let mut best_track: Option<String> = None;
        let mut best_sim = 0.0f64;
        for (label, cen) in &self.centroids {
            let sim = cosine(&vec, cen);
            if sim > best_sim {
                best_track = Some(label.clone());
                best_sim = sim;
            }
        }
        if best_track.is_none() || best_sim < self.gate {
            return (None, best_sim);
        }
        (best_track, best_sim)
    }

    /// 词法信号是否在场（= production `lexical_router is not None`，routing.py:326 判据）。
    /// 语料非空即在场——即使欠拟合（predict 恒 (None,0.0) → abstain-disagree），与
    /// `build_routers`（routing.py:426-428）逐行对齐。
    pub(crate) fn present(&self) -> bool {
        self.present
    }
}

/// `load_lexical_corpus`（routing.py:401-407）：文件缺失/空 → 空表（冷启动）。
pub(crate) fn load_corpus(path: &str) -> Vec<(String, String)> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let text = row.get("text")?.as_str()?.to_string();
            let label = row.get("label")?.as_str()?.to_string();
            Some((text, label))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corpus() -> Vec<(String, String)> {
        // 公共 token ≤2 的可判定形态（模块头 parity note）：类内完全一致短句。
        [
            ("alpha beta gamma", "static"),
            ("alpha beta gamma", "static"),
            ("alpha beta gamma", "static"),
            ("delta epsilon zeta", "dynamic"),
            ("delta epsilon zeta", "dynamic"),
            ("delta epsilon zeta", "dynamic"),
            ("vague row ignored", "vague"),
        ]
        .iter()
        .map(|(t, l)| (t.to_string(), l.to_string()))
        .collect()
    }

    #[test]
    fn tokenize_matches_python_primitive() {
        assert_eq!(tokenize("Alpha 42, 你好"), vec!["alpha", "42", "你", "好"]);
        assert!(tokenize("!!!").is_empty());
    }

    #[test]
    fn fit_calibrates_gate_and_predicts() {
        let lex = Lexical::new().fit(&corpus());
        assert!(lex.fitted);
        assert!(lex.gate > 0.0 && lex.gate < 1.0, "corpus-derived gate: {}", lex.gate);
        let (t, c) = lex.predict("alpha beta");
        assert_eq!(t.as_deref(), Some("static"));
        assert!(c >= lex.gate, "sim {c} must clear gate {}", lex.gate);
        let (t2, _) = lex.predict("delta epsilon");
        assert_eq!(t2.as_deref(), Some("dynamic"));
    }

    #[test]
    fn below_gate_or_unknown_abstains() {
        let lex = Lexical::new().fit(&corpus());
        // 完全无公共 token → sim 0 → (None, 0.0)
        let (t, c) = lex.predict("qqq www eee");
        assert_eq!((t.as_deref(), c), (None, 0.0));
    }

    #[test]
    fn single_class_falls_back_to_seed_gate() {
        let single: Vec<(String, String)> = corpus().into_iter().take(3).collect();
        let lex = Lexical::new().fit(&single);
        assert!(lex.fitted);
        assert_eq!(lex.gate, SEED_GATE, "单类不可校准 → seed gate");
    }

    #[test]
    fn underfit_corpus_is_not_fitted() {
        // 每类 <3 例 → 无质心 → fitted=false（build_routers 场景：有语料但欠拟合）
        let few: Vec<(String, String)> = corpus().into_iter().take(2).collect();
        let lex = Lexical::new().fit(&few);
        assert!(!lex.fitted);
        let (t, c) = lex.predict("alpha beta");
        assert_eq!((t.as_deref(), c), (None, 0.0));
    }

    #[test]
    fn load_corpus_missing_file_is_cold_start() {
        assert!(load_corpus("/nonexistent/corpus.json").is_empty());
    }
}
