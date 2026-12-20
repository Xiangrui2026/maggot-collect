# Maggot Collect

使用 Markdown 发布收集器，按规则将答卷、统计表和原始附件整理成一个 ZIP。发布者通过 Maggot IAM 登录，填写者打开分享链接即可提交，可选设置填写密码。

[使用文档与规则示例](frontend/public/guide.md) · [在线文档](https://collect.shitpool.click/docs)

- 后端使用 Rust 1.98、Axum、SQLite 与 [multi-llm-lib](https://github.com/Xiangrui2026/multi-llm-lib)。
- 前端使用 Angular 21 与 Tiptap，构建环境为 Node.js 24。
- 生产站点为 [collect.shitpool.click](https://collect.shitpool.click)，[服务状态](https://status.shitpool.click)。

## 许可

MIT。OIDC 适配与部分部署逻辑沿用 [Maggot Judge](https://github.com/Xiangrui2026/maggot-judge) 的 MIT 许可实现。
