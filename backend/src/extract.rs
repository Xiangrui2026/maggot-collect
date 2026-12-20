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
struct Votes(BTreeMap<String, (u8, &'static str)>);
impl Votes {
    fn add(&mut self, kind: Shape, v: &str, score: u8, note: &'static str) {
        let v = v.trim();
        if !compatible(kind, v) {
            return;
        }
        if self.0.len() >= 64 && score < 90 {
            return;
        }
        let entry = self.0.entry(v.into()).or_insert((score, note));
        if entry.0 < score {
            *entry = (score, note)
        }
    }
    fn best(self) -> (Option<String>, Hint) {
        let mut items = self.0.into_iter().collect::<Vec<_>>();
        items.sort_by_key(|(_, v)| std::cmp::Reverse(v.0));
        let Some((value, (score, src))) = items.first() else {
            return (
                None,
                Hint {
                    source: "未找到明确值".into(),
                    review: true,
                    options: vec![],
                },
            );
        };
        let conflict = items
            .get(1)
            .is_some_and(|(_, v)| v.0 >= 80 && (*score < 100 || v.0 == *score));
        let review = conflict || *score < 80;
        let source = if conflict {
            "多个候选，请确认"
        } else if review {
            "推测值，请确认"
        } else {
            src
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
                let v = m.as_str().strip_prefix(key).unwrap_or(m.as_str());
                if kind == Shape::Person {
                    let v = v.strip_prefix("姓名").unwrap_or(v);
                    if v.chars().count() > 5 && !v.contains('·') {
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
                    if let Some(v) = exact.as_ref().and_then(|a| a.get(key)) {
                        vote.add(kind, v, 100, "模板匹配")
                    }
                    if shape(field) == kind && kind != Shape::Other {
                        vote.add(kind, s, 98, "同类字段")
                    }
                    if let Some(index) = ordered.iter().position(|k| *k == key)
                        && ordered.len() == parts.len()
                    {
                        let score = if kind == Shape::Other { 72 } else { 86 };
                        vote.add(kind, parts[index], score, "分隔符匹配")
                    }
                    for (_, tail) in s
                        .match_indices(key)
                        .take(12)
                        .map(|(pos, k)| (pos, &s[pos + k.len()..]))
                    {
                        let t = tail.trim_start_matches(|c: char| {
                            c.is_whitespace() || "：:=＝-".contains(c)
                        });
                        if let Some(first) = t
                            .split(|c: char| {
                                c.is_whitespace() || "，,;；|、_【】()（）".contains(c)
                            })
                            .next()
                        {
                            let first = if kind == Shape::Person {
                                first.split('-').next().unwrap_or(first)
                            } else {
                                first
                            };
                            vote.add(kind, first, 100, "字段标签")
                        }
                    }
                    for candidate in matches(kind, s, key) {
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
            if rule.literal
                && (!inputs.values().flatten().any(|s| s.contains(&value))
                    || !compatible(shape(key), &value))
            {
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
            if !conflict {
                self.values.insert(key.clone(), value);
            }
            hint.review = conflict || hint.source == "多个候选，请确认";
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
