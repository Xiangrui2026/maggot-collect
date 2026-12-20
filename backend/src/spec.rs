//! One parser drives publication, the live preview and the export plan.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Rich,
    Radio,
    Check,
    File,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Field {
    pub kind: Kind,
    pub name: String,
    pub required: bool,
    pub options: Vec<String>,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(untagged)]
pub enum Block {
    Field(Field),
    Markdown { markdown: String },
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Table {
    pub path: String,
    pub columns: Vec<String>,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Summary {
    pub columns: Vec<String>,
    pub prompt: String,
}
#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Plan {
    pub blocks: Vec<Block>,
    pub tables: Vec<Table>,
    pub files: BTreeMap<String, String>,
    pub report: Option<String>,
    pub bundle: Option<String>,
    pub ai: Option<Summary>,
}
#[derive(Deserialize)]
pub struct Draft {
    pub content: String,
    pub output: String,
}

const META: [&str; 2] = ["编号", "提交时间"];
const FILE_NAMES: [&str; 4] = ["原名", "文件名", "扩展名", "字段"];
fn unique(items: &[String]) -> bool {
    items.iter().collect::<HashSet<_>>().len() == items.len()
}
fn field(line: &str) -> Result<Option<Field>> {
    let Some((name, tail)) = line.split_once('[') else {
        return Ok(None);
    };
    if tail.contains("](") {
        return Ok(None);
    }
    let (kind, rest) = tail
        .split_once(']')
        .ok_or_else(|| Error::bad("字段类型缺少 ]"))?;
    let name = name.trim();
    let required = name.ends_with('*') || rest.trim_start().starts_with('*');
    let name = name.trim_end_matches('*').trim();
    check(
        !name.is_empty()
            && name.chars().count() <= 40
            && !name.contains(['{', '}', '|', '[', ']', ',', '，', '*', '/', '\\'])
            && !name.chars().any(char::is_control),
        "字段名须为 1–40 个字符，不能含分隔符或路径",
    )?;
    check(
        !META.contains(&name)
            && !FILE_NAMES.contains(&name)
            && !matches!(name, "__proto__" | "constructor" | "prototype"),
        format!("「{name}」是保留名称，请更换"),
    )?;
    let kind = match kind.trim() {
        "文本" | "文本框" | "text" => Kind::Text,
        "富文本" | "textarea" => Kind::Rich,
        "单选" | "radio" => Kind::Radio,
        "多选" | "checkbox" => Kind::Check,
        "文件" | "文件上传" | "file" => Kind::File,
        _ => return Err(Error::bad(format!("未知字段类型 [{kind}]"))),
    };
    let rest = rest
        .trim()
        .trim_start_matches('*')
        .trim()
        .trim_start_matches([':', '：'])
        .trim();
    let options = if matches!(kind, Kind::Check | Kind::Radio) {
        let items = rest
            .split('|')
            .map(|v| v.trim().to_owned())
            .collect::<Vec<_>>();
        check(
            (2..=40).contains(&items.len())
                && unique(&items)
                && items
                    .iter()
                    .all(|x| !x.is_empty() && x.chars().count() <= 80),
            "单选或多选需要 2–40 个不同选项，用 | 分隔",
        )?;
        items
    } else {
        check(rest.is_empty(), "只有选择题可设置选项")?;
        vec![]
    };
    Ok(Some(Field {
        kind,
        name: name.into(),
        required,
        options,
    }))
}

fn bullet(s: &str) -> Option<&str> {
    s.strip_prefix("- ").or_else(|| s.strip_prefix("* "))
}
fn blocks(src: &str) -> Result<Vec<Block>> {
    let mut out = vec![];
    let mut names = HashSet::new();
    let mut md = String::new();
    let flush = |out: &mut Vec<Block>, md: &mut String| {
        if !md.trim().is_empty() {
            out.push(Block::Markdown {
                markdown: md.trim().to_owned(),
            })
        }
        md.clear();
    };
    for (i, line) in src.lines().enumerate() {
        if let Some(item) = bullet(line.trim())
            && let Some(f) =
                field(item).map_err(|e| Error::bad(format!("收集内容第 {} 行 · {}", i + 1, e.1)))?
        {
            flush(&mut out, &mut md);
            check(
                names.insert(f.name.clone()),
                format!("第 {} 行 · 字段「{}」重复", i + 1, f.name),
            )?;
            out.push(Block::Field(f));
        } else {
            md.push_str(line);
            md.push('\n')
        }
    }
    flush(&mut out, &mut md);
    check(
        (1..=40).contains(&names.len()),
        "请添加 1–40 个字段，例如 - 姓名 [文本]*",
    )?;
    Ok(out)
}
impl Plan {
    pub fn fields(&self) -> impl Iterator<Item = &Field> {
        self.blocks.iter().filter_map(|b| match b {
            Block::Field(f) => Some(f),
            _ => None,
        })
    }
    pub fn field(&self, key: &str) -> Option<&Field> {
        self.fields().find(|f| f.name == key)
    }
    fn columns(&self, list: &str, ai: bool) -> Result<Vec<String>> {
        let values = list
            .split([',', '，'])
            .map(|x| x.trim().to_owned())
            .collect::<Vec<_>>();
        check(unique(&values), "列名不能重复")?;
        for name in &values {
            if !ai && META.contains(&name.as_str()) {
                continue;
            }
            let f = self
                .field(name)
                .ok_or_else(|| Error::bad(format!("找不到字段「{name}」")))?;
            check(
                !ai || f.kind != Kind::File,
                "智能汇总只能选择文字和选择题字段",
            )?;
        }
        Ok(values)
    }
    fn template(&self, path: &str, file: bool) -> Result<()> {
        check(
            !path.is_empty()
                && path.chars().count() <= 160
                && path.split('/').count() <= 6
                && !path.contains(['\\', ':', '?', '*', '"', '<', '>', '|'])
                && !path.chars().any(char::is_control)
                && path
                    .split('/')
                    .all(|x| !x.trim_matches([' ', '.']).is_empty() && !x.starts_with('.')),
            "路径无效，请使用相对目录和 / 分隔，最多 6 层",
        )?;
        let mut s = path;
        while let Some((before, tail)) = s.split_once('{') {
            let (key, rest) = tail
                .split_once('}')
                .ok_or_else(|| Error::bad("变量缺少右花括号"))?;
            check(
                !before.contains('}')
                    && (key == "编号"
                        || key == "提交时间"
                        || (file && FILE_NAMES.contains(&key))
                        || self
                            .field(key)
                            .is_some_and(|f| !matches!(f.kind, Kind::File | Kind::Rich))),
                format!("路径变量「{key}」无效，可用编号、提交时间或短文本和选择题"),
            )?;
            s = rest;
        }
        check(!s.contains('}'), "变量缺少左花括号")
    }
    fn rule(&mut self, line: &str) -> Result<()> {
        let (k, v) = line
            .split_once([':', '：'])
            .ok_or_else(|| Error::bad("请使用「- 规则：内容」格式"))?;
        let v = v.trim();
        match k.trim() {
            "表格" => {
                let (path, cols) = v
                    .split_once('|')
                    .map(|(a, b)| (a.trim(), Some(b)))
                    .unwrap_or((v, None));
                self.template(path, false)?;
                check(
                    !path.contains('{') && (path.ends_with(".xlsx") || path.ends_with(".csv")),
                    "表格使用固定的 .xlsx 或 .csv 路径",
                )?;
                check(
                    self.tables.len() < 4
                        && !self
                            .tables
                            .iter()
                            .any(|t| t.path.eq_ignore_ascii_case(path)),
                    "每份结果最多 4 张不同路径的表格",
                )?;
                let columns = match cols {
                    Some(list) => self.columns(list, false)?,
                    None => META
                        .into_iter()
                        .map(str::to_owned)
                        .chain(self.fields().map(|f| f.name.clone()))
                        .collect(),
                };
                self.tables.push(Table {
                    path: path.into(),
                    columns,
                });
            }
            k if k == "文件" || k.starts_with("文件[") => {
                let key = if k == "文件" {
                    ""
                } else {
                    let key = k
                        .strip_prefix("文件[")
                        .and_then(|s| s.strip_suffix(']'))
                        .unwrap_or("");
                    check(
                        self.field(key).is_some_and(|f| f.kind == Kind::File),
                        "方括号中须为已有的文件字段名",
                    )?;
                    key
                };
                self.template(v, true)?;
                check(
                    v.ends_with("{原名}") || v.ends_with(".{扩展名}"),
                    "文件路径应以 {原名} 或 .{扩展名} 结尾",
                )?;
                check(
                    self.files.insert(key.into(), v.into()).is_none(),
                    "请勿重复设置同一个文件规则",
                )?;
            }
            "答卷" => {
                self.template(v, false)?;
                check(
                    v.ends_with(".md") && self.report.is_none(),
                    "可设置一条 .md 答卷规则",
                )?;
                self.report = Some(v.into())
            }
            "分包" => {
                self.template(v, false)?;
                check(
                    v.ends_with(".zip") && self.bundle.is_none(),
                    "可设置一条 .zip 分包规则",
                )?;
                self.bundle = Some(v.into())
            }
            "智能汇总" => {
                let (cols, prompt) = v
                    .split_once('|')
                    .ok_or_else(|| Error::bad("请填写需要汇总的列名 | 汇总要求"))?;
                check(
                    self.ai.is_none() && !prompt.trim().is_empty() && prompt.chars().count() <= 500,
                    "请只设置一条智能汇总要求，最多 500 字",
                )?;
                self.ai = Some(Summary {
                    columns: self.columns(cols, true)?,
                    prompt: prompt.trim().into(),
                });
            }
            k => return Err(Error::bad(format!("未知输出规则「{k}」"))),
        }
        Ok(())
    }
    pub fn parse(content: &str, output: &str) -> Result<Self> {
        check(
            content.len() <= 32768 && output.len() <= 8192,
            "收集内容或输出规则过长",
        )?;
        let mut p = Self {
            blocks: blocks(content)?,
            ..Default::default()
        };
        for (i, line) in output.lines().map(str::trim).enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            p.rule(bullet(line).unwrap_or(line))
                .map_err(|e| Error::bad(format!("输出内容第 {} 行 · {}", i + 1, e.1)))?;
        }
        let has_files = p.fields().any(|f| f.kind == Kind::File);
        check(
            has_files || p.files.is_empty(),
            "请先添加文件字段，或移除文件规则",
        )?;
        if has_files {
            p.files
                .entry(String::new())
                .or_insert("附件/{编号}/{原名}".into());
        }
        if p.tables.is_empty() {
            p.rule("表格：汇总.xlsx")?
        }
        if p.report.is_none() && (p.bundle.is_some() || p.fields().any(|f| f.kind == Kind::Rich)) {
            p.report = Some("答卷/{编号}.md".into())
        }
        Ok(p)
    }
    pub fn from_db(s: &str) -> Result<Self> {
        serde_json::from_str(s).map_err(|_| Error::unavailable("无法解析已保存的收集规则"))
    }
    pub fn ai_fields(&self) -> &[String] {
        self.ai
            .as_ref()
            .map(|a| a.columns.as_slice())
            .unwrap_or_default()
    }
}
pub async fn preview(Json(d): Json<Draft>) -> Result<Json<Plan>> {
    Ok(Json(Plan::parse(&d.content, &d.output)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    const CONTENT: &str = "## 报名\n- 姓名 [文本]*\n- 方向 [单选] 甲 | 乙\n- 爱好 [多选] 一 | 二\n- 说明 [富文本]\n- 作品 [文件]";
    #[test]
    fn builds_complete_plan() {
        let p=Plan::parse(CONTENT,"- 表格：名单.csv | 编号,姓名\n- 文件[作品]：{方向}/{原名}\n- 分包：{姓名}.zip\n- 智能汇总：方向,说明 | 归纳").unwrap();
        assert_eq!(p.fields().count(), 5);
        assert!(p.field("姓名").unwrap().required);
        assert_eq!(p.tables[0].columns, ["编号", "姓名"]);
        assert_eq!(p.ai_fields(), ["方向", "说明"]);
        assert!(p.report.is_some());
    }
    #[test]
    fn rejects_ambiguous_rules() {
        for v in [
            "文件：../{原名}",
            "文件：{说明}/{原名}",
            "表格：名单.csv | 其他",
            "智能汇总：作品 | 分析",
            "表格：/tmp/list.csv",
            "分包：{未定义}.zip",
            "答卷：{姓名.md",
            "任意：命令",
        ] {
            assert!(Plan::parse(CONTENT, v).is_err(), "{v}");
        }
        for c in [
            "- 方向 [单选] abc",
            "- 姓名 [文本]\n- 姓名 [文本]",
            "- 编号 [文本]",
            "- 标题 [错误]",
        ] {
            assert!(Plan::parse(c, "").is_err())
        }
    }
}
