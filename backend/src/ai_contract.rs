//! Loopback-only integration tests exercise the same multi-llm-lib transport as
//! production. The fixture and its endpoint override only exist in test builds.
use super::*;
use crate::{
    extract::{Extraction, Inputs},
    spec::Plan,
};
use multi_llm_lib::Model;

async fn fixture(text: String, stream: bool) -> (ai::Client, tokio::sync::mpsc::Receiver<Value>) {
    let (tx, rx) = tokio::sync::mpsc::channel(1);
    let endpoint = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/v1/chat/completions",
        endpoint.local_addr().unwrap()
    );
    let route = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<Value>| async move {
            tx.send(body).await.unwrap();
            if stream {
                let frame = json!({"choices":[{"delta":{"content":text},"finish_reason":"stop"}]});
                (
                    [(header::CONTENT_TYPE, "text/event-stream")],
                    format!(
                        "data: {reasoning}\n\ndata: {frame}\n\ndata: [DONE]\n\n",
                        reasoning =
                            json!({"choices":[{"delta":{"reasoning":"private reasoning"}}]})
                    ),
                )
                    .into_response()
            } else {
                Json(json!({"choices":[{"message":{"content":text},"finish_reason":"stop"}]}))
                    .into_response()
            }
        }),
    );
    tokio::spawn(async move { axum::serve(endpoint, route).await.unwrap() });
    let model = Model::new("openai", "fixture", "fixture-key", "")
        .unwrap()
        .test_server(reqwest::Url::parse(&url).unwrap());
    (ai::Client::fixture(model), rx)
}

