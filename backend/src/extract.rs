//! Local, column-oriented extraction. A preferred format is a hint, not a
//! reason to throw away a value which is recoverable from the source.
use crate::{
    process::{Derived, valid_value},
    spec::Transform,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, sync::LazyLock};
pub type Inputs = BTreeMap<String, Vec<String>>;
pub type Evidence = BTreeMap<String, Hint>;
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Hint {
    pub source: String,
    pub review: bool,
    pub options: Vec<String>,
}
#[derive(Default, Debug)]
pub struct Extraction {
    pub values: Derived,
    pub hints: Evidence,
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Shape {
    Person,
    Code,
    Phone,
    Email,
    Class,
    Date,
    Other,
}

static TOKENS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[a-zA-Z0-9０-９]+|[\p{Han}·]+").unwrap());
static MAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[a-z0-9_+.-]+@[a-z0-9.-]+\.[a-z]{2,}").unwrap());
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:19|20)[0-9]{2}[-./年]?[01]?[0-9][-./月]?[0-3]?[0-9]日?").unwrap()
});
static CLASS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[一二三四五六七八九十百0-9０-９A-Za-z]+班").unwrap());
static LATIN_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b[A-Z][a-zA-Z'-]{1,24}(?:[ ]+[A-Z][a-zA-Z'-]{1,24}){1,3}\b").unwrap()
});
static PERSON: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[\p{Han}·]{2,10}|[a-zA-Z][a-zA-Z .'-]{1,75})$").unwrap());
fn shape(key: &str) -> Shape {
    let s = key.to_lowercase().replace([' ', '_', '-'], "");
    if [
        "姓名",
        "名字",
        "作者",
        "负责人",
        "联系人",
        "学生名",
        "选手名",
        "name",
        "studentname",
        "fullname",
    ]
    .iter()
    .any(|k| s.ends_with(k))
    {
        Shape::Person
    } else if [
        "手机",
        "手机号",
        "电话号码",
        "电话",
        "联系电话",
        "手机号码",
        "tel",
        "phone",
        "mobile",
    ]
    .contains(&s.as_str())
    {
        Shape::Phone
    } else if ["邮箱", "邮件", "email", "电子邮件"]
        .iter()
        .any(|k| s.ends_with(k))
    {
        Shape::Email
    } else if [
        "学号",
        "学籍号",
        "工号",
        "编号",
        "考号",
        "代码",
        "编码",
        "订单号",
        "序号",
        "条码",
        "id",
        "studentno",
        "studentnumber",
    ]
    .iter()
    .any(|k| s.ends_with(k))
    {
        Shape::Code
    } else if s.ends_with("日期") || s == "date" {
        Shape::Date
    } else if s.ends_with("班级") || s == "class" {
        Shape::Class
    } else {
        Shape::Other
    }
}
fn digit(c: char) -> bool {
    c.is_ascii_digit() || ('０'..='９').contains(&c)
}
fn compatible(kind: Shape, v: &str) -> bool {
    if !valid_value(v) {
        return false;
    }
    match kind {
        Shape::Person => {
            PERSON.is_match(v)
                && ![
                    "简历",
                    "作业",
                    "课程作业",
                    "实验报告",
                    "作品",
                    "文档",
                    "报告",
                    "测试",
                    "副本",
                    "最终版",
                    "提交",
                    "源文件",
                    "姓名",
                    "学号",
                    "附件",
                    "课程",
                    "课程报告",
                    "课后作业",
                    "原件",
                    "文件",
                    "个人简历",
                    "试卷",
                    "照片",
                    "实践报告",
                    "项目",
                    "材料",
                    "论文",
                ]
                .contains(&v)
                && !v.ends_with(['班', '组', '系'])
                && !["学号", "姓名", "编号", "班级", "作业", "报告"]
                    .iter()
                    .any(|key| v.contains(key))
                && ![
                    "file",
                    "copy",
                    "final",
                    "demo",
                    "test",
                    "scan",
                    "draft",
                    "paper",
                    "report",
                    "project",
                    "photo",
                    "resume",
                    "unknown",
                    "homework",
                    "assignment",
                    "name",
                    "id",
                ]
                .contains(&v.to_ascii_lowercase().as_str())
                && !v.ends_with("学院")
                && !v.ends_with("专业")
        }
        Shape::Code => {
            v.chars().any(digit)
                && v.chars()
                    .all(|c| digit(c) || c.is_ascii_alphabetic() || "._-".contains(c))
        }
        Shape::Phone => {
            v.chars().filter(|c| digit(*c)).count() >= 7
                && v.chars().all(|c| digit(c) || " +-()".contains(c))
        }
        Shape::Email => MAIL.find(v).is_some_and(|m| m.as_str() == v),
        Shape::Date => DATE.find(v).is_some_and(|m| m.as_str() == v),
        Shape::Class => CLASS.is_match(v) || v.chars().all(digit),
        Shape::Other => true,
    }
}
#[derive(Default)]
struct Candidate {
    score: u8,
    source: &'static str,
    support: usize,
    last: usize,
    direct: bool,
}

#[derive(Default)]
struct Votes {
    options: BTreeMap<String, Candidate>,
    sample: usize,
}
impl Votes {
    fn add(&mut self, kind: Shape, v: &str, score: u8, note: &'static str) {
        let v = v.trim();
        if !compatible(kind, v) {
            return;
        }
        if self.options.len() >= 64 && !self.options.contains_key(v) && score < 90 {
            return;
        }
        let entry = self.options.entry(v.into()).or_default();
        // A template, a token and a label in the same input count only once.
        if entry.last != self.sample {
            entry.support += 1;
            entry.last = self.sample;
        }
        if score > entry.score {
            entry.score = score;
            entry.source = note;
        }
    }
    fn best(self) -> (Option<String>, Hint) {
        let mut items = self.options.into_iter().collect::<Vec<_>>();
        items
            .sort_by_key(|(_, v)| std::cmp::Reverse((v.score >= 80, v.direct, v.support, v.score)));
        let Some((value, best)) = items.first() else {
            return (
                None,
                Hint {
                    source: "未找到明确值".into(),
                    review: true,
                    options: vec![],
                },
            );
        };
        // A perfect match in one file cannot resolve a different, equally
        // credible identifier in another file in the same submission.
        let conflict = items.get(1).is_some_and(|(_, v)| v.score >= 80);
        let review = conflict || best.score < 80;
        let source = if conflict {
            "多个候选，请确认"
        } else if review {
            "推测值，请确认"
        } else if best.direct {
            "填写内容"
        } else if best.support > 1 {
            "多处一致"
        } else {
            best.source
        };
        (
            Some(value.clone()),
            Hint {
                source: source.into(),
                review,
                options: items.into_iter().take(5).map(|(val, _)| val).collect(),
            },
        )
    }
}
fn split(s: &str) -> Vec<&str> {
    s.split(|c: char| c.is_whitespace() || "-_—–＝=：:，,、；;|/（）()【】[]＋+．.".contains(c))
        .filter(|s| !s.is_empty())
        .collect()
}
fn template(pattern: &str, value: &str) -> Option<Derived> {
    let mut text = value;
    let mut rest = pattern;
    let mut result = Derived::new();
    while let Some((prefix, tail)) = rest.split_once('{') {
        text = text.strip_prefix(prefix)?;
        let (key, next) = tail.split_once('}')?;
        let separator = next.split('{').next()?;
        if next.starts_with('{') {
            return None;
        }
        let found = if next.contains('{') {
            let (v, after) = text.split_once(separator)?;
            if after.contains(separator) && !next[separator.len()..].contains(separator) {
                return None;
            }
            v
        } else {
            text.strip_suffix(separator)?
        };
        if !valid_value(found) || result.insert(key.into(), found.trim().into()).is_some() {
            return None;
        }
        text = &text[found.len()..];
        rest = next;
    }
    (text == rest).then_some(result)
}
fn trim_context(mut v: &str) -> &str {
    for label in [
        "学生姓名",
        "姓名",
        "提交人",
        "作者",
        "联系人",
        "学生",
        "班级",
    ] {
        v = v.strip_prefix(label).unwrap_or(v);
    }
    for label in [
        "学号",
        "姓名",
        "工号",
        "班级",
        "的作业",
        "课程作业",
        "实验报告",
        "作业",
        "报告",
    ] {
        v = v.strip_suffix(label).unwrap_or(v);
    }
    if let Some((_, name)) = v.rsplit_once('班')
        && name.chars().count() >= 2
    {
        return name;
    }
    v
}
fn label_value<'a>(text: &'a str, kind: Shape, targets: &[String]) -> &'a str {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || "：:=＝-".contains(c));
    let mut end = text.len();
    for key in targets {
        if let Some(pos) = text.find(key) {
            end = end.min(pos);
        }
    }
    let first = text[..end]
        .split(|c: char| c.is_whitespace() || "，,;；|、_【】()（）".contains(c))
        .next()
        .unwrap_or("");
    match kind {
        Shape::Person => first.split(['-', '=', '＝']).next().unwrap_or(""),
        Shape::Code
            if first.contains('-')
                && first
                    .split('-')
                    .any(|s| s.contains(|c: char| !c.is_ascii() && !digit(c))) =>
        {
            first.split('-').next().unwrap_or("")
        }
        _ => first,
    }
}
fn matches<'a>(kind: Shape, s: &'a str, key: &str) -> Vec<&'a str> {
    match kind {
        Shape::Other => vec![],
        Shape::Class | Shape::Date | Shape::Email => {
            let regex = match kind {
                Shape::Class => &*CLASS,
                Shape::Date => &*DATE,
                _ => &*MAIL,
            };
            regex.find_iter(s).map(|m| m.as_str()).take(30).collect()
        }
        Shape::Person | Shape::Code | Shape::Phone => TOKENS
            .find_iter(s)
            .take(128)
            .filter_map(|m| {
                let mut v = m.as_str().strip_prefix(key).unwrap_or(m.as_str());
                if kind == Shape::Person {
                    v = trim_context(v);
                    if (v.chars().count() > 5 && !v.contains('·') && !v.is_ascii())
                        || (v.is_ascii() && v.len() > 25)
                    {
                        return None;
                    }
                } else if v.chars().filter(|c| digit(*c)).count() < 3 {
                    return None;
                }
                compatible(kind, v).then_some(v)
            })
            .collect(),
    }
}
fn fields(pattern: &str) -> Vec<&str> {
    pattern
        .split('{')
        .skip(1)
        .filter_map(|x| x.split_once('}').map(|p| p.0))
        .collect()
}
// Identifiers must be whole digit sequences. A provider returning a JSON
// number must not turn "00089" into a second candidate "89".
fn grounded(kind: Shape, materials: &Inputs, value: &str) -> bool {
    if !compatible(kind, value) {
        return false;
    }
    materials.values().flatten().any(|s| {
        if !matches!(kind, Shape::Code | Shape::Phone) {
            return s.contains(value);
        }
        s.match_indices(value).any(|(pos, _)| {
            !s[..pos].chars().next_back().is_some_and(digit)
                && !s[pos + value.len()..].chars().next().is_some_and(digit)
        })
    })
}
impl Extraction {
    pub fn local(rule: &Transform, inputs: &Inputs) -> Self {
        let mut out = Self::default();
        if !rule.literal {
            return out;
        }
        let pattern = rule.prompt.strip_prefix("模板 ").unwrap_or("").trim();
        let ordered = fields(pattern);
        let n_codes = rule
            .targets
            .iter()
            .filter(|k| shape(k) == Shape::Code)
            .count();
        let n_names = rule
            .targets
            .iter()
            .filter(|k| shape(k) == Shape::Person)
            .count();
        let mut votes = rule
            .targets
            .iter()
            .map(|k| (k.as_str(), Votes::default()))
            .collect::<BTreeMap<_, _>>();
        for (field, values) in inputs {
            for s in values {
                if s.trim().is_empty() {
                    continue;
                }
                let exact = template(pattern, s);
                let parts = split(s);
                let nearby_id = parts
                    .iter()
                    .any(|v| v.chars().filter(|c| digit(*c)).count() >= 4);
                for (key, vote) in &mut votes {
                    let key = *key;
                    let kind = shape(key);
                    vote.sample += 1;
                    if shape(field) == kind && kind != Shape::Other && compatible(kind, s) {
                        vote.add(kind, s, 100, "填写内容");
                        if let Some(entry) = vote.options.get_mut(s.trim()) {
                            entry.direct = true;
                        }
                        continue;
                    }
                    if let Some(v) = exact.as_ref().and_then(|a| a.get(key))
                        && compatible(kind, v)
                    {
                        vote.add(kind, v, 100, "模板匹配");
                        continue;
                    }
                    let mut labelled = false;
                    for (pos, matched) in s.match_indices(key).take(12) {
                        let value = label_value(&s[pos + matched.len()..], kind, &rule.targets);
                        if compatible(kind, value) {
                            vote.add(kind, value, 100, "字段标签");
                            labelled = true;
                        }
                    }
                    if labelled {
                        continue;
                    }
                    if let Some(index) = ordered.iter().position(|k| *k == key)
                        && ordered.len() == parts.len()
                    {
                        let score = if kind == Shape::Other { 72 } else { 86 };
                        vote.add(kind, parts[index], score, "分隔符匹配")
                    }
                    if kind == Shape::Person {
                        for name in LATIN_NAME.find_iter(s).take(8) {
                            vote.add(
                                kind,
                                name.as_str(),
                                if nearby_id && n_names == 1 { 85 } else { 76 },
                                "姓名组合",
                            );
                        }
                    }
                    let candidates = matches(kind, s, key);
                    let has_long_code = kind == Shape::Code
                        && candidates
                            .iter()
                            .any(|v| v.chars().filter(|c| digit(*c)).count() >= 5);
                    for candidate in candidates {
                        let score = match kind {
                            Shape::Person if n_names > 1 => 55,
                            Shape::Person
                                if candidate.is_ascii()
                                    || (!nearby_id && n_codes > 0 && parts.len() > 1) =>
                            {
                                68
                            }
                            Shape::Code
                                if n_codes > 1
                                    || (has_long_code
                                        && candidate.len() == 4
                                        && candidate
                                            .parse::<u16>()
                                            .is_ok_and(|n| (1900..2100).contains(&n)))
                                    || candidate.chars().filter(|c| digit(*c)).count() < 4 =>
                            {
                                62
                            }
                            _ => 90,
                        };
                        vote.add(kind, candidate, score, "内容识别");
                    }
                }
            }
        }
        for (key, vote) in votes {
            let (value, hint) = vote.best();
            if let Some(value) = value {
                out.values.insert(key.into(), value);
            }
            out.hints.insert(key.into(), hint);
        }
        out
    }
    pub fn certain(&self, key: &str) -> bool {
        self.values.contains_key(key) && self.hints.get(key).is_some_and(|h| !h.review)
    }
    pub fn merge_model(&mut self, rule: &Transform, inputs: &Inputs, obj: &Value) {
        let obj = std::iter::once(obj)
            .chain(
                ["result", "data", "fields", "values", "提取结果"]
                    .iter()
                    .map(|&name| &obj[name]),
            )
            .find(|item| rule.targets.iter().any(|k| item.get(k).is_some()))
            .unwrap_or(obj);
        for key in &rule.targets {
            let raw = &obj[key];
            let value = raw
                .as_str()
                .map(|s| s.trim().to_owned())
                .or_else(|| raw.as_number().map(|n| n.to_string()))
                .unwrap_or_default();
            if !valid_value(&value) {
                continue;
            }
            if rule.literal && !grounded(shape(key), inputs, &value) {
                continue;
            }
            if self.certain(key) && self.values.get(key).is_some_and(|v| v == &value) {
                continue;
            }
            let hint = self.hints.entry(key.clone()).or_default();
            let conflict =
                rule.literal && self.values.get(key).is_some_and(|v| v != &value) && !hint.review;
            if !hint.options.contains(&value) {
                hint.options.insert(0, value.clone())
            }
            // Keep the strongest local value preselected when several
            // independent inputs disagree. AI can still add an alternative.
            let multiple = hint.source == "多个候选，请确认";
            if !conflict && !multiple {
                self.values.insert(key.clone(), value);
            }
            hint.review = conflict || multiple;
            hint.source = if hint.review {
                "候选不一致，请确认"
            } else {
                "AI 识别"
            }
            .into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_rule() -> Transform {
        Transform {
            sources: vec!["材料".into()],
            targets: vec!["学号".into(), "姓名".into()],
            prompt: "模板 {学号}_{姓名}".into(),
            literal: true,
        }
    }
    fn sample(v: &[&str]) -> Inputs {
        BTreeMap::from([("材料".into(), v.iter().map(|s| s.to_string()).collect())])
    }
    #[test]
    fn order_and_separators_are_hints() {
        for s in [
            "许文林 202500000012345",
            "许文林===202500000012345",
            "许文林-202500000012345",
            "许文林_202500000012345",
            "202500000012345_许文林",
            "202500000012345许文林",
            "【许文林】（202500000012345）",
            "姓名：许文林 学号：202500000012345",
            "许文林 202500000012345 (1)",
            "姓名许文林学号202500000012345",
            "二班许文林202500000012345",
            "2025-许文林-202500000012345-实验报告",
            "许文林的作业_202500000012345",
        ] {
            let result = Extraction::local(&test_rule(), &sample(&[s]));
            assert!(
                result.certain("姓名") && result.certain("学号"),
                "{s} {result:?}"
            );
            assert_eq!(result.values["姓名"], "许文林");
            assert_eq!(result.values["学号"], "202500000012345")
        }
    }
    #[test]
    fn preserves_partial_values_and_conflicts() {
        let a = Extraction::local(&test_rule(), &sample(&["000001", "000002"]));
        assert!(!a.certain("学号"));
        assert_eq!(a.hints["学号"].options.len(), 2);
        let b = Extraction::local(&test_rule(), &sample(&["张三"]));
        assert_eq!(b.values["姓名"], "张三");
        assert!(!b.certain("学号"));
        let mut c = Extraction::local(&test_rule(), &sample(&["00001_张三"]));
        c.merge_model(
            &test_rule(),
            &sample(&["00001_张三"]),
            &serde_json::json!({"学号":1,"姓名":null}),
        );
        assert_eq!(c.values["学号"], "00001");
        assert_eq!(c.values["姓名"], "张三");
        assert!(c.certain("学号"));
        assert_eq!(c.hints["学号"].options, ["00001"]);
    }
    #[test]
    fn distinct_attachments_and_spaced_names() {
        let a = Extraction::local(&test_rule(), &sample(&["00001_张三", "张三 00002"]));
        assert!(!a.certain("学号") && a.certain("姓名"));
        assert_eq!(a.hints["学号"].options, ["00001", "00002"]);
        let b = Extraction::local(&test_rule(), &sample(&["Lin Chen 00001234"]));
        assert_eq!(b.values["姓名"], "Lin Chen");
        assert!(b.certain("姓名"));
        let c = Extraction::local(
            &test_rule(),
            &sample(&["姓名：李四 学号：00123 电话：13900001234"]),
        );
        assert_eq!(c.values["学号"], "00123");
        assert!(c.certain("学号"));
    }
    #[test]
    fn rank_independent_sources_and_keep_verified_alternatives() {
        let mut rule = test_rule();
        rule.targets = vec!["Name".into(), "ID".into()];
        rule.prompt = "综合每项资料选出最可能的姓名和学号".into();
        let mut sources = Inputs::from([
            ("材料一".into(), vec!["赵六_999999".into()]),
            ("材料二".into(), vec!["赵六 999999".into()]),
            ("材料三".into(), vec!["张三 001234 001234 001234".into()]),
        ]);
        let mut first = Extraction::local(&rule, &sources);
        assert_eq!(first.values["Name"], "赵六");
        assert_eq!(first.values["ID"], "999999");
        assert!(!first.certain("ID"));
        first.merge_model(&rule, &sources, &serde_json::json!({"ID":"001234"}));
        assert_eq!(first.values["ID"], "999999");
        sources.insert("学号".into(), vec!["001234".into()]);
        let explicit = Extraction::local(&rule, &sources);
        assert_eq!(explicit.values["ID"], "001234");
        assert!(!explicit.certain("ID"));
    }
    #[test]
    fn arbitrary_template_and_labelled_text() {
        let mut rule = test_rule();
        rule.targets = vec!["区域".into(), "编号列".into()];
        rule.prompt = "模板 {区域}_{编号列}".into();
        let a = Extraction::local(&rule, &sample(&["华东_A007"]));
        assert_eq!(a.values["区域"], "华东");
        assert_eq!(a.values["编号列"], "A007");
        let a = Extraction::local(&rule, &sample(&["区域：华北，编号列：G143"]));
        assert_eq!(a.values["区域"], "华北");
        assert_eq!(a.values["编号列"], "G143")
    }
}
