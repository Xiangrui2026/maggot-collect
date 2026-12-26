# Maggot Collect

使用 Markdown 发布收集器，按规则将答卷、统计表和原始附件整理成一个 ZIP。发布者通过 Maggot IAM 登录，填写者打开分享链接即可提交，可选设置填写密码。

[使用文档与规则示例](frontend/public/guide.md) · [在线文档](https://collect.shitpool.click/docs)

- 后端使用 Rust 1.98、Axum、PostgreSQL 17 与 [multi-llm-lib](https://github.com/Xiangrui2026/multi-llm-lib)。
- 前端使用 Angular 21 与 Tiptap，构建环境为 Node.js 24。
- 生产站点为 [collect.shitpool.click](https://collect.shitpool.click)，[服务状态](https://status.shitpool.click)。

## 许可

MIT。OIDC 适配与部分部署逻辑沿用 [Maggot Judge](https://github.com/Xiangrui2026/maggot-judge) 的 MIT 许可实现。

## 模型思考与进度

通过二次验证的 iam-admin 可在「整站 AI 配置」中选择模型默认、关闭、低、中或高。仅调整强度时无需输入密钥。旧版 DeepSeek 默认关闭，低中高均为开启。强度较高可能增加等待时间和费用。智能编排、打包建议和连接测试实时显示阶段，后台提取与汇总在答卷和结果包进度中更新。只显示思考字节数。模型明确拒绝参数时允许改用默认强度或等待完整回复，输出仍须通过原有校验。

## 业务数据库

服务端使用 PostgreSQL 17，连接由受限环境文件中的 `COLLECT_DATABASE_URL` 提供。启动时核对库名、应用、表结构版本和迁移验证标记。请参阅[数据库部署、备份与恢复](deploy/postgres.md)。

本地调试和自动化测试先设置 `TEST_DATABASE_URL`，使用独立 PostgreSQL 测试库和有权创建 schema 的测试账号。调试程序可通过 `TEST_SCHEMA` 指定以 `test_` 开头的隔离空间来跨重启复用数据。回归测试不使用生产凭据。