async fn sent(rx: &mut tokio::sync::mpsc::Receiver<Value>) -> Value {
    let req = rx.recv().await.unwrap();
    assert_eq!(req["reasoning_effort"], "high");
    assert!(req["stream"].as_bool().unwrap());
    assert!(!req.to_string().contains("fixture-key"));
    serde_json::from_str(req["messages"][1]["content"].as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn assistant_validates_streamed_program() {
    let draft = json!({"title":"报名","content":"- 作品 [文件]*","output":"- 表格：报名.csv\n- 提取[作品]：作者 | 取文件名中的作者\n- 文件：{作者}-{原名}"});
    let (model, mut requests) = fixture(draft.to_string(), true).await;
    let task = json!({"instruction":"新增作者列","prior_requests":["需要报名表"]});
    let suggestion = author::compile(&model, task.clone()).await.unwrap().0;
    assert_eq!(suggestion["fields"], json!(["作品"]));
    assert_eq!(suggestion["output"], draft["output"]);
    assert_eq!(sent(&mut requests).await, task);
}

#[tokio::test]
async fn optional_inputs_and_independent_uploads_round_trip_through_markdown() {
    let draft = json!({
        "title":"提交材料",
        "blocks":[
            {"markdown":"可填写信息，也可从文件名中识别。"},
            {"name":"姓名","kind":"text","required":false,"hint":"与文件名一致时可留空"},
            {"name":"学号","kind":"text","required":false},
            {"name":"ProblemI","kind":"file","required":true},
            {"name":"ProblemII","kind":"file","required":true},
            {"name":"Word","kind":"file","required":true,"hint":"上传编辑版"},
            {"name":"PDF","kind":"file","required":true,"hint":"上传最终版"}
        ],
        "output":["- 提取[姓名,学号,ProblemI,ProblemII,Word,PDF]：Name,ID | 综合识别姓名和学号","- 文件：{字段}/{ID} {Name}.{扩展名}"]
    });
    let (model, _rx) = fixture(draft.to_string(), false).await;
    let result = author::compile(
        &model,
        json!({"instruction":"两个可选文本和四个文件，按类别归档"}),
    )
    .await
    .unwrap()
    .0;
    let plan = Plan::parse(
        result["content"].as_str().unwrap(),
        result["output"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(
        plan.fields().map(|f| f.required).collect::<Vec<_>>(),
        [false, false, true, true, true, true]
    );
    assert_eq!(plan.field("PDF").unwrap().hint, "上传最终版");
    assert_eq!(plan.transformations[0].sources.len(), 6);
    assert_eq!(plan.files[""], "{字段}/{ID} {Name}.{扩展名}");
}

#[tokio::test]
async fn partial_response_cannot_erase_local_or_invent_literal_values() {
    let p = Plan::parse(
        "- 材料 [文件]*",
        "- 提取[材料]：姓名,学号,组别,部门 | 根据文件名识别",
    )
    .unwrap();
    let rule = &p.transformations[0];
    let raw = Inputs::from([("材料".into(), vec!["李四_000089_甲组.pdf".into()])]);
    let mut out = Extraction::local(rule, &raw);
    let (model, mut requests) = fixture(
        json!({"学号":89,"姓名":null,"组别":"甲组","部门":"不存在的部门","未声明":"忽略"})
            .to_string(),
        false,
    )
    .await;
    let response = process::infer(&model, rule, &raw).await.unwrap();
    out.merge_model(rule, &raw, &response);
    assert_eq!(out.values["姓名"], "李四");
    assert_eq!(out.values["学号"], "000089");
    assert_eq!(out.values["组别"], "甲组");
    assert!(!out.values.contains_key("部门"));
    assert_eq!(out.values.len(), 3);
    assert_eq!(sent(&mut requests).await["materials"], json!(raw));
}

#[tokio::test]
async fn layout_suggestions_cannot_send_private_content_or_change_processing() {
    let make = || {
        Plan::parse(
            "内部文字\n- 材料 [文件]\n- 评价 [文本]",
            "- 提取[材料]：姓名 | 识别作者\n- 智能汇总：评价 | 私有规则",
        )
        .unwrap()
    };
    let (model, mut requests) = fixture(
        json!({"layout":"- 文件：各组/{姓名}-{原名}"}).to_string(),
        true,
    )
    .await;
    let result = author::layout(&model, make(), "", "给文件加姓名")
        .await
        .unwrap();
    assert_eq!(result.0["layout"], "- 文件：各组/{姓名}-{原名}");
    let data = sent(&mut requests).await;
    assert_eq!(data["derived"], json!(["姓名"]));
    for private in ["内部文字", "私有规则", "识别作者"] {
        assert!(!data.to_string().contains(private));
    }
    let (model, _rx) = fixture(
        json!({"layout":"- 智能汇总：评价 | 其他"}).to_string(),
        false,
    )
    .await;
    assert!(author::layout(&model, make(), "", "修改").await.is_err());
}
#[tokio::test]
async fn summary_uses_the_final_prompt_and_rejects_empty_output() {
    let data = json!({"补充要求":"分组汇总","总答卷数":2});
    let (model, mut requests) = fixture("两份答卷".into(), true).await;
    assert_eq!(export::ask(&model, data.clone()).await.unwrap(), "两份答卷");
    assert_eq!(sent(&mut requests).await, data);
    let (model, _rx) = fixture(" ".into(), false).await;
    assert!(export::ask(&model, json!({})).await.is_err());
}

#[tokio::test]
async fn live_requests_report_counts_and_validated_results_only() {
    let (model, mut rx) = fixture("summary".into(), true).await;
    let mut headers = HeaderMap::new();
    headers.insert(header::ACCEPT, "text/event-stream".parse().unwrap());
    let response = ai::live(headers, async move {
        let text = export::ask(&model, json!({})).await?;
        Ok(Json(json!({"text":text})))
    })
    .await
    .unwrap();
    let data = axum::body::to_bytes(response.into_body(), 8192)
        .await
        .unwrap();
    let data = String::from_utf8(data.to_vec()).unwrap();
    assert!(data.contains("模型正在思考") && data.contains("17"));
    assert!(data.contains("summary"));
    assert!(!data.contains("private") && !data.contains("fixture-key"));
    sent(&mut rx).await;
}
