import { test, expect } from "@playwright/test";
import { readFileSync } from "node:fs";
import { unzipSync, strFromU8 } from "fflate";

test("publish, submit all field types from an anonymous phone, collect and download", async ({
  page,
  browser,
}) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto("/api/login?as_user=demo");
  await expect(page.locator(".sheet h2")).toHaveText("校园摄影作品征集");
  await page.getByRole("button", { name: "结果包" }).click();
  await expect(page.getByText("作品汇总.xlsx", { exact: true })).toBeVisible();
  await page.locator("#password").fill("pass-123");
  await page.getByRole("button", { name: "发布收集器" }).click();
  const link = await page
    .getByRole("link", { name: "打开填写页" })
    .getAttribute("href");
  expect(link).toContain("/f/");
  await page.getByText("管理收集器", { exact: true }).click();
  const phone = await browser.newPage({
    viewport: { width: 390, height: 844 },
    isMobile: true,
  });
  phone.on("pageerror", (e) => errors.push(e.message));
  await phone.goto(link!);
  await phone.getByPlaceholder("请输入发布者提供的密码").fill("pass-123");
  await phone.getByRole("button", { name: "开始填写" }).click();
  await phone.getByPlaceholder("请输入姓名").fill("许林");
  await phone.getByLabel("纪实").check();
  await phone.getByLabel("手机").check();
  await phone.getByLabel("相机").check();
  await phone.getByRole("button", { name: "加粗" }).click();
  await phone.locator(".tiptap").pressSequentially("Hello");
  await phone.locator("input[type=file]").setInputFiles({
    name: "作品.txt",
    mimeType: "text/plain",
    buffer: Buffer.from("original"),
  });
  await phone.getByRole("button", { name: "提交", exact: true }).click();
  await expect(phone.getByText("提交成功", { exact: true })).toBeVisible();
  await phone.close();
  await page.getByTitle("刷新").click();
  await expect(page.locator(".job").first()).toContainText("已完成", {
    timeout: 18000,
  });
  await page.getByText("生成最终结果", { exact: true }).click();
  await page.getByText("确认生成", { exact: true }).click();
  const downloaded = page.waitForEvent("download");
  await page.getByText("下载压缩包", { exact: true }).click({ timeout: 18000 });
  const file = await downloaded;
  const entries = unzipSync(readFileSync(await file.path()));
  expect(strFromU8(entries["作品/纪实/许林-作品.txt"])).toBe("original");
  expect(strFromU8(entries["作品介绍/许林.md"])).toContain("**Hello**");
  expect(strFromU8(entries["收集统计.md"])).toContain("相机 · 1 份");
  expect(entries["作品汇总.xlsx"]).toBeTruthy();
  expect(errors).toEqual([]);
});
test("recover reversed names, review conflicting IDs and package corrected values", async ({
  page,
  browser,
}) => {
  await page.goto("/api/login?as_user=demo");
  await page.getByRole("button", { name: "使用模板" }).click();
  await page.getByRole("button", { name: "课程作业收集" }).click();
  await page.getByRole("button", { name: "发布收集器" }).click();
  const link = await page
    .getByRole("link", { name: "打开填写页" })
    .getAttribute("href");
  await page.getByText("管理收集器", { exact: true }).click();
  const phone = await browser.newPage({
    viewport: { width: 390, height: 844 },
    isMobile: true,
  });
  for (const names of [
    ["许文林 000001234567890.zip"],
    ["张三===00999.pdf", "00123_张三.pdf"],
  ]) {
    await phone.goto(link!);
    await phone.getByLabel("二班").check();
    await expect(phone.locator("#gate")).toHaveCount(0);
    await phone.locator("input[type=file]").setInputFiles(
      names.map((name) => ({
        name,
        mimeType: "application/octet-stream",
        buffer: Buffer.from(name),
      })),
    );
    await phone.getByRole("button", { name: "提交", exact: true }).click();
    await expect(phone.getByText("提交成功", { exact: true })).toBeVisible();
  }
  await phone.close();
  await page.getByTitle("刷新").click();
  const rows = page.locator(".job");
  await expect(rows.last()).toContainText("已完成", { timeout: 18000 });
  await expect(rows.first()).toContainText("待核对", { timeout: 18000 });
  await rows.last().getByRole("button").click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByLabel("姓名")).toHaveValue("许文林");
  await expect(dialog.getByLabel("学号")).toHaveValue("000001234567890");
  await dialog.getByLabel("姓名").fill("许文琳");
  await dialog.getByText("确认核对结果").click();
  await expect(dialog).toHaveCount(0);
  await rows.first().getByRole("button").click();
  await expect(dialog.getByLabel("姓名")).toHaveValue("张三");
  await expect(dialog.getByText("多个候选，请确认")).toBeVisible();
  await dialog.getByRole("button", { name: "00999" }).click();
  await expect(dialog.getByLabel("学号")).toHaveValue("00999");
  await dialog.getByText("确认核对结果").click();
  await page.getByText("生成最终结果", { exact: true }).click();
  await dialog.getByText("调整本次文件和表格").click();
  const layout = dialog.getByLabel("本次打包规则");
  await expect(layout).toHaveValue(/作业清单.xlsx/);
  expect(await layout.inputValue()).not.toContain("提取");
  await layout.fill(
    (await layout.inputValue()).replace("作业清单.xlsx", "核对清单.xlsx"),
  );
  await dialog.getByText("确认生成", { exact: true }).click();
  const downloaded = page.waitForEvent("download");
  await page.getByText("下载压缩包", { exact: true }).click({ timeout: 18000 });
  const file = await downloaded;
  const entries = unzipSync(readFileSync(await file.path()));
  expect(strFromU8(entries["二班/许文琳-000001234567890.zip"])).toBe(
    "许文林 000001234567890.zip",
  );
  expect(strFromU8(entries["二班/张三-00999.pdf"])).toBe("张三===00999.pdf");
  const sheet = unzipSync(entries["核对清单.xlsx"]);
  const cells = strFromU8(sheet["xl/worksheets/sheet1.xml"]);
  expect(cells).toContain("许文琳");
  expect(cells).toContain("000001234567890");
  expect(cells).toContain("00999");
  await rows.last().getByRole("button").click();
  await dialog.getByLabel("姓名").fill("许文林");
  await dialog.getByText("确认核对结果").click();
  await expect(page.getByText("下载旧版压缩包")).toBeVisible();
});
test("a fresh AI brief excludes the sample and renders optional inputs with file hints", async ({
  page,
}) => {
  await page.route("**/api/me", async (route) => {
    const response = await route.fetch();
    await route.fulfill({
      response,
      json: { ...(await response.json()), ai: true },
    });
  });
  const requests: Record<string, unknown>[] = [];
  await page.route("**/api/suggest", async (route) => {
    requests.push(route.request().postDataJSON());
    await route.fulfill({
      json: {
        title: "材料归档",
        content:
          "- 姓名 [文本]（选填）\n- 学号 [文本](可选)\n- ProblemI [文件]*\n- ProblemII [文件]*\n- Word [文件]* 上传编辑版\n- PDF [文件]* 请上传最终版",
        output:
          "- 提取[姓名,学号,ProblemI,ProblemII,Word,PDF]：Name,ID | 识别姓名学号\n- 文件：{字段}/{ID} {Name}.{扩展名}",
        fields: [],
        explanation: "按材料类型归档",
      },
    });
  });
  await page.goto("/api/login?as_user=demo");
  await page.locator("#password").fill("excluded-password");
  await page.getByRole("button", { name: "AI 智能编排" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByLabel("基于当前草稿修改")).not.toBeChecked();
  await dialog
    .getByLabel("编排要求")
    .fill("两个选填文本，四个文件字段，按类型归档");
  await dialog.getByText("生成方案", { exact: true }).click();
  await dialog.getByText("应用方案", { exact: true }).click();
  expect(requests[0]).toEqual({
    title: "",
    content: "",
    output: "",
    instruction: "两个选填文本，四个文件字段，按类型归档",
    history: [],
  });
  await expect(page.locator(".sheet .question")).toHaveCount(6);
  await expect(page.locator(".sheet input[type=file]")).toHaveCount(4);
  await expect(page.locator(".sheet .question-title .red")).toHaveCount(4);
  await expect(page.locator(".sheet")).toContainText("请上传最终版");
  await page.getByRole("button", { name: "AI 智能编排" }).click();
  await expect(dialog.getByLabel("基于当前草稿修改")).toBeChecked();
});

test("combine optional text and four file fields into one correctly named package", async ({
  page,
  browser,
}) => {
  await page.goto("/api/login?as_user=demo");
  await page.getByRole("button", { name: "使用模板" }).click();
  await page.getByRole("button", { name: "多文件作业归档" }).click();
  await page.getByRole("button", { name: "发布收集器" }).click();
  const link = await page
    .getByRole("link", { name: "打开填写页" })
    .getAttribute("href");
  await page.getByText("管理收集器", { exact: true }).click();
  const guest = await browser.newPage();
  const labels = ["ProblemI", "ProblemII", "Word", "PDF"];
  const extensions = ["zip", "py", "docx", "pdf"];
  const submissions = [
    {
      name: "",
      id: "",
      stems: ["ProblemI-00123", "张三_ProblemII", "Word", "PDF"],
      expected: "00123 张三",
    },
    {
      name: "李四",
      id: "",
      stems: ["ProblemI", "ProblemII", "Word-00456", "PDF"],
      expected: "00456 李四",
    },
    { name: "王五", id: "00789", stems: labels, expected: "00789 王五" },
  ];
  for (const s of submissions) {
    await guest.goto(link!);
    await guest.getByPlaceholder("请输入姓名").fill(s.name);
    await guest.getByPlaceholder("请输入学号").fill(s.id);
    for (const [i, stem] of s.stems.entries()) {
      await guest
        .locator("input[type=file]")
        .nth(i)
        .setInputFiles({
          name: stem + "." + extensions[i],
          mimeType: "application/octet-stream",
          buffer: Buffer.from(stem),
        });
    }
    await guest.getByRole("button", { name: "提交", exact: true }).click();
    await expect(guest.getByText("提交成功", { exact: true })).toBeVisible();
  }
  await guest.close();
  await page.getByTitle("刷新").click();
  await expect(page.locator(".job")).toHaveCount(3);
  await expect(page.locator(".job").filter({ hasText: "已完成" })).toHaveCount(
    3,
    { timeout: 18000 },
  );
  await page.getByText("生成最终结果", { exact: true }).click();
  await page.getByText("确认生成", { exact: true }).click();
  const downloaded = page.waitForEvent("download");
  await page.getByText("下载压缩包", { exact: true }).click({ timeout: 18000 });
  const entries = unzipSync(readFileSync(await (await downloaded).path()));
  const xlsx = unzipSync(entries["提交清单.xlsx"]);
  const cells = strFromU8(xlsx["xl/worksheets/sheet1.xml"]);
  for (const s of submissions) {
    for (const v of s.expected.split(" ")) expect(cells).toContain(v);
    for (const [i, stem] of s.stems.entries()) {
      const path = labels[i] + "/" + s.expected + "." + extensions[i];
      expect(strFromU8(entries[path])).toBe(stem);
    }
  }
});
test("mobile guide, natural language and admin access boundary", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/");
  await page.locator("#content").fill("我想收集本次活动的志愿时间和意向岗位");
  await page.locator("#output").fill("按岗位整理成表格");
  await page.getByRole("button", { name: "实时预览" }).click();
  await page.getByRole("button", { name: "根据当前文字编排" }).click();
  await expect(page.getByRole("dialog")).toContainText("尚未配置");
  await page.getByRole("button", { name: "关闭" }).click();
  await page.getByRole("link", { name: "使用文档" }).click();
  await expect(page.locator("article h2").first()).toContainText(
    "从一份收集器开始",
  );
  await expect(page.locator(".snippet").first()).toContainText("姓名");
  await page.getByPlaceholder("搜索文档").fill("前导零");
  expect(await page.evaluate(() => document.body.scrollWidth)).toBe(390);
  await page.goto("/api/login?as_user=demo&next=/settings");
  await expect(page.locator("#secret")).toHaveCount(0);
  await page.goto("/api/login?as_user=iam-admin&next=/settings");
  await expect(page.locator("#secret")).toBeVisible();
});

