use super::*;
use crate::spec::{Kind, Plan};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Serialize, Deserialize, Debug, Default)]
pub struct Answer {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub md: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}
pub type Answers = BTreeMap<String, Answer>;

pub fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\\' | '[' | ']' | '*' | '_' | '#' | '~' | '|' | '!' | '`' => {
                out.push('\\');
                out.push(c)
            }
            _ => out.push(c),
        }
    }
    out
}
// Interpret the limited editor JSON, never store or export browser-supplied HTML.
fn render(n: &Value, depth: u8, plain: &mut String) -> Result<String> {
    check(depth < 12, "格式嵌套过深")?;
    let t = n["type"].as_str().unwrap_or("");
    if t == "text" {
        let raw = n["text"]
            .as_str()
            .ok_or_else(|| Error::bad("文字格式不正确"))?;
        plain.push_str(raw);
        let mut out = escape(raw);
        if let Some(marks) = n["marks"].as_array() {
            check(marks.len() <= 4, "格式过多")?;
            for m in marks {
                let delimiter = match m["type"].as_str() {
                    Some("bold") => "**",
                    Some("italic") => "*",
                    Some("strike") => "~~",
                    _ => return Err(Error::bad("不支持此富文本格式")),
                };
                out = format!("{delimiter}{out}{delimiter}");
            }
        }
        return Ok(out);
    }
    if t == "hardBreak" {
        plain.push('\n');
        return Ok("  \n".into());
    }
    let mut chunks = vec![];
    for child in n["content"].as_array().into_iter().flatten() {
        chunks.push(render(child, depth + 1, plain)?)
    }
    let s = match t {
        "doc" => chunks.join("\n\n"),
        "paragraph" => {
            plain.push('\n');
            chunks.concat()
        }
        "listItem" => chunks.join("\n"),
        "bulletList" | "orderedList" => chunks
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let marker = if t == "bulletList" {
                    "- ".into()
                } else {
                    format!("{}. ", i + 1)
                };
                marker + &x.replace('\n', "\n  ")
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return Err(Error::bad("富文本包含不支持的内容")),
    };
    Ok(s)
}
pub fn parse(p: &Plan, raw: Value) -> Result<Answers> {
    let mut out = Answers::new();
    let obj = raw.as_object().ok_or_else(|| Error::bad("提交格式错误"))?;
    for key in obj.keys() {
        check(
            p.field(key).is_some_and(|f| f.kind != Kind::File),
            "出现未定义的字段",
        )?;
    }
    for f in p.fields().filter(|f| f.kind != Kind::File) {
        let v = &raw[&f.name];
        let mut a = Answer::default();
        let err = || Error::bad(format!("请检查「{}」的格式", f.name));
        if !v.is_null() {
            match f.kind {
                Kind::Text => {
                    let t = v.as_str().ok_or_else(err)?.trim();
                    check(
                        t.chars().count() <= 1000 && !t.chars().any(char::is_control),
                        "单行文本最多 1000 字",
                    )?;
                    a.text = t.to_owned()
                }
                Kind::Rich => {
                    check(v["type"] == "doc", "请使用富文本编辑器")?;
                    a.md = Some(render(v, 0, &mut a.text)?);
                    a.text = a.text.trim().to_string();
                    check(a.text.chars().count() <= 12000, "富文本最多 12000 字")?;
                }
                Kind::Radio => {
                    let t = v.as_str().ok_or_else(err)?;
                    if !t.is_empty() {
                        a.choices.push(t.to_string());
                    }
                }
                Kind::Check => {
                    for item in v.as_array().ok_or_else(err)? {
                        a.choices.push(item.as_str().ok_or_else(err)?.to_string())
                    }
                }
                Kind::File => unreachable!(),
            }
        }
        if !a.choices.is_empty() {
            check(
                a.choices.iter().all(|x| f.options.contains(x))
                    && a.choices.iter().collect::<HashSet<_>>().len() == a.choices.len(),
                format!("「{}」的选项无效", f.name),
            )?;
            a.text = a.choices.join("、");
        }
        check(
            !f.required || !a.text.is_empty(),
            format!("请填写「{}」", f.name),
        )?;
        out.insert(f.name.clone(), a);
    }
    Ok(out)
}

#[test]
fn choices_and_formatted_text_are_validated() {
    let p = Plan::parse("- 组 [多选]* A | B\n- 简介 [富文本]*", "").unwrap();
    let mut obj = json!({"组":["A"],"简介":{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"<内容>","marks":[{"type":"bold"}]}]}]}});
    let a = parse(&p, obj.clone()).unwrap();
    assert_eq!(a["简介"].md.as_deref(), Some("**&lt;内容&gt;**"));
    obj["组"] = json!(["B", "B"]);
    assert!(parse(&p, obj.clone()).is_err());
    obj["组"] = json!(["C"]);
    assert!(parse(&p, obj).is_err());
}
