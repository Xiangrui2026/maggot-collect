use super::*;
use multi_llm_lib::{Input, Model, Options};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct RequestPlan {
    title: String,
    content: String,
    output: String,
    instruction: String,
    #[serde(default)]
    history: Vec<String>,
}
pub async fn suggest(State(s): State<App>, u: User, Json(d): Json<RequestPlan>) -> Reply {
    s.limits.rate.check(format!("suggest:{}", u.sub), 6)?;
    check(
        d.instruction.chars().count() <= 2000 && !d.instruction.trim().is_empty(),
        "请输入 1–2000 字的处理要求",
    )?;
    check(
        d.history.len() <= 6 && d.history.iter().all(|v| v.chars().count() <= 2000),
        "对话过长，请应用当前方案后继续",
    )?;
    let (model, _) = ai::configured(&s)
        .await?
        .ok_or_else(|| Error::bad("请先由 iam-admin 配置整站 AI，或直接填写 Markdown 规则"))?;
    let payload = json!({"title":d.title,"content":d.content,"output":d.output,"instruction":d.instruction,"prior_requests":d.history});
    compile(&model, payload).await
}
pub(crate) async fn compile(model: &Model, input: Value) -> Reply {
    let result = request(model, include_str!("prompts/author.md"), input).await?;
    validate(&result)
}

#[derive(Deserialize)]
pub struct LayoutRequest {
    layout: String,
    instruction: String,
}

pub async fn suggest_layout(
    State(s): State<App>,
    u: User,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(d): Json<LayoutRequest>,
) -> Reply {
    s.limits.rate.check(format!("suggest:{}", u.sub), 6)?;
    check(
        (1..=2000).contains(&d.instruction.trim().chars().count()) && d.layout.len() <= 8192,
        "打包要求为 1–2000 字，原规则最多 8 KiB",
    )?;
    let raw: String = sqlx::query_scalar("SELECT plan FROM forms WHERE id=? AND owner=?")
        .bind(id)
        .bind(u.sub)
        .fetch_one(&s.db)
        .await?;
    let plan = spec::Plan::from_db(&raw)?;
    let (model, _) = ai::configured(&s)
        .await?
        .ok_or_else(|| Error::bad("AI 暂未配置，可直接编辑打包规则"))?;
    layout(&model, plan, &d.layout, &d.instruction).await
}

pub(crate) async fn layout(
    model: &Model,
    plan: spec::Plan,
    rules: &str,
    instruction: &str,
) -> Reply {
    // Only send the column names and kinds needed to write paths and tables.
    let fields = plan
        .fields()
        .map(|f| json!({"name":f.name,"kind":f.kind}))
        .collect::<Vec<_>>();
    let payload = json!({"fields":fields,"derived":plan.targets().collect::<Vec<_>>(),"layout":rules,"instruction":instruction});
    let result = request(model, include_str!("prompts/layout.md"), payload).await?;
    let v = object(&result)?;
    if let Some(msg) = v["error"].as_str() {
        return Err(Error::bad(msg.chars().take(250).collect::<String>()));
    }
    let layout = v["layout"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| Error::bad("AI 未给出打包方案，原规则已保留"))?;
    plan.with_layout(layout)?;
    Ok(Json(
        json!({"layout":layout,"explanation":v["explanation"].as_str().unwrap_or("请核对新的打包规则").chars().take(500).collect::<String>()}),
    ))
}