test("admin adjusts thinking without replacing the key", async ({ page }) => {
  await page.goto("/api/login?as_user=iam-admin&next=/settings");
  await page.getByLabel("模型名称").fill("demo");
  await page.locator("#secret").fill("test-key-only");
  await page.getByLabel("思考强度").selectOption("medium");
  await page.getByRole("button", { name: "保存配置", exact: true }).click();
  await expect(page.getByText("测试已保存配置")).toBeVisible();
  await expect(page.locator("#secret")).toHaveValue("");
  await page.getByLabel("思考强度").selectOption("high");
  const saved = page.waitForResponse(
    (r) => r.url().endsWith("/admin/ai") && r.request().method() === "PUT",
  );
  await page.getByRole("button", { name: "保存配置", exact: true }).click();
  expect((await saved).ok()).toBeTruthy();
  await page.reload();
  await expect(page.getByLabel("思考强度")).toHaveValue("high");
  await expect(page.locator("#secret")).toHaveValue("");
});

test("AI progress stays visible while waiting and interrupted results cannot apply", async ({
  page,
}) => {
  await page.route("**/api/me", async (route) => {
    const response = await route.fetch();
    await route.fulfill({
      response,
      json: { ...(await response.json()), ai: true },
    });
  });
  let release!: () => void;
  const wait = new Promise<void>((r) => (release = r));
  let posts = 0;
  await page.route("**/api/suggest", async (route) => {
    posts++;
    expect(route.request().headers().accept).toBe("text/event-stream");
    await wait;
    await route.fulfill({
      contentType: "text/event-stream",
      body: ': keepalive\n\ndata: {"phase":"模型正在思考","bytes":108}\n\n',
    });
  });
  await page.goto("/api/login?as_user=demo");
  await page.getByRole("button", { name: "AI 智能编排" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("编排要求").fill("整理收集器");
  await dialog.getByText("生成方案", { exact: true }).click();
  await expect(dialog.getByRole("progressbar")).toBeVisible();
  await expect(dialog.getByText("编排中…")).toBeDisabled();
  release();
  await expect(dialog.getByRole("alert")).toContainText("未收到完整结果");
  await expect(dialog.getByRole("progressbar")).toHaveCount(0);
  expect(posts).toBe(1);
});