async fn request(model: &Model, system: &str, input: Value) -> Result<String> {
    let result = model
        .send(
            system,
            Input::text(input.to_string()),
            &Options::default()
                .allow_gateway_response()
                .json_object()
                .max_tokens(4096)
                .timeout(Duration::from_secs(75)),
            |_| async {},
        )
        .await
        .map_err(|_| Error::bad("AI 整理失败，原始内容已保留，请重试"))?;
    Ok(result.text)
}
pub fn object(s: &str) -> Result<Value> {
    let s = s.trim();
    let s = s
        .strip_prefix("```json")
        .or_else(|| s.strip_prefix("```"))
        .unwrap_or(s);
    serde_json::from_str(s.trim().trim_end_matches("```").trim())
        .map_err(|_| Error::bad("模型没有返回可验证的结构，请缩小要求后重试"))
}
// Keep the model out of Markdown field syntax. Build it here, then pass it
// through the same parser as a hand-built draft before it reaches the editor.
fn render_blocks(blocks: &[spec::Block]) -> Result<String> {
    use spec::{Block, Kind};
    let mut lines = Vec::new();
    for block in blocks {
        let f = match block {
            Block::Markdown { markdown } => {
                lines.push(markdown.trim().to_owned());
                continue;
            }
            Block::Field(f) => f,
        };
        let kind = match f.kind {
            Kind::Text => "文本",
            Kind::Rich => "富文本",
            Kind::File => "文件",
            Kind::Radio => "单选",
            Kind::Check => "多选",
        };
        check(
            !f.name.contains(['\n', '\r'])
                && !f.hint.contains(['\n', '\r'])
                && f.options.iter().all(|v| !v.contains(['\n', '\r', '|'])),
            "字段名、说明和每个选项都应为单行文字，选项中不能含竖线",
        )?;
        let marker = if f.required { "*" } else { "" };
        let mut line = format!("- {} [{kind}]{marker}", f.name.trim());
        if matches!(f.kind, Kind::Radio | Kind::Check) {
            if !f.hint.trim().is_empty() {
                lines.push(answers::escape(f.hint.trim()));
            }
            line.push(' ');
            line.push_str(&f.options.join(" | "));
        } else {
            // Some gateways put a list of file extensions or examples in
            // options. Preserve those as visible notes, never validation rules.
            let notes = std::iter::once(f.hint.as_str())
                .chain(f.options.iter().map(String::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>();
            if !notes.is_empty() {
                line.push_str(" | ");
                line.push_str(&notes.join("、"));
            }
        }
        lines.push(line);
    }
    Ok(lines.join("\n"))
}
fn validate(s: &str) -> Reply {
    let v = object(s)?;
    if let Some(msg) = v["error"].as_str() {
        return Err(Error::bad(msg.chars().take(250).collect::<String>()));
    }
    validate_draft(v)
        .map_err(|e| Error::bad(format!("AI 生成的草稿未通过检查，编辑区已保留。{}", e.1)))
}
fn validate_draft(v: Value) -> Reply {
    let title = v["title"].as_str().unwrap_or("").trim();
    check(
        (1..=80).contains(&title.chars().count()) && !title.chars().any(char::is_control),
        "标题应为 1–80 字的单行文字",
    )?;
    // Also accept earlier gateways that return content as a Markdown string.
    let typed = if v["blocks"].is_array() {
        &v["blocks"]
    } else {
        &v["content"]
    };
    let blocks: Option<Vec<spec::Block>> = typed
        .as_array()
        .map(|items| {
            items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    serde_json::from_value(item.clone()).map_err(|_| {
                        Error::bad(format!("第 {} 项缺少有效的字段名、类型或说明", i + 1))
                    })
                })
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?;
    let content = if let Some(items) = &blocks {
        render_blocks(items)?
    } else {
        v["content"]
            .as_str()
            .ok_or_else(|| Error::bad("方案缺少收集内容"))?
            .to_owned()
    };
    let output = match &v["output"] {
        Value::String(text) => text.to_owned(),
        Value::Array(lines) => lines
            .iter()
            .map(|line| {
                line.as_str()
                    .ok_or_else(|| Error::bad("输出规则应逐行书写"))
            })
            .collect::<Result<Vec<_>>>()?
            .join("\n"),
        _ => return Err(Error::bad("方案缺少输出规则")),
    };
    let plan = spec::Plan::parse(&content, &output)?;
    if let Some(items) = &blocks {
        let declared = items.iter().filter_map(|item| match item {
            spec::Block::Field(f) => Some((f.name.trim(), f.kind, f.required)),
            _ => None,
        });
        check(
            plan.fields()
                .map(|f| (f.name.as_str(), f.kind, f.required))
                .eq(declared),
            "说明中混入了字段声明，请将每个填写项单独列出",
        )?;
    }
    Ok(Json(
        json!({"title":title,"content":content,"output":output,"fields":plan.disclosures(),"explanation":v["explanation"].as_str().unwrap_or("已生成并校验方案，请检查字段和文件结构。").chars().take(800).collect::<String>()}),
    ))
}
#[test]
fn generated_plans_are_untrusted() {
    let draft = validate(r#"{"title":"附件","blocks":[{"name":"作品","kind":"file","options":["PDF","Word"]}],"output":""}"#).unwrap().0;
    assert_eq!(draft["content"], "- 作品 [文件] | PDF、Word");
    assert!(
        validate(r#"{"title":"姓名","content":"- 附件 [文件]","output":"- 文件：../../{原名}"}"#)
            .is_err()
    );
    assert!(validate(r#"{"title":"档案","content":"- 报告 [文件]","output":"- 提取[报告]：姓名,学号 | 文件名中的姓名和学号\n- 文件：{姓名}-{学号}.{扩展名}"}"#).is_ok());
}
